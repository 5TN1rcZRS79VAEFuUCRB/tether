//! The media side of a call: a LiveKit room with end-to-end encryption,
//! the microphone and speakers, and incoming video.
//!
//! Everything here runs on the tokio runtime; the window hears about changes
//! through [`Update`]s.

use std::{
    collections::{HashMap, HashSet},
    net::IpAddr,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicI32, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::Context as _;
use futures_util::StreamExt;
use livekit::{
    SimulateScenario,
    e2ee::{
        E2eeOptions, EncryptionType,
        key_provider::{KeyProvider, KeyProviderOptions},
    },
    prelude::*,
    track::VideoQuality,
    webrtc::{
        audio_source::native::NativeAudioSource,
        audio_stream::native::NativeAudioStream,
        native::frame_cryptor::EncryptionState,
        prelude::{AudioFrame, AudioSourceOptions, RtcAudioSource, RtcVideoSource, VideoFormatType, VideoResolution},
        stats::{CandidatePairStats, InboundRtpStats, OutboundRtpStats, RtcStats},
        video_source::native::NativeVideoSource,
        video_stream::native::NativeVideoStream,
    },
};
use tether_core::{
    CallJoin,
    call::{
        Source, from_computer,
        line::{Known, LOOK_EVERY, Line, Look, Most, Video},
        readable::{Arrived, Readable},
        sizes::{Asked, Size},
        stuck::{ANSWER_WITHIN, Come, Watch},
        voices::{self, Asks, Told, Voice, Voices},
    },
};
use tokio::sync::{Notify, watch};

use super::volume;
use crate::microphone;

use livekit::options::{AudioEncoding, DegradationPreference, VideoCodec, VideoEncoderBackend, VideoEncoding};

use super::{
    capture::{self, Capture, Latest, Outputs},
    loud,
    network::{self, Here, Server},
    pixels::{Pixels, Spare},
    priority::{self, FullSpeed},
    screen::{self, SOUND_CHUNK, SOUND_RATE},
};

/// The person closed the system's screen picker without choosing.
#[derive(Debug)]
pub struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Screen sharing was cancelled.")
    }
}

impl std::error::Error for Cancelled {}

struct Sound {
    /// Stops capturing when dropped.
    _capture: Box<dyn Send>,
    feed: tokio::task::JoinHandle<()>,
    source: NativeAudioSource,
}

/// Tells the log how sending a video goes, until it's dropped.
struct Sending(tokio::task::JoinHandle<()>);

impl Sending {
    fn new(track: LocalVideoTrack) -> Self {
        Self(tokio::spawn(tell_sending(track)))
    }
}

impl Drop for Sending {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Keeps a shared screen's sound in step with its picture. It's sent at the
/// pace it's played, so what piles up while this computer is busy would make
/// all that follows late, for as long as the share goes on.
#[derive(Default)]
struct Backlog {
    chunks: u32,
    least: usize,
}

impl Backlog {
    /// How many chunks to leave out, with `waiting` of them behind the one
    /// that's next. Only what's been waiting for a whole second (100 chunks)
    /// is too much; the rest evens out how irregularly they come.
    fn skip(&mut self, waiting: usize) -> usize {
        self.least = if self.chunks == 0 { waiting } else { self.least.min(waiting) };
        self.chunks += 1;
        if self.chunks < 100 {
            return 0;
        }
        self.chunks = 0;
        if self.least < 3 { 0 } else { self.least }
    }
}

/// The call a shared screen is in: another engine once the call was joined
/// again.
type Home = Arc<Mutex<Weak<Engine>>>;

/// What takes in a video, and where its pictures go.
type Receiving = (tokio::task::JoinHandle<()>, FrameSlot);

pub struct ScreenShare {
    home: Home,
    /// Missing when it died and isn't back yet.
    capture: Option<(Capture, screen::Session)>,
    /// Which capture this is, or will be while `renewing`; word from any
    /// other is out of date.
    capture_id: u64,
    /// It's being captured afresh.
    renewing: bool,
    /// Held as long as the share is on; see [`Outputs::wanted`].
    wanted: Arc<()>,
    captured: Instant,
    /// When captures died on their own lately.
    deaths: Vec<Instant>,
    source: NativeVideoSource,
    preview: FrameSlot,
    latest: Latest,
    _video: Sending,
    sound: Option<Sound>,
}

/// A screen capture that keeps dying is given up after this many times in a
/// minute.
const MOST_DEATHS: usize = 5;
/// Tries at capturing afresh: a portal that crashed takes a moment to be back.
const RECAPTURE_TRIES: u32 = 8;
const RECAPTURE_WAIT: Duration = Duration::from_millis(500);
/// Capture afresh at most this often: a window being resized changes size
/// all the time.
const RECAPTURE_AT_MOST_EVERY: Duration = Duration::from_secs(1);

async fn close_capture((capture, session): (Capture, screen::Session)) {
    // The capture first, or it would see its stream go away and report that.
    drop(capture);
    let _ = tokio::time::timeout(Duration::from_secs(2), session.close()).await;
}

impl ScreenShare {
    async fn stop(mut self, engine: &Engine) {
        // Nothing is captured afresh for it from here on.
        self.wanted = Arc::default();
        if let Some(sound) = &self.sound {
            sound.feed.abort();
        }
        engine.unpublish(TrackSource::ScreenshareAudio).await;
        engine.unpublish(TrackSource::Screenshare).await;
        self.close().await;
    }

    /// Stop capturing. For a share whose call is gone that's all there is to
    /// stop.
    pub async fn close(self) {
        drop(self.wanted);
        if let Some(sound) = self.sound {
            sound.feed.abort();
        }
        if let Some(capture) = self.capture {
            close_capture(capture).await;
        }
    }
}

/// One decoded video frame, ready for a GTK texture (bytes in R, G, B, A order).
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Pixels,
}

/// The newest frame of each video, waiting for the window to draw it. Frames
/// that arrive before the window catches up replace older ones.
#[derive(Clone, Default)]
pub struct FrameSlot(Arc<Mutex<Option<Frame>>>);

impl FrameSlot {
    /// Store a frame; true if the window needs telling (the slot was empty).
    pub fn put(&self, frame: Frame) -> bool {
        self.0.lock().unwrap().replace(frame).is_none()
    }

    pub fn take(&self) -> Option<Frame> {
        self.0.lock().unwrap().take()
    }
}

/// What the call window needs to know.
pub enum Update {
    Joined {
        identity: String,
        name: String,
    },
    /// Gone from the room: `hung_up` if they said so, rather than their
    /// connection dropping. While this device itself reconnects nobody
    /// counts as gone.
    Left {
        identity: String,
        hung_up: bool,
    },
    /// How good someone's connection to the call is (this device's, too).
    Connection {
        identity: String,
        connection: Connection,
    },
    Muted {
        identity: String,
        muted: bool,
    },
    /// Whether this person's media can be decrypted.
    Encryption {
        identity: String,
        ok: bool,
    },
    /// A video started; frames arrive in the slot.
    VideoStarted {
        identity: String,
        screen: bool,
        slot: FrameSlot,
    },
    /// A new frame is waiting in this person's slot.
    VideoFrame {
        identity: String,
        screen: bool,
    },
    VideoStopped {
        identity: String,
        screen: bool,
    },
    /// Their shared screen's sound started or ended (a phone mixes it into
    /// its voice instead).
    ScreenSound {
        identity: String,
        present: bool,
    },
    /// Their camera was turned off (muted), or back on.
    VideoPaused {
        identity: String,
        screen: bool,
        paused: bool,
    },
    /// A capture stopped by itself (the camera went away, or the screen
    /// share was ended from outside the app).
    CaptureEnded {
        screen: bool,
        /// What to tell the person, if it isn't obvious to them.
        why: Option<&'static str>,
    },
    /// The game you share can't be shown to anyone the way it is now.
    ScreenHidden,
    /// No video is sent for now, because the connection is too slow for it, or
    /// that it is again.
    TooSlow(bool),
    /// Why others can't hear you, or that they can again.
    Microphone {
        trouble: Option<&'static str>,
    },
    Reconnecting,
    Reconnected,
    /// Out of the room for good. `rejoin` if the connection was to blame, so
    /// joining again may work.
    Ended {
        rejoin: bool,
    },
}

/// What the last call has learnt about the connection, and where this computer
/// was: it may be in another network the next time.
static KNOWN: Mutex<Option<(IpAddr, Known, voices::Known)>> = Mutex::new(None);

/// How long a word to the others may take to go out. The SDK can't get a lost
/// connection back in the meantime.
const SAID_WITHIN: Duration = Duration::from_secs(1);

/// How often to look whether the chosen microphone has been plugged in.
const LOOK_FOR_MICROPHONE_EVERY: Duration = Duration::from_secs(2);

/// How long it may take until everything goes out again once the connection is back.
const PUBLISHED_WITHIN: Duration = Duration::from_secs(3);

/// Someone's connection to the call.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    Fine,
    Weak,
    Lost,
}

/// Whether joining again makes sense after the room was lost for `reason`:
/// not if someone meant it, or this account's device joined from elsewhere
/// (they'd throw each other out forever).
fn worth_rejoining(reason: DisconnectReason) -> bool {
    !matches!(
        reason,
        DisconnectReason::ClientInitiated
            | DisconnectReason::DuplicateIdentity
            | DisconnectReason::ParticipantRemoved
            | DisconnectReason::RoomDeleted
    )
}

/// Whether the microphone is on and the others are heard. The call has one of
/// these, however often it has to connect: an [`Engine`] starts out with what
/// was pressed before it was there, so nobody is heard who sees themselves
/// muted, not even while they join.
#[derive(Default)]
pub struct Switches(Mutex<Switched>);

#[derive(Default)]
struct Switched {
    muted: bool,
    deafened: bool,
    /// The microphone in the call, once there is one. Muting this, not what it's
    /// published as: the SDK publishes it again when it has to reconnect.
    microphone: Option<LocalAudioTrack>,
}

impl Switches {
    pub fn set_microphone(&self, on: bool) {
        // Telling the others spawns a task, so this needs the runtime even
        // when called from the window.
        let _runtime = crate::rt::runtime().enter();
        let mut switched = self.0.lock().unwrap();
        switched.muted = !on;
        if let Some(microphone) = &switched.microphone {
            if on { microphone.unmute() } else { microphone.mute() }
        }
    }

    /// The microphone that goes into the call from now on. Before it does.
    fn use_microphone(&self, microphone: Option<&LocalAudioTrack>) {
        let mut switched = self.0.lock().unwrap();
        if let Some(microphone) = microphone.filter(|_| switched.muted) {
            microphone.mute();
        }
        switched.microphone = microphone.cloned();
    }

    /// WebRTC reads the processing's switches when the track is enabled; when
    /// muted, unmuting does that.
    fn processing_changed(&self) {
        let switched = self.0.lock().unwrap();
        if let Some(microphone) = switched.microphone.as_ref().filter(|_| !switched.muted) {
            microphone.disable();
            microphone.enable();
        }
    }

    /// The server may have missed it. It passes on nothing from a microphone it
    /// takes for muted.
    fn tell_again(&self, published: &LocalTrackPublication) {
        // Nobody presses the button in between.
        let switched = self.0.lock().unwrap();
        if switched.muted { published.mute() } else { published.unmute() }
    }

    pub fn set_deafened(&self, deafened: bool) {
        self.0.lock().unwrap().deafened = deafened;
    }

    fn deafened(&self) -> bool {
        self.0.lock().unwrap().deafened
    }
}

/// Leaves the room again if joining it doesn't get to the end: someone hung up
/// meanwhile, or it took too long. A room that's only dropped stays connected,
/// with the microphone on.
struct Joining(Option<Room>);

impl Drop for Joining {
    fn drop(&mut self) {
        if let Some(room) = self.0.take() {
            crate::rt::runtime().spawn(async move { drop(room.close().await) });
        }
    }
}

pub struct Engine {
    room: Room,
    key_provider: KeyProvider,
    /// The key slot this device encrypts with: the conversation's epoch mod 16.
    key_index: AtomicI32,
    audio: Option<PlatformAudio>,
    switches: Arc<Switches>,
    has_microphone: bool,
    /// Whether the microphone's sound goes out with two channels.
    in_stereo: tokio::sync::Mutex<bool>,
    camera: tokio::sync::Mutex<Option<(Capture, Sending)>>,
    screen: tokio::sync::Mutex<Option<ScreenShare>>,
    /// Counts screen captures, to tell them apart.
    captures: AtomicU64,
    updates: async_channel::Sender<Update>,
    tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
    /// Who takes in whose camera or screen (true), and where its pictures go.
    /// WebRTC gives someone who comes back the same track again, so the one
    /// before has to go: it would do everything twice, and blank the new video
    /// when it ends.
    receiving: Mutex<HashMap<(String, bool), Receiving>>,
    /// Who looks after how each track gets here, while it does.
    watching: Mutex<HashMap<TrackSid, tokio::task::JoinHandle<()>>>,
    /// The tracks that had stopped coming and were asked for anew.
    renewals: Mutex<HashMap<TrackSid, Renewal>>,
    /// Whether what everyone sends can be decrypted.
    readable: Mutex<HashMap<String, Readable<TrackSid>>>,
    /// Everyone's sound coming in.
    sounds: Mutex<Vec<Incoming>>,
    /// How loud the server says those are who talk right now.
    said: Mutex<HashMap<String, f32>>,
    /// The picture size asked for, by the video's track.
    asked: Arc<Mutex<HashMap<TrackSid, Asked>>>,
    /// The most that's asked for of any, so that the connection can take it.
    most: Mutex<Most>,
    /// How big the others want the voices.
    asks: Mutex<Asks>,
    /// How big one's own sound goes out, for each time it has been published.
    told: Mutex<HashMap<TrackSid, Told>>,
    resized: Notify,
    _full_speed: FullSpeed,
}

/// Someone's sound.
struct Incoming {
    identity: String,
    /// It's their shared screen's.
    screen: bool,
    /// For its volume.
    track: RemoteAudioTrack,
    /// How loud they talk.
    voice: Option<loud::Listening>,
}

/// Asking anew for a track that has stopped coming.
struct Renewal {
    /// How often in a row it has been.
    tries: u32,
    /// Since when, until the new one is there. The window isn't told that the
    /// old one is gone, and goes on showing the last picture.
    since: Option<Instant>,
}

/// How long the server gets to let go of a track before it's asked for anew.
/// If it hears of both at once, it takes that for no change at all.
const LET_GO: Duration = Duration::from_millis(500);

/// How long the server's address may take once the call is connected. Another
/// lookup of the same name is over by then.
const ADDRESS_WITHIN: Duration = Duration::from_millis(100);

/// Test rigs without sound hardware send a tone and log what they hear.
fn test_audio() -> bool {
    std::env::var_os("TETHER_TEST_AUDIO").is_some()
}

impl Engine {
    pub async fn connect(
        join: &CallJoin,
        switches: Arc<Switches>,
    ) -> anyhow::Result<(Arc<Self>, async_channel::Receiver<Update>)> {
        let began = Instant::now();
        let server = Arc::new(Server::new(&join.url));
        tokio::spawn({
            let server = server.clone();
            async move { server.find().await }
        });
        let full_speed = FullSpeed::keep();
        priority::put_sound_first();
        // The microphone and speakers go through WebRTC's own audio device
        // module, which also cancels echo.
        let mut missing = false;
        let audio = if test_audio() {
            None
        } else {
            microphone::start();
            match PlatformAudio::new() {
                Ok(audio) => {
                    missing = microphone::is_there(&audio) == Some(false);
                    microphone::choose(&audio);
                    microphone::choose_speakers(&audio);
                    microphone::process();
                    // Not worth waiting for: joining goes on meanwhile.
                    std::thread::spawn(microphone::prepare);
                    Some(audio)
                }
                Err(error) => {
                    tracing::warn!("no sound devices: {error}");
                    None
                }
            }
        };
        let sound = began.elapsed();
        let mut key = join.key.clone();
        if std::env::var_os("TETHER_TEST_WRONG_KEY").is_some() {
            // Test rigs: prove others can't decode media sent with another key.
            key.iter_mut().for_each(|byte| *byte ^= 0x5a);
        }
        // Keys change per MLS epoch, never by ratcheting. And never give up on
        // someone: with a tolerance, that many undecryptable frames (a camera
        // coming on in the wrong slot) end all their media for good, even once
        // the right key is in use. `readable` notices what won't decrypt.
        let key_options =
            KeyProviderOptions { ratchet_window_size: 0, failure_tolerance: -1, ..KeyProviderOptions::default() };
        let key_provider = KeyProvider::with_shared_key(key_options, key.clone());
        key_provider.set_shared_key(key, join.key_index.into());
        let microphone = if let Some(audio) = &audio {
            Some(LocalAudioTrack::create_audio_track("microphone", audio.rtc_source()))
        } else if test_audio() {
            let source = NativeAudioSource::new(AudioSourceOptions::default(), 48_000, 1, 100);
            let track = LocalAudioTrack::create_audio_track("microphone", RtcAudioSource::Native(source.clone()));
            tokio::spawn(play_tone(source));
            Some(track)
        } else {
            None
        };
        switches.use_microphone(microphone.as_ref());
        let has_microphone = microphone.is_some();
        let in_stereo = microphone::as_it_is();

        let mut options = RoomOptions::default();
        options.auto_subscribe = true;
        options.adaptive_stream = false;
        options.dynacast = true;
        options.encryption = Some(E2eeOptions {
            encryption_type: EncryptionType::Gcm,
            key_provider: key_provider.clone(),
            ourselves: Some((join.identity.clone().into(), join.key_index.into())),
        });
        // It goes along with the request to join, and is heard that much sooner.
        options.publish_tracks.extend(microphone.map(|track| {
            let options = opus(TrackSource::Microphone, in_stereo, voices::AT_FIRST);
            (LocalTrack::Audio(track), options)
        }));
        let (room, events) = Room::connect(&join.url, &join.token, options).await?;
        let mut joining = Joining(Some(room));
        tracing::info!("sound devices after {} ms, connected after {}", sound.as_millis(), began.elapsed().as_millis());
        // To know this network again.
        let _ = tokio::time::timeout(ADDRESS_WITHIN, server.find()).await;
        let room = joining.0.take().context("no room")?;

        let (sender, receiver) = async_channel::unbounded();
        let now = Instant::now();
        let known = KNOWN.lock().unwrap().filter(|(here, ..)| Some(*here) == server.way_to());
        let (known, known_of_voices) = known.map(|(_, line, voices)| (line, voices)).unzip();
        let (line, voices) = (Line::new(known, now), Voices::new(known_of_voices, now));
        let engine = Arc::new(Self {
            room,
            key_provider,
            key_index: AtomicI32::new(join.key_index.into()),
            audio,
            switches,
            has_microphone,
            in_stereo: tokio::sync::Mutex::new(in_stereo),
            camera: tokio::sync::Mutex::default(),
            screen: tokio::sync::Mutex::default(),
            captures: AtomicU64::default(),
            updates: sender.clone(),
            tasks: Mutex::default(),
            watching: Mutex::default(),
            renewals: Mutex::default(),
            readable: Mutex::default(),
            receiving: Mutex::default(),
            sounds: Mutex::default(),
            said: Mutex::default(),
            asked: Arc::default(),
            most: Mutex::new(line.most()),
            asks: Mutex::default(),
            told: Mutex::default(),
            resized: Notify::new(),
            _full_speed: full_speed,
        });
        engine.asks.lock().unwrap().mine = voices.mine();
        // People already in the room.
        for participant in engine.room.remote_participants().values() {
            let _ = sender
                .send(Update::Joined { identity: participant.identity().to_string(), name: participant.name() })
                .await;
        }
        engine.encrypt_with_current_key();
        if cfg!(windows) && engine.audio.is_some() {
            let handle = tokio::spawn(engine.clone().watch_microphone());
            engine.tasks.lock().unwrap().push(handle);
        }
        let handle = tokio::spawn(engine.clone().run(events, sender));
        engine.tasks.lock().unwrap().push(handle);
        let handle = tokio::spawn(engine.clone().leave_room_for_voices(line, voices, server.clone()));
        engine.tasks.lock().unwrap().push(handle);
        let handle = tokio::spawn(engine.clone().correct_sizes());
        engine.tasks.lock().unwrap().push(handle);
        let handle = tokio::spawn(engine.clone().follow_the_network(server));
        engine.tasks.lock().unwrap().push(handle);
        engine.tasks.lock().unwrap().push(tokio::spawn(tell_voice()));
        if missing {
            let handle = tokio::spawn(engine.clone().wait_for_microphone());
            engine.tasks.lock().unwrap().push(handle);
        }
        Ok((engine, receiver))
    }

    async fn run(
        self: Arc<Self>,
        mut events: tokio::sync::mpsc::UnboundedReceiver<RoomEvent>,
        sender: async_channel::Sender<Update>,
    ) {
        let send = |update: Update| {
            let sender = sender.clone();
            async move {
                let _ = sender.send(update).await;
            }
        };
        // Who the window shows. A full reconnect starts with the SDK saying
        // that everyone left; they didn't, so that waits until it's done.
        let mut here: HashSet<String> = self.identities();
        let mut reconnecting = false;
        while let Some(event) = events.recv().await {
            match event {
                RoomEvent::ParticipantConnected(participant) => {
                    // Their line may be a slow one.
                    self.send_sounds(self.size());
                    here.insert(participant.identity().to_string());
                    send(Update::Joined { identity: participant.identity().to_string(), name: participant.name() })
                        .await;
                }
                RoomEvent::ParticipantDisconnected(participant) => {
                    let identity = participant.identity().to_string();
                    if !reconnecting && here.remove(&identity) {
                        let hung_up = participant.disconnect_reason() == DisconnectReason::ClientInitiated;
                        tracing::info!(%identity, reason = ?participant.disconnect_reason(), "left the call");
                        send(Update::Left { identity, hung_up }).await;
                    }
                }
                RoomEvent::ConnectionQualityChanged { quality, participant } => {
                    let connection = match quality {
                        ConnectionQuality::Excellent | ConnectionQuality::Good => Connection::Fine,
                        ConnectionQuality::Poor => Connection::Weak,
                        ConnectionQuality::Lost => Connection::Lost,
                    };
                    send(Update::Connection { identity: participant.identity().to_string(), connection }).await;
                }
                RoomEvent::TrackSubscribed { track, publication, participant } => {
                    let identity = participant.identity().to_string();
                    let (renewed, tries) = self.renewed(&track.sid());
                    if let Some(since) = renewed {
                        let source = publication.source();
                        tracing::info!(%identity, ?source, "coming again after {} ms", since.elapsed().as_millis());
                    }
                    let watch = self.clone().look_after(track.clone(), publication.clone(), participant, tries);
                    self.watch(track.sid(), Some(tokio::spawn(watch)));
                    match track {
                        RemoteTrack::Video(video) => {
                            let screen = publication.source() == TrackSource::Screenshare;
                            // The window still has the one of before a renewal.
                            let before = self.stop_receiving(&identity, screen).filter(|_| renewed.is_some());
                            let slot = before.clone().unwrap_or_default();
                            if before.is_none() {
                                let slot = slot.clone();
                                send(Update::VideoStarted { identity: identity.clone(), screen, slot }).await;
                            }
                            {
                                let mut all = self.asked.lock().unwrap();
                                let asked = all.entry(video.sid()).or_insert_with(|| Asked::new(source(&publication)));
                                asked.is(whole(&publication).unwrap_or_default());
                                // The server has forgotten which size was enough.
                                asked.forgotten();
                            }
                            self.ask_for(&publication);
                            if publication.is_muted() {
                                send(Update::VideoPaused { identity: identity.clone(), screen, paused: true }).await;
                            }
                            let asked = self.asked.clone();
                            let handle = tokio::spawn(receive_video(
                                video,
                                identity.clone(),
                                screen,
                                slot.clone(),
                                asked,
                                sender.clone(),
                            ));
                            self.receiving.lock().unwrap().insert((identity, screen), (handle, slot));
                        }
                        RemoteTrack::Audio(audio) => {
                            let screen = publication.source() == TrackSource::ScreenshareAudio;
                            {
                                // Not in between: they may be deafening themselves right now.
                                let mut sounds = self.sounds.lock().unwrap();
                                audio.rtc_track().set_volume(self.level(&identity, screen));
                                audio.enable();
                                let voice = (!screen).then(|| loud::Listening::to(audio.rtc_track()));
                                sounds.push(Incoming {
                                    identity: identity.clone(),
                                    screen,
                                    track: audio.clone(),
                                    voice,
                                });
                            }
                            if screen && renewed.is_none() {
                                send(Update::ScreenSound { identity: identity.clone(), present: true }).await;
                            }
                            if test_audio() {
                                let source = format!("{:?}", publication.source());
                                let handle = tokio::spawn(measure_audio(audio, identity, source));
                                self.tasks.lock().unwrap().push(handle);
                            }
                        }
                    }
                }
                RoomEvent::TrackUnsubscribed { track, publication, participant } => {
                    let sid = track.sid();
                    self.watch(sid.clone(), None);
                    self.sounds.lock().unwrap().retain(|sound| sound.track.sid() != sid);
                    if !self.is_renewing(&sid) {
                        self.gone(&publication, &participant, &sender).await;
                    }
                }
                RoomEvent::TrackUnpublished { publication, participant } => {
                    // It ended while it was being asked for anew.
                    if self.is_renewing(&publication.sid()) {
                        self.gone(&publication, &participant, &sender).await;
                    }
                    self.renewals.lock().unwrap().remove(&publication.sid());
                    self.asked.lock().unwrap().remove(&publication.sid());
                }
                RoomEvent::TrackMuted { participant, publication } if publication.kind() == TrackKind::Audio => {
                    send(Update::Muted { identity: participant.identity().to_string(), muted: true }).await;
                }
                RoomEvent::TrackUnmuted { participant, publication } if publication.kind() == TrackKind::Audio => {
                    send(Update::Muted { identity: participant.identity().to_string(), muted: false }).await;
                }
                // Phones turn the camera off by muting its video, not ending it.
                RoomEvent::TrackMuted { participant, publication } if publication.kind() == TrackKind::Video => {
                    let screen = publication.source() == TrackSource::Screenshare;
                    let identity = participant.identity().to_string();
                    send(Update::VideoPaused { identity, screen, paused: true }).await;
                }
                RoomEvent::TrackUnmuted { participant, publication } if publication.kind() == TrackKind::Video => {
                    let screen = publication.source() == TrackSource::Screenshare;
                    let identity = participant.identity().to_string();
                    send(Update::VideoPaused { identity, screen, paused: false }).await;
                }
                RoomEvent::ActiveSpeakersChanged { speakers } => {
                    let voice =
                        |one: &livekit::participant::Participant| (one.identity().to_string(), one.audio_level());
                    *self.said.lock().unwrap() = speakers.iter().map(voice).collect();
                }
                RoomEvent::E2eeStateChanged { participant, state } => {
                    let identity = participant.identity().to_string();
                    tracing::info!(%identity, ?state, "call encryption");
                    let ok = match state {
                        EncryptionState::Ok | EncryptionState::New | EncryptionState::KeyRatcheted => Some(true),
                        EncryptionState::DecryptionFailed | EncryptionState::MissingKey => Some(false),
                        EncryptionState::EncryptionFailed | EncryptionState::InternalError => Some(false),
                    };
                    if let Some(ok) = ok {
                        send(Update::Encryption { identity, ok }).await;
                    }
                }
                RoomEvent::DataReceived { payload, topic: Some(topic), participant: Some(participant), .. }
                    if topic == voices::TOPIC =>
                {
                    let (from, others) = (participant.identity().to_string(), self.others());
                    let size = {
                        let (mut asks, now) = (self.asks.lock().unwrap(), Instant::now());
                        asks.heard(&from, &payload, now);
                        asks.size(&others, now)
                    };
                    self.send_sounds(size);
                }
                // After a lost connection the SDK publishes everything again
                // by itself, with new encryptors that start on slot 0.
                RoomEvent::LocalTrackPublished { .. } => self.encrypt_with_current_key(),
                RoomEvent::Reconnecting => {
                    tracing::info!("the call is reconnecting");
                    reconnecting = true;
                    send(Update::Reconnecting).await;
                }
                RoomEvent::Reconnected => {
                    tracing::info!("the call reconnected");
                    reconnecting = false;
                    let now = self.identities();
                    for identity in here.difference(&now) {
                        send(Update::Left { identity: identity.clone(), hung_up: false }).await;
                    }
                    here = now;
                    send(Update::Reconnected).await;
                    let handle = tokio::spawn(self.clone().settle());
                    self.tasks.lock().unwrap().push(handle);
                }
                RoomEvent::Disconnected { reason } => {
                    tracing::info!(?reason, "out of the call's room");
                    send(Update::Ended { rejoin: worth_rejoining(reason.into()) }).await;
                    break;
                }
                _ => {}
            }
        }
    }

    /// Switch to the conversation's new call key after its members changed.
    pub fn set_key(&self, key: Vec<u8>, key_index: u8) {
        let _runtime = crate::rt::runtime().enter();
        self.key_provider.set_shared_key(key, key_index.into());
        self.key_index.store(key_index.into(), Ordering::Relaxed);
        self.encrypt_with_current_key();
    }

    /// Point this device's encryptors at the current key. WebRTC encrypts
    /// with whichever slot a sender was told, slot 0 unless told otherwise,
    /// so this runs after every publish (the SDK's own, too) and key change.
    /// Receivers read the slot from each frame.
    fn encrypt_with_current_key(&self) {
        let me = self.room.local_participant().identity();
        let index = self.key_index.load(Ordering::Relaxed);
        let mut senders = 0;
        for ((identity, _), cryptor) in self.room.e2ee_manager().frame_cryptors() {
            if identity == me {
                cryptor.set_key_index(index);
                senders += 1;
            }
        }
        tracing::info!("encrypting {senders} tracks with key slot {index}");
    }

    /// What `source` is published as, just now: the SDK publishes everything
    /// again when it has to reconnect afresh, and what it was before is gone.
    fn publication(&self, source: TrackSource) -> Option<LocalTrackPublication> {
        let published = self.room.local_participant().track_publications();
        published.into_values().find(|publication| publication.source() == source)
    }

    async fn unpublish(&self, source: TrackSource) {
        while let Some(publication) = self.publication(source) {
            if let Err(error) = self.room.local_participant().unpublish_track(&publication.sid()).await {
                tracing::info!(?source, "taking it out of the call: {error}");
            }
        }
    }

    /// The connection was away for a while. What was pressed then may not have
    /// got to the server.
    async fn settle(self: Arc<Self>) {
        if let Some(microphone) = self.publication(TrackSource::Microphone) {
            self.switches.tell_again(&microphone);
        }
        // Turned off just as it was published again.
        if self.camera.lock().await.is_none() {
            self.unpublish(TrackSource::Camera).await;
        }
        if self.screen.lock().await.is_none() {
            self.unpublish(TrackSource::Screenshare).await;
            self.unpublish(TrackSource::ScreenshareAudio).await;
        }
        // The SDK gives up on a track that the server hasn't confirmed in
        // time. Nobody would hear you for the rest of the call.
        tokio::time::sleep(PUBLISHED_WITHIN).await;
        if self.room.connection_state() == ConnectionState::Connected && !self.everything_goes_out().await {
            tracing::warn!("not everything goes out again");
            let _ = self.updates.send(Update::Ended { rejoin: true }).await;
        }
    }

    /// Whether others get all they should. Each is locked while it's only just
    /// being published, or taken out.
    async fn everything_goes_out(&self) -> bool {
        let goes_out = |source| self.publication(source).is_some();
        let sending = self.in_stereo.lock().await;
        if self.has_microphone && !goes_out(TrackSource::Microphone) {
            return false;
        }
        drop(sending);
        if self.camera.lock().await.is_some() && !goes_out(TrackSource::Camera) {
            return false;
        }
        self.screen.lock().await.as_ref().is_none_or(|share| {
            goes_out(TrackSource::Screenshare) && (share.sound.is_none() || goes_out(TrackSource::ScreenshareAudio))
        })
    }

    /// Follow a change in the sound settings. Can take a moment.
    pub fn sound_changed(self: &Arc<Self>, change: microphone::Change) {
        let _runtime = crate::rt::runtime().enter();
        match (change, &self.audio) {
            (microphone::Change::Device, Some(audio)) => {
                microphone::choose(audio);
                microphone::look_for_echo();
                self.suit_microphone();
            }
            (microphone::Change::Speakers, Some(audio)) => {
                microphone::choose_speakers(audio);
                microphone::look_for_echo();
            }
            (microphone::Change::Volume, _) => microphone::process(),
            (microphone::Change::Processing, _) => self.suit_microphone(),
            _ => {}
        }
    }

    /// Something else is to be done to the microphone's sound: it was set so,
    /// or it's another one.
    fn suit_microphone(self: &Arc<Self>) {
        microphone::process();
        self.switches.processing_changed();
        let task = tokio::spawn(self.clone().send_all_channels());
        self.tasks.lock().unwrap().push(task);
    }

    /// Sends one channel of the microphone's sound or two, whatever it should
    /// be now. That's settled when it's published, so this does it anew.
    async fn send_all_channels(self: Arc<Self>) {
        let Some(audio) = &self.audio else { return };
        let mut in_stereo = self.in_stereo.lock().await;
        let stereo = microphone::as_it_is();
        if std::mem::replace(&mut *in_stereo, stereo) == stereo {
            return;
        }
        tracing::info!(stereo, "sending the microphone anew");
        self.unpublish(TrackSource::Microphone).await;
        let track = LocalAudioTrack::create_audio_track("microphone", audio.rtc_source());
        self.switches.use_microphone(Some(&track));
        let me = self.room.local_participant();
        let options = || opus(TrackSource::Microphone, stereo, self.size());
        while let Err(error) = me.publish_track(LocalTrack::Audio(track.clone()), options()).await {
            tracing::warn!("sending the microphone: {error}");
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        self.encrypt_with_current_key();
    }

    /// Tells when there's nothing to record, once that has lasted for a
    /// second: not while the sound only moves to another microphone. And sees
    /// when that isn't one but a cable, or no longer.
    async fn watch_microphone(self: Arc<Self>) {
        let (mut told, mut before) = (None, None);
        let mut every = tokio::time::interval(Duration::from_secs(1));
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            let engine = self.clone();
            let look = move || (engine.audio.as_ref().is_some_and(microphone::look), microphone::trouble());
            let Ok((changed, trouble)) = tokio::task::spawn_blocking(look).await else { return };
            if changed {
                self.suit_microphone();
            }
            if trouble == std::mem::replace(&mut before, trouble) && trouble != told {
                told = trouble;
                tracing::info!(?trouble, "the microphone");
                if self.updates.send(Update::Microphone { trouble }).await.is_err() {
                    return;
                }
            }
        }
    }

    /// Where a capture's frames go: WebRTC, and your own tile.
    fn outputs(
        &self,
        video: &NativeVideoSource,
        preview: &FrameSlot,
        latest: Latest,
        wanted: &Arc<()>,
        screen: bool,
    ) -> Outputs {
        let identity = self.room.local_participant().identity().to_string();
        let (frames, ended) = (self.updates.clone(), self.updates.clone());
        Outputs {
            video: video.clone(),
            preview: preview.clone(),
            latest,
            on_preview: Box::new(move || {
                let _ = frames.try_send(Update::VideoFrame { identity: identity.clone(), screen });
            }),
            on_end: Box::new(move || {
                let _ = ended.try_send(Update::CaptureEnded { screen, why: None });
            }),
            on_stall: None,
            on_hidden: Box::new(|| ()),
            wanted: Arc::downgrade(wanted),
        }
    }

    /// Where screen capture number `id` goes. When it stops by itself, it's
    /// replaced without the share ending, if possible.
    fn screen_outputs(
        self: &Arc<Self>,
        home: &Home,
        video: &NativeVideoSource,
        preview: &FrameSlot,
        latest: &Latest,
        wanted: &Arc<()>,
        id: u64,
    ) -> Outputs {
        let lost = |died: bool| {
            let home = home.clone();
            move || {
                let engine = home.lock().unwrap().upgrade();
                if let Some(engine) = engine {
                    crate::rt::runtime().spawn(engine.recapture(id, died));
                }
            }
        };
        let (shown, hidden) = (home.clone(), home.clone());
        Outputs {
            on_preview: Box::new(move || {
                let engine = shown.lock().unwrap().upgrade();
                if let Some(engine) = engine {
                    let identity = engine.room.local_participant().identity().to_string();
                    let _ = engine.updates.try_send(Update::VideoFrame { identity, screen: true });
                }
            }),
            on_hidden: Box::new(move || {
                let engine = hidden.lock().unwrap().upgrade();
                if let Some(engine) = engine {
                    let _ = engine.updates.try_send(Update::ScreenHidden);
                }
            }),
            on_end: Box::new(lost(true)),
            on_stall: Some(Box::new(lost(false))),
            ..self.outputs(video, preview, latest.clone(), wanted, true)
        }
    }

    /// Capture the same screen or window afresh: capture number `id` died
    /// (the portal crashed, or the window was closed), or stalled when the
    /// window changed size. The share itself goes on: the others keep the
    /// last picture until the new one comes, and the sound never stops. The
    /// lock isn't held meanwhile, so stopping and hanging up don't wait.
    ///
    /// A stalled capture stays open until its replacement runs: desktops
    /// announce screen capture starting and stopping (Noctalia shows it in
    /// the middle of the screen), and should see one that never stopped.
    async fn recapture(self: Arc<Self>, id: u64, died: bool) {
        let next = self.captures.fetch_add(1, Ordering::Relaxed);
        let mut tries = 0;
        let (choice, dead, source, preview, latest, hopeless) = loop {
            let mut guard = self.screen.lock().await;
            let Some(share) = guard.as_mut().filter(|share| share.capture_id == id) else { return };
            let since = share.captured.elapsed();
            if since >= RECAPTURE_AT_MOST_EVERY && !share.renewing {
                share.capture_id = next;
                share.renewing = true;
                let choice = share.capture.as_ref().and_then(|(_, session)| session.again());
                let dead = if died { share.capture.take() } else { None };
                if died {
                    share.deaths.retain(|at| at.elapsed() < Duration::from_secs(60));
                    share.deaths.push(Instant::now());
                }
                let hopeless = share.deaths.len() > MOST_DEATHS;
                break (choice, dead, share.source.clone(), share.preview.clone(), share.latest.clone(), hopeless);
            }
            let wait = RECAPTURE_AT_MOST_EVERY.saturating_sub(since).max(Duration::from_millis(50));
            drop(guard);
            tokio::time::sleep(wait).await;
        };
        if let Some(dead) = dead {
            close_capture(dead).await;
        }
        if hopeless {
            tracing::warn!("the screen capture keeps stopping; giving up");
            self.screen_ended(Some("Screen sharing stopped: the system's screen capture keeps failing.")).await;
            return;
        }
        let Some(choice) = choice else {
            self.screen_ended(None).await;
            return;
        };
        loop {
            let outputs = {
                let guard = self.screen.lock().await;
                // Only borrowed: holding on to it would keep the capture wanted.
                let Some(share) = guard.as_ref().filter(|share| share.capture_id == next) else { return };
                self.screen_outputs(&share.home, &source, &preview, &latest, &share.wanted, next)
            };
            let started = tokio::time::timeout(Duration::from_secs(8), screen::start(choice.clone(), outputs)).await;
            let mut guard = self.screen.lock().await;
            let current = guard.as_mut().filter(|share| share.capture_id == next);
            let error = match (started, current) {
                (Ok(Ok(capture)), Some(share)) => {
                    tracing::info!(died, "capturing the screen afresh");
                    let stalled = share.capture.replace(capture);
                    share.renewing = false;
                    share.captured = Instant::now();
                    drop(guard);
                    if let Some(stalled) = stalled {
                        close_capture(stalled).await;
                    }
                    return;
                }
                // Stopped meanwhile.
                (Ok(Ok(capture)), None) => {
                    drop(guard);
                    close_capture(capture).await;
                    return;
                }
                (_, None) => return,
                (Ok(Err(error)), _) => error,
                (Err(_), _) => anyhow::anyhow!("the screen-share portal didn't answer"),
            };
            drop(guard);
            if error.downcast_ref::<Cancelled>().is_some() {
                tracing::info!("what was shared is gone");
                self.screen_ended(Some("Screen sharing stopped: the window you shared was closed.")).await;
                return;
            }
            tries += 1;
            tracing::warn!(tries, "capturing the screen afresh: {error:#}");
            if tries >= RECAPTURE_TRIES {
                self.screen_ended(Some("Screen sharing stopped: the system's screen capture failed.")).await;
                return;
            }
            tokio::time::sleep(RECAPTURE_WAIT).await;
        }
    }

    /// The share can't go on; the window turns it off.
    async fn screen_ended(&self, why: Option<&'static str>) {
        let _ = self.updates.send(Update::CaptureEnded { screen: true, why }).await;
    }

    /// Turn the camera on or off. Others see it as a video track that comes
    /// and goes; your own tile shows it too.
    pub async fn set_camera(&self, on: bool) -> anyhow::Result<()> {
        let mut camera = self.camera.lock().await;
        let identity = self.room.local_participant().identity().to_string();
        if !on {
            if let Some((capture, _)) = camera.take() {
                drop(capture);
                self.unpublish(TrackSource::Camera).await;
                let _ = self.updates.send(Update::VideoStopped { identity, screen: false }).await;
            }
            return Ok(());
        }
        if camera.is_some() {
            return Ok(());
        }
        let resolution = VideoResolution { width: capture::CAMERA_WIDTH, height: capture::CAMERA_HEIGHT };
        let source = NativeVideoSource::new(resolution, false);
        let preview = FrameSlot::default();
        let wanted = Arc::new(());
        let outputs = self.outputs(&source, &preview, Latest::default(), &wanted, false);
        let capture = tokio::task::spawn_blocking(move || Capture::camera(outputs)).await??;
        let track = LocalVideoTrack::create_video_track("camera", RtcVideoSource::Native(source));
        let options = TrackPublishOptions { source: TrackSource::Camera, ..layered(CAMERA_BITRATE) };
        self.room.local_participant().publish_track(LocalTrack::Video(track.clone()), options).await?;
        self.encrypt_with_current_key();
        let _ = self.updates.send(Update::VideoStarted { identity, screen: false, slot: preview }).await;
        *camera = Some((capture, Sending::new(track)));
        Ok(())
    }

    /// Share a screen or window, with the sound of everything on this
    /// computer except Tether (a window: only its own app's, when known). `choice` is what the person picked (on Linux
    /// the system asks instead); if they cancel the system's picker, this
    /// returns [`Cancelled`]. Returns whether sound is shared.
    pub async fn set_screen(self: &Arc<Self>, choice: Option<screen::Choice>) -> anyhow::Result<bool> {
        let mut share = self.screen.lock().await;
        let identity = self.room.local_participant().identity().to_string();
        let Some(choice) = choice else {
            if let Some(share) = share.take() {
                share.stop(self).await;
                let _ = self.updates.send(Update::VideoStopped { identity, screen: true }).await;
            }
            return Ok(false);
        };
        if let Some(share) = share.as_ref() {
            return Ok(share.sound.is_some());
        }

        let resolution = VideoResolution { width: capture::SCREEN_WIDTH, height: capture::SCREEN_HEIGHT };
        // Not marked as a screen: WebRTC then wouldn't send several sizes, and
        // our encoder finds out for itself whether it's text or moving pictures.
        let source = NativeVideoSource::new(resolution, false);
        let preview = FrameSlot::default();
        let latest = Latest::default();
        let wanted = Arc::new(());
        let home = Arc::new(Mutex::new(Arc::downgrade(self)));
        let capture_id = self.captures.fetch_add(1, Ordering::Relaxed);
        let outputs = self.screen_outputs(&home, &source, &preview, &latest, &wanted, capture_id);
        let capture = screen::start(choice, outputs).await?;
        let video = match self.publish_screen(&source).await {
            Ok(video) => video,
            Err(error) => {
                close_capture(capture).await;
                return Err(error);
            }
        };
        // A window shares its own app's sound; a screen, everyone's.
        let app = capture.1.app();
        let sound = match self.share_sound(app.as_ref()).await {
            Ok(sound) => Some(sound),
            Err(error) => {
                tracing::warn!("screen share sound: {error:#}");
                None
            }
        };
        let shared_sound = sound.is_some();
        let _ = self.updates.send(Update::VideoStarted { identity, screen: true, slot: preview.clone() }).await;
        *share = Some(ScreenShare {
            home,
            capture: Some(capture),
            capture_id,
            renewing: false,
            wanted,
            captured: Instant::now(),
            deaths: Vec::new(),
            source,
            preview,
            latest,
            _video: video,
            sound,
        });
        Ok(shared_sound)
    }

    async fn publish_screen(&self, source: &NativeVideoSource) -> anyhow::Result<Sending> {
        let track = LocalVideoTrack::create_video_track("screen", RtcVideoSource::Native(source.clone()));
        let options = TrackPublishOptions { source: TrackSource::Screenshare, ..layered(SCREEN_BITRATE) };
        self.room.local_participant().publish_track(LocalTrack::Video(track.clone()), options).await?;
        self.encrypt_with_current_key();
        Ok(Sending::new(track))
    }

    /// Take the shared screen out of a call whose connection was lost, for
    /// [`Self::carry_on_screen`]. It's captured all along, as the system
    /// would ask again what to share. `None` if there's none, or if the
    /// capture itself is in trouble just then.
    pub async fn keep_screen(&self) -> Option<ScreenShare> {
        self.screen.lock().await.take_if(|share| share.capture.is_some() && !share.renewing)
    }

    /// Go on sharing what was shared before the call was joined again.
    pub async fn carry_on_screen(self: &Arc<Self>, mut share: ScreenShare) -> anyhow::Result<()> {
        let mut screen = self.screen.lock().await;
        *share.home.lock().unwrap() = Arc::downgrade(self);
        self.captures.fetch_max(share.capture_id + 1, Ordering::Relaxed);
        share._video = match self.publish_screen(&share.source).await {
            Ok(video) => video,
            Err(error) => {
                share.close().await;
                return Err(error);
            }
        };
        if let Some(sound) = &share.sound
            && let Err(error) = self.publish_sound(&sound.source).await
        {
            tracing::warn!("screen share sound: {error:#}");
        }
        let identity = self.room.local_participant().identity().to_string();
        let _ = self.updates.send(Update::VideoStarted { identity, screen: true, slot: share.preview.clone() }).await;
        *screen = Some(share);
        Ok(())
    }

    /// Capture the computer's sound and publish it.
    async fn share_sound(&self, app: Option<&screen::App>) -> anyhow::Result<Sound> {
        let screen::Sound { _keep: capture, mut chunks } = screen::sound(app).await?;
        // These options don't touch this sound: a native source's audio goes
        // straight to the sender, unprocessed. But WebRTC keeps one set of
        // processing switches for the whole call, and publishing a source
        // applies its options to them: turning echo cancelling off here
        // turned it off for the microphone, so the other side heard
        // themselves through the speakers whenever the screen was shared.
        // Match the microphone's.
        let source = NativeAudioSource::new(microphone::options(), SOUND_RATE, 2, 50);
        let feed = tokio::spawn({
            let source = source.clone();
            async move {
                let mut backlog = Backlog::default();
                while let Some(samples) = chunks.recv().await {
                    for _ in 0..backlog.skip(chunks.len()) {
                        let _ = chunks.try_recv();
                    }
                    debug_assert_eq!(samples.len(), SOUND_CHUNK);
                    let frame = AudioFrame {
                        data: samples.into(),
                        sample_rate: SOUND_RATE,
                        num_channels: 2,
                        samples_per_channel: SOUND_RATE / 100,
                    };
                    if source.capture_frame(&frame).await.is_err() {
                        break;
                    }
                }
            }
        });
        if let Err(error) = self.publish_sound(&source).await {
            feed.abort();
            return Err(error);
        }
        Ok(Sound { _capture: capture, feed, source })
    }

    async fn publish_sound(&self, source: &NativeAudioSource) -> anyhow::Result<()> {
        let track = LocalAudioTrack::create_audio_track("screen-sound", RtcAudioSource::Native(source.clone()));
        let options = opus(TrackSource::ScreenshareAudio, false, self.size());
        self.room.local_participant().publish_track(LocalTrack::Audio(track), options).await?;
        self.encrypt_with_current_key();
        Ok(())
    }

    /// Play someone's voice (or their shared screen's sound) as loud as it's
    /// set now; all their devices follow it.
    pub fn volume_changed(&self, identity: &str, screen: bool) {
        let level = self.level(identity, screen);
        for sound in self.sounds.lock().unwrap().iter() {
            if sound.screen == screen && volume::person(&sound.identity) == volume::person(identity) {
                sound.track.rtc_track().set_volume(level);
            }
        }
    }

    /// Hear nobody (screens' sound included), or everyone again at the
    /// volume each was at, as the switch is now.
    pub fn deafened(&self) {
        for sound in self.sounds.lock().unwrap().iter() {
            sound.track.rtc_track().set_volume(self.level(&sound.identity, sound.screen));
        }
    }

    /// How loud someone talks right now, from 0 to 1.
    pub fn loudness(&self, identity: &str) -> f64 {
        let sounds = self.sounds.lock().unwrap();
        let heard = sounds.iter().find(|sound| !sound.screen && sound.identity == identity);
        heard.and_then(|sound| sound.voice.as_ref()?.loudness()).unwrap_or_else(|| self.said(identity))
    }

    /// What the voice of a track was like since this was asked last.
    fn voice_lately(&self, track: &TrackSid) -> Option<loud::Voice> {
        let sounds = self.sounds.lock().unwrap();
        sounds.iter().find(|sound| sound.track.sid() == *track)?.voice.as_ref()?.lately()
    }

    /// How loud you do.
    pub fn my_loudness(&self) -> f64 {
        loud::mine().unwrap_or_else(|| self.said(self.room.local_participant().identity().as_str()))
    }

    /// What the server says, a few times a second.
    fn said(&self, identity: &str) -> f64 {
        self.said.lock().unwrap().get(identity).map_or(0.0, |level| loud::said(*level))
    }

    /// How loud someone plays right now.
    fn level(&self, identity: &str, screen: bool) -> f64 {
        if self.switches.deafened() { 0.0 } else { volume::get(identity, screen) }
    }

    /// The chosen microphone wasn't there as the call started, so it's the
    /// default one until this one is plugged in.
    async fn wait_for_microphone(self: Arc<Self>) {
        loop {
            tokio::time::sleep(LOOK_FOR_MICROPHONE_EVERY).await;
            let engine = self.clone();
            let found = tokio::task::spawn_blocking(move || {
                let there = engine.audio.as_ref().and_then(microphone::is_there);
                if there == Some(true) {
                    engine.sound_changed(microphone::Change::Device);
                }
                // Or another one was chosen meanwhile, and that's in use.
                there != Some(false)
            });
            if found.await.unwrap_or(true) {
                return;
            }
        }
    }

    pub fn has_microphone(&self) -> bool {
        self.has_microphone
    }

    /// Where the pictures went, if there were any.
    fn stop_receiving(&self, identity: &str, screen: bool) -> Option<FrameSlot> {
        let (before, slot) = self.receiving.lock().unwrap().remove(&(identity.to_owned(), screen))?;
        before.abort();
        Some(slot)
    }

    /// Tell the window that someone's camera, screen or its sound has ended.
    async fn gone(
        &self,
        publication: &RemoteTrackPublication,
        participant: &RemoteParticipant,
        sender: &async_channel::Sender<Update>,
    ) {
        let (identity, source) = (participant.identity().to_string(), publication.source());
        let ok = {
            let mut readable = self.readable.lock().unwrap();
            readable.get_mut(&identity).is_some_and(|all| all.ended(&publication.sid()))
        };
        if ok {
            let _ = sender.send(Update::Encryption { identity: identity.clone(), ok }).await;
        }
        let update = if publication.kind() == TrackKind::Video {
            let screen = source == TrackSource::Screenshare;
            self.stop_receiving(&identity, screen);
            Update::VideoStopped { identity, screen }
        } else if source == TrackSource::ScreenshareAudio {
            Update::ScreenSound { identity, present: false }
        } else {
            return;
        };
        let _ = sender.send(update).await;
    }

    /// Whether this track is being asked for anew.
    fn is_renewing(&self, track: &TrackSid) -> bool {
        self.renewals.lock().unwrap().get(track).is_some_and(|renewal| renewal.since.is_some())
    }

    /// This track is here: since when it was being asked for anew, if it was,
    /// and how often in a row that has been.
    fn renewed(&self, track: &TrackSid) -> (Option<Instant>, u32) {
        match self.renewals.lock().unwrap().get_mut(track) {
            Some(renewal) => (renewal.since.take(), renewal.tries),
            None => (None, 0),
        }
    }

    /// Ask anew for a track that has stopped coming, until it's here or gone
    /// for good.
    async fn renew(self: Arc<Self>, publication: RemoteTrackPublication) {
        let sid = publication.sid();
        let mut patience = Duration::from_secs(5);
        while self.is_renewing(&sid) {
            publication.set_subscribed(false);
            tokio::time::sleep(LET_GO).await;
            if !self.is_renewing(&sid) {
                break;
            }
            publication.set_subscribed(true);
            tokio::time::sleep(patience).await;
            patience = (patience * 2).min(Duration::from_secs(60));
        }
    }

    /// Looks after how a track gets here: the log is told how well, the window
    /// whether it can be decrypted, and once nothing comes of it any more it's
    /// asked for anew.
    async fn look_after(
        self: Arc<Self>,
        track: RemoteTrack,
        publication: RemoteTrackPublication,
        participant: RemoteParticipant,
        tries: u32,
    ) {
        let identity = participant.identity().to_string();
        let audio = matches!(track, RemoteTrack::Audio(_));
        let mut interval = tokio::time::interval(Duration::from_secs(2));
        let mut told = InboundRtpStats::default();
        let mut told_at = Instant::now();
        let mut tell = Instant::now() + tell_every().min(Duration::from_secs(15));
        let mut watch = Watch::new(source(&publication).patience(), ANSWER_WITHIN, tries, Instant::now());
        loop {
            interval.tick().await;
            let Ok(stats) = track.get_stats().await else { continue };
            let mut answers = answers(&stats);
            let inbound = stats.into_iter().find_map(|stat| match stat {
                RtcStats::InboundRtp(inbound) => Some(inbound),
                _ => None,
            });
            if inbound.is_none() {
                // Nothing has come of it yet, so it doesn't know its connection.
                let Ok(all) = self.room.get_stats().await else { continue };
                answers = self::answers(&all.publisher_stats) + self::answers(&all.subscriber_stats);
            }
            let inbound = inbound.unwrap_or_default();
            let now = Instant::now();
            if now >= tell {
                if audio && let Some(arrived) = arrived(&told, &inbound) {
                    let voice = self.voice_lately(&track.sid()).map_or(String::new(), |voice| format!("; {voice}"));
                    tracing::info!(%identity, "sound arriving: {arrived}{voice}");
                }
                if !audio && let Some(seen) = seen(&told, &inbound, told_at.elapsed()) {
                    tracing::info!(%identity, "video arriving: {seen}");
                }
                told = inbound.clone();
                told_at = now;
                tell = told_at + tell_every();
            }
            let so_far = Arrived {
                packets: inbound.received.packets_received,
                lost: inbound.received.packets_lost,
                made: if audio {
                    inbound.inbound.total_samples_received.saturating_sub(inbound.inbound.concealed_samples)
                } else {
                    inbound.inbound.frames_decoded.into()
                },
            };
            let ok = self.readable.lock().unwrap().entry(identity.clone()).or_default().look(track.sid(), so_far, now);
            if let Some(ok) = ok {
                if !ok {
                    tracing::warn!(%identity, "media arriving but none of it decrypts");
                }
                if self.updates.send(Update::Encryption { identity: identity.clone(), ok }).await.is_err() {
                    break;
                }
            }

            if publication.is_muted()
                || (!audio && self.wants(&track.sid()).min(*self.most.lock().unwrap()) == Most::Nothing)
                || self.room.connection_state() != ConnectionState::Connected
                || participant.connection_quality() == ConnectionQuality::Lost
            {
                watch.rest(now);
            }
            let come = Come {
                bytes: inbound.inbound.bytes_received,
                pictures: (!audio).then_some(inbound.inbound.frames_decoded),
                answers,
            };
            if let Some(tries) = watch.look(come, now) {
                let source = publication.source();
                tracing::warn!(%identity, ?source, tries, "nothing comes of it any more, asking for it anew");
                self.renewals.lock().unwrap().insert(track.sid(), Renewal { tries, since: Some(now) });
                let renewal = tokio::spawn(self.clone().renew(publication));
                self.tasks.lock().unwrap().push(renewal);
                break;
            }
        }
    }

    /// Who looks after this track from now on, if anyone.
    fn watch(&self, track: TrackSid, watch: Option<tokio::task::JoinHandle<()>>) {
        let mut watching = self.watching.lock().unwrap();
        let before = match watch {
            Some(watch) => watching.insert(track, watch),
            None => watching.remove(&track),
        };
        if let Some(before) = before {
            before.abort();
        }
    }

    /// Tell the server at once when this computer is in another network.
    async fn follow_the_network(self: Arc<Self>, server: Arc<Server>) {
        let mut here = Here::default();
        loop {
            tokio::time::sleep(network::LOOK_EVERY).await;
            if let Err(error) = server.find().await {
                tracing::debug!("where is the server? {error}");
            }
            if self.room.connection_state() != ConnectionState::Connected {
                // Already at it, and it'll be connected from wherever it is then.
                here = Here::default();
            } else if here.moved(&server) {
                tracing::info!("in another network");
                if let Err(error) = self.room.simulate_scenario(SimulateScenario::SignalReconnect).await {
                    tracing::warn!("couldn't connect anew: {error}");
                }
            }
        }
    }

    /// Everyone else in the room.
    pub fn identities(&self) -> HashSet<String> {
        self.room.remote_participants().keys().map(ToString::to_string).collect()
    }

    /// Ask for someone's camera or screen no bigger than it's shown, at `size`
    /// pixels on its shorter side (0: nobody sees it): small tiles then cost
    /// little to receive and decode, and once nobody needs the big picture its
    /// sender stops making it. Bigger at once, smaller only after a while.
    pub fn set_shown_size(&self, identity: &str, screen: bool, size: i32) {
        let _runtime = crate::rt::runtime().enter();
        let Some(participant) = self.room.remote_participants().remove(&ParticipantIdentity::from(identity.to_owned()))
        else {
            return;
        };
        let which = if screen { TrackSource::Screenshare } else { TrackSource::Camera };
        for (sid, publication) in participant.track_publications() {
            if publication.source() != which || !publication.is_subscribed() {
                continue;
            }
            let now = Instant::now();
            let mut all = self.asked.lock().unwrap();
            let asked = all.entry(sid).or_insert_with(|| Asked::new(source(&publication)));
            let whole = whole(&publication);
            asked.is(whole.unwrap_or_default());
            if size == 0 {
                asked.want(Most::Nothing, now);
            } else if whole.is_some() {
                asked.shown(size, now);
            } else {
                // There's nothing smaller.
                asked.want(Most::Whole, now);
            }
            drop(all);
            self.ask_for(&publication);
        }
    }

    /// Ask for a video in the size it's wanted in, or that there's room for.
    fn ask_for(&self, publication: &RemoteTrackPublication) {
        let most = *self.most.lock().unwrap();
        let mut all = self.asked.lock().unwrap();
        let asked = all.entry(publication.sid()).or_insert_with(|| Asked::new(source(publication)));
        let Some(ask) = asked.ask(most) else { return };
        drop(all);
        tracing::info!(source = ?publication.source(), ?ask, "asking for video");
        let (size, pictures) = ask.of(source(publication));
        let quality = size.map(|size| match size {
            Size::Low => VideoQuality::Low,
            Size::Medium => VideoQuality::Medium,
            Size::High => VideoQuality::High,
        });
        publication.request_video(quality, pictures);
    }

    /// How much of a video there's a use for.
    fn wants(&self, video: &TrackSid) -> Most {
        self.asked.lock().unwrap().get(video).map(Asked::wanted).unwrap_or_default()
    }

    /// The cameras and screens that are coming in.
    fn videos(&self) -> Vec<RemoteTrackPublication> {
        let participants = self.room.remote_participants();
        let all = participants.values().flat_map(|participant| participant.track_publications().into_values());
        all.filter(|publication| {
            publication.kind() == TrackKind::Video
                && publication.is_subscribed()
                && !publication.is_muted()
                && self.wants(&publication.sid()) > Most::Nothing
        })
        .collect()
    }

    /// Keeps the pictures from taking more than the connection has, and then
    /// the voices.
    async fn leave_room_for_voices(self: Arc<Self>, mut line: Line, mut voices: Voices, server: Arc<Server>) {
        let (word, words) = watch::channel(Vec::new());
        tokio::spawn(say(self.room.local_participant(), words));
        loop {
            // While all is well it's enough to look now and then.
            for _ in 0..3 {
                tokio::time::sleep(LOOK_EVERY).await;
                if !voices.calm() || !self.videos().is_empty() {
                    break;
                }
            }
            let videos = self.videos();
            let Ok(all) = self.room.get_stats().await else { continue };
            let mut look = Look::default();
            for stat in all.publisher_stats.iter().chain(&all.subscriber_stats) {
                note(&mut look, stat);
            }
            if let Some(pair) = path(&all.subscriber_stats).or_else(|| path(&all.publisher_stats)) {
                look.path.clone_from(&pair.rtc.id);
                let pair = &pair.candidate_pair;
                look.answer = (pair.responses_received, pair.current_round_trip_time * 1e3);
                look.sent.room = pair.available_outgoing_bitrate;
            }
            {
                let asked = self.asked.lock().unwrap();
                look.videos.extend(videos.iter().map(|video| {
                    let asked = asked.get(&video.sid());
                    let (size, whole) = asked.map(Asked::sizes).unwrap_or_default();
                    Video {
                        screen: video.source() == TrackSource::Screenshare,
                        wanted: asked.map(Asked::wanted).unwrap_or_default(),
                        size,
                        whole,
                    }
                }));
            }
            let now = Instant::now();
            let changed = line.look(&look, now);
            let pictures = Some(line.most()).filter(|most| !videos.is_empty() && *most > Most::Nothing);
            for note in voices.look(&look, pictures, now) {
                tracing::info!("{note}");
            }
            if let Some(here) = server.way_to() {
                *KNOWN.lock().unwrap() = Some((here, line.known(now), voices.known(now)));
            }
            self.agree_on_voices(&voices, &word, now);
            let Some((most, state)) = changed else { continue };
            tracing::info!(?most, "the connection: {state}");
            let before = std::mem::replace(&mut *self.most.lock().unwrap(), most);
            videos.iter().for_each(|video| self.ask_for(video));
            // The picture stands still for a while, for a reason.
            if (before == Most::Nothing) != (most == Most::Nothing) {
                let update = Update::TooSlow(most == Most::Nothing);
                if self.updates.send(update).await.is_err() {
                    break;
                }
            }
        }
    }

    /// One's own voice as big as there's room for everywhere, and the others'
    /// as big as there's room for here.
    fn agree_on_voices(&self, voices: &Voices, says: &watch::Sender<Vec<u8>>, now: Instant) {
        // Nothing can be said while the connection is being got back.
        if self.room.connection_state() != ConnectionState::Connected {
            return;
        }
        let others = self.others();
        let (size, word) = {
            let mut asks = self.asks.lock().unwrap();
            asks.mine = voices.mine();
            (asks.size(&others, now), asks.say(voices.theirs(), &others, now))
        };
        self.send_sounds(size);
        if let Some(word) = word {
            says.send_replace(word);
        }
    }

    fn others(&self) -> Vec<String> {
        self.identities().into_iter().collect()
    }

    /// How big one's own sounds are to be.
    fn size(&self) -> Voice {
        self.asks.lock().unwrap().size(&self.others(), Instant::now())
    }

    /// The microphone's sound, and a shared screen's, are this big from now on.
    fn send_sounds(&self, size: Voice) {
        let ours = self.room.local_participant().track_publications();
        let mut told = self.told.lock().unwrap();
        told.retain(|sid, _| ours.contains_key(sid));
        for (sid, publication) in ours {
            let Some(LocalTrack::Audio(track)) = publication.track() else { continue };
            let options = publication.publish_options();
            let Some(published) = options.audio_encoding else { continue };
            let bits = size.bits(full_quality(options.source, options.stereo));
            let told = told.entry(sid).or_insert_with(|| Told::new(published.max_bitrate as u32, voices::AROUND));
            if let Some(tell) = told.want(bits) {
                tracing::info!("the {} goes out with {} kbit/s", track.name(), bits / 1000);
                self.tell_size(&track, tell);
            }
        }
    }

    fn tell_size(&self, track: &LocalAudioTrack, bits: u32) {
        match track.set_max_bitrate(bits.into()) {
            Ok(()) => self.resized.notify_one(),
            Err(error) => tracing::warn!("another size for the {}: {error}", track.name()),
        }
    }

    /// WebRTC may make another size of the one it's told.
    async fn correct_sizes(self: Arc<Self>) {
        loop {
            self.resized.notified().await;
            // It keeps its statistics for 50 ms.
            tokio::time::sleep(Duration::from_millis(100)).await;
            for (sid, publication) in self.room.local_participant().track_publications() {
                let Some(LocalTrack::Audio(track)) = publication.track() else { continue };
                let Some(has) = track.get_stats().await.ok().and_then(|stats| encoder(&stats)) else { continue };
                let tell = self.told.lock().unwrap().get_mut(&sid).and_then(|told| told.has(has));
                if let Some(tell) = tell {
                    tracing::debug!("the {} has {has} bit/s, so {tell} it is", track.name());
                    self.tell_size(&track, tell);
                }
            }
        }
    }

    pub async fn leave(&self) {
        // First: when Tether quits, there isn't much time.
        microphone::remember();
        self.camera.lock().await.take();
        if let Some(share) = self.screen.lock().await.take() {
            share.stop(self).await;
        }
        for handle in self.tasks.lock().unwrap().drain(..) {
            handle.abort();
        }
        for (_, (handle, _)) in self.receiving.lock().unwrap().drain() {
            handle.abort();
        }
        for (_, handle) in self.watching.lock().unwrap().drain() {
            handle.abort();
        }
        // Without a connection there may be nobody to say goodbye to.
        match tokio::time::timeout(Duration::from_secs(5), self.room.close()).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::warn!("leaving the call: {error}"),
            Err(_) => tracing::warn!("leaving the call took too long"),
        }
        self.switches.use_microphone(None);
    }
}

/// How a sound is sent, the microphone's or a shared screen's. Without DTX,
/// which thins quiet speech and breathing into comfort noise. Each packet of
/// the microphone's carries the two before it as well, for when some don't
/// arrive, so that one takes three times what it's made with.
fn opus(source: TrackSource, stereo: bool, size: Voice) -> TrackPublishOptions {
    TrackPublishOptions {
        source,
        dtx: false,
        red: source == TrackSource::Microphone,
        stereo,
        audio_encoding: Some(AudioEncoding { max_bitrate: size.bits(full_quality(source, stereo)).into() }),
        ..Default::default()
    }
}

/// As many bits a second as Opus needs to lose nothing of a voice, or of music
/// in stereo. (LiveKit's default for a voice is 48 kbit/s.)
fn full_quality(source: TrackSource, stereo: bool) -> u32 {
    if stereo || source == TrackSource::ScreenshareAudio { 128_000 } else { 64_000 }
}

/// At most this much for a video, with all its sizes; the connection's own
/// limits still apply. A game in 1080p has a use for all of it.
const SCREEN_BITRATE: u64 = 8_000_000;
const CAMERA_BITRATE: u64 = 2_500_000;

/// How videos are sent: once, as VP9 with a quarter and a half of the size
/// inside, and every other frame left out if need be. The server passes on to
/// each viewer what their connection and their window have room for, and a
/// sender with little upload stops making the bigger ones, instead of
/// everyone getting a picture that freezes.
fn layered(max_bitrate: u64) -> TrackPublishOptions {
    TrackPublishOptions {
        video_codec: VideoCodec::VP9,
        // The one encoder that makes these (`layered_vp9_encoder.cpp`).
        video_encoder: VideoEncoderBackend::Software,
        scalability_mode: Some("L3T2_KEY".into()),
        simulcast: false,
        video_encoding: Some(VideoEncoding { max_bitrate, max_framerate: 30.0 }),
        // A computer that can't keep up sends a smaller picture before a jerky one.
        degradation_preference: Some(DegradationPreference::Balanced),
        ..Default::default()
    }
}

async fn receive_video(
    track: RemoteVideoTrack,
    identity: String,
    screen: bool,
    slot: FrameSlot,
    asked: Arc<Mutex<HashMap<TrackSid, Asked>>>,
    sender: async_channel::Sender<Update>,
) {
    let mut stream = NativeVideoStream::new(track.rtc_track());
    let spare = Spare::default();
    let mut size = (0, 0);
    while let Some(frame) = stream.next().await {
        let buffer = &frame.buffer;
        let (width, height) = (buffer.width(), buffer.height());
        if width == 0 || height == 0 {
            continue;
        }
        // Again whenever it changes: with how it's shown, or how well it gets here.
        if std::mem::replace(&mut size, (width, height)) != (width, height) {
            tracing::info!(%identity, screen, width, height, "receiving video");
            if let Some(asked) = asked.lock().unwrap().get_mut(&track.sid()) {
                asked.arrives(width.min(height) as i32, Instant::now());
            }
        }
        let mut rgba = spare.pixels((width * height * 4) as usize);
        // libyuv names formats by word order: its "ABGR" is R, G, B, A in memory.
        buffer.to_argb(VideoFormatType::ABGR, &mut rgba, width * 4, width as i32, height as i32);
        if slot.put(Frame { width, height, rgba })
            && sender.send(Update::VideoFrame { identity: identity.clone(), screen }).await.is_err()
        {
            break;
        }
    }
    let _ = sender.send(Update::VideoStopped { identity, screen }).await;
}

/// How often the call server has answered whether it's still there.
fn answers(stats: &[RtcStats]) -> u64 {
    let pairs = stats.iter().filter_map(|stat| match stat {
        RtcStats::CandidatePair(pair) => Some(pair.candidate_pair.responses_received),
        _ => None,
    });
    pairs.sum()
}

/// How many bits a second the encoder of one's own track has.
fn encoder(stats: &[RtcStats]) -> Option<u32> {
    stats.iter().find_map(|stat| match stat {
        RtcStats::OutboundRtp(sound) => Some(sound.outbound.target_bitrate as u32),
        _ => None,
    })
}

/// What the counters say about the connection.
fn note(look: &mut Look, stat: &RtcStats) {
    match stat {
        RtcStats::InboundRtp(inbound) => {
            let stream = look.streams.entry(inbound.stream.ssrc).or_default();
            stream.sound = inbound.stream.kind == "audio";
            stream.bytes = inbound.inbound.bytes_received + inbound.inbound.header_bytes_received;
            stream.at = inbound.rtc.timestamp as f64 * 1e-3;
            stream.packets = inbound.received.packets_received;
            stream.lost = inbound.received.packets_lost;
            stream.held =
                (inbound.inbound.jitter_buffer_emitted_count, inbound.inbound.jitter_buffer_minimum_delay * 1e3);
        }
        RtcStats::RemoteOutboundRtp(report) => {
            let stream = look.streams.entry(report.stream.ssrc).or_default();
            let took = report.rtc.timestamp as f64 * 1e-3 - report.remote_outbound.remote_timestamp;
            stream.report = Some((report.remote_outbound.reports_sent, took));
        }
        RtcStats::OutboundRtp(outbound) if outbound.stream.kind == "audio" => {
            look.sent.packets += outbound.sent.packets_sent;
        }
        RtcStats::OutboundRtp(outbound) => {
            look.sent.other_bytes += outbound.sent.bytes_sent + outbound.outbound.header_bytes_sent;
        }
        RtcStats::RemoteInboundRtp(report) if report.stream.kind == "audio" => {
            look.sent.lost += report.received.packets_lost;
        }
        _ => {}
    }
}

/// The way to the call server that's in use. Others can be nominated as well,
/// as with a VPN beside the Wi-Fi, but are only tried now and then: going by
/// one of them, the server would seem to answer no more.
fn path(stats: &[RtcStats]) -> Option<&CandidatePairStats> {
    let used = stats.iter().find_map(|stat| match stat {
        RtcStats::Transport(transport) => Some(&transport.transport.selected_candidate_pair_id),
        _ => None,
    })?;
    stats.iter().find_map(|stat| match stat {
        RtcStats::CandidatePair(pair) if pair.rtc.id == *used => Some(pair),
        _ => None,
    })
}

/// What it is that someone sends.
fn source(publication: &RemoteTrackPublication) -> Source {
    let computer = from_computer(&publication.mime_type());
    match publication.source() {
        TrackSource::Camera => Source::Camera { computer },
        TrackSource::Screenshare => Source::Screen { computer },
        TrackSource::ScreenshareAudio => Source::ScreenSound,
        _ => Source::Voice,
    }
}

/// How big a video is on its shorter side, as its sender says; none if there's
/// nothing smaller to ask for.
fn whole(publication: &RemoteTrackPublication) -> Option<i32> {
    let TrackDimension(width, height) = publication.dimension();
    publication.simulcasted().then_some(width.min(height) as i32)
}

/// How often the log says how sound and video are getting there.
fn tell_every() -> Duration {
    // Test rigs look closer.
    Duration::from_secs(if std::env::var_os("TETHER_TEST_SCREEN").is_some() { 2 } else { 60 })
}

/// How someone's video got here in the `time` since `before`, for the log: a
/// picture that froze is long gone by the time somebody looks into it.
fn seen(before: &InboundRtpStats, now: &InboundRtpStats, time: Duration) -> Option<String> {
    let packets = now.received.packets_received.checked_sub(before.received.packets_received).filter(|new| *new > 0)?;
    let lost = now.received.packets_lost.saturating_sub(before.received.packets_lost).max(0) as f64;
    let (now, before) = (&now.inbound, &before.inbound);
    let time = time.as_secs_f64().max(0.001);
    let pictures = now.frames_decoded.saturating_sub(before.frames_decoded);
    let waited = (now.jitter_buffer_delay - before.jitter_buffer_delay).max(0.0);
    let out = now.jitter_buffer_emitted_count.saturating_sub(before.jitter_buffer_emitted_count).max(1);
    Some(format!(
        "{:.0} pictures a second, {}x{}, {:.1} Mbit/s, roughness {} of 255, {:.1}% lost, {:.0} ms held back, stuck {} times, \
         asked for {} whole pictures",
        f64::from(pictures) / time,
        now.frame_width,
        now.frame_height,
        now.bytes_received.saturating_sub(before.bytes_received) as f64 * 8.0 / time / 1e6,
        now.qp_sum.saturating_sub(before.qp_sum) / u64::from(pictures).max(1),
        100.0 * lost / (lost + packets as f64),
        1_000.0 * waited / out as f64,
        now.freeze_count.saturating_sub(before.freeze_count),
        now.pli_count.saturating_sub(before.pli_count),
    ))
}

/// Says to everybody in the call how big their voices may be, the newest word
/// first. One that takes too long isn't waited for: it's said again anyway.
async fn say(ourselves: LocalParticipant, mut words: watch::Receiver<Vec<u8>>) {
    while words.changed().await.is_ok() {
        let payload = words.borrow_and_update().clone();
        let packet = DataPacket { payload, topic: Some(voices::TOPIC.into()), reliable: true, ..Default::default() };
        match tokio::time::timeout(SAID_WITHIN, ourselves.publish_data(packet)).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::warn!("asking for voices of another size: {error}"),
            Err(_) => tracing::warn!("asking for voices of another size took too long"),
        }
    }
}

/// What your own voice is like, every so often, for the log.
async fn tell_voice() {
    // That was the last call's.
    loud::mine_lately();
    let mut interval = tokio::time::interval(tell_every());
    loop {
        interval.tick().await;
        if let Some(voice) = loud::mine_lately() {
            tracing::info!("the microphone: {voice}");
        }
    }
}

/// How a video of ours went out, every so often, for the log: whether it's
/// this computer or its connection that has made the picture small or jerky.
async fn tell_sending(track: LocalVideoTrack) {
    let mut interval = tokio::time::interval(tell_every());
    let mut before = OutboundRtpStats::default();
    let mut at = Instant::now();
    loop {
        interval.tick().await;
        let Ok(stats) = track.get_stats().await else { continue };
        let Some(now) = stats.into_iter().find_map(|stat| match stat {
            RtcStats::OutboundRtp(outbound) => Some(outbound),
            _ => None,
        }) else {
            continue;
        };
        let time = std::mem::replace(&mut at, Instant::now()).elapsed().as_secs_f64().max(0.001);
        // One of each size.
        let pictures = now.outbound.frames_encoded.saturating_sub(before.outbound.frames_encoded);
        if pictures > 0 {
            let (new, old) = (&now.outbound, &before.outbound);
            tracing::info!(
                "video sent: {:.0} pictures a second, {}x{}, {:.1} Mbit/s, limited by {:?}, {:.0} ms to encode a picture",
                new.frames_per_second,
                new.frame_width,
                new.frame_height,
                now.sent.bytes_sent.saturating_sub(before.sent.bytes_sent) as f64 * 8.0 / time / 1e6,
                new.quality_limitation_reason,
                1_000.0 * (new.total_encode_time - old.total_encode_time).max(0.0) / f64::from(pictures),
            );
        }
        before = now;
    }
}

/// How someone's sound got here since `before`, for the log. When somebody
/// sounded bad, nobody can tell afterwards whether it was the way here or
/// their microphone.
fn arrived(before: &InboundRtpStats, now: &InboundRtpStats) -> Option<String> {
    let packets = now.received.packets_received.checked_sub(before.received.packets_received).filter(|new| *new > 0)?;
    let lost = now.received.packets_lost.saturating_sub(before.received.packets_lost).max(0) as f64;
    let since = |now: u64, before: u64| now.saturating_sub(before) as f64;
    let (now_in, before_in) = (&now.inbound, &before.inbound);
    let samples = since(now_in.total_samples_received, before_in.total_samples_received).max(1.0);
    let made_up = since(now_in.concealed_samples, before_in.concealed_samples);
    let played = since(now_in.jitter_buffer_emitted_count, before_in.jitter_buffer_emitted_count).max(1.0);
    let waited = (now_in.jitter_buffer_delay - before_in.jitter_buffer_delay).max(0.0);
    Some(format!(
        "{:.1}% lost, {:.1}% made up, {:.0} ms held back, jitter {:.0} ms",
        100.0 * lost / (lost + packets as f64),
        100.0 * made_up / samples,
        1_000.0 * waited / played,
        1_000.0 * now.received.jitter,
    ))
}

/// Test rigs: a quiet 440 Hz tone instead of a microphone.
async fn play_tone(source: NativeAudioSource) {
    const RATE: u32 = 48_000;
    const CHUNK: usize = 480; // 10 ms
    let mut phase = 0f32;
    let mut interval = tokio::time::interval(std::time::Duration::from_millis(10));
    loop {
        interval.tick().await;
        let samples: Vec<i16> = (0..CHUNK)
            .map(|_| {
                phase = (phase + 440.0 / RATE as f32) % 1.0;
                ((phase * std::f32::consts::TAU).sin() * 6000.0) as i16
            })
            .collect();
        let frame =
            AudioFrame { data: samples.into(), sample_rate: RATE, num_channels: 1, samples_per_channel: CHUNK as u32 };
        if source.capture_frame(&frame).await.is_err() {
            break;
        }
    }
}

/// Test rigs: log how loud each person is, once a second.
async fn measure_audio(track: RemoteAudioTrack, identity: String, source: String) {
    let mut stream = NativeAudioStream::new(track.rtc_track(), 48_000, 1);
    let (mut sum, mut count) = (0f64, 0usize);
    while let Some(frame) = stream.next().await {
        for sample in frame.data.iter() {
            sum += f64::from(*sample) * f64::from(*sample);
        }
        count += frame.data.len();
        if count >= 48_000 {
            let rms = (sum / count as f64).sqrt();
            tracing::info!(%identity, %source, rms = rms as i64, "test audio level");
            (sum, count) = (0.0, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use livekit::webrtc::stats::TransportStats;

    #[test]
    fn how_sound_arrived_is_told_for_the_time_since() {
        let mut before = InboundRtpStats::default();
        (before.received.packets_received, before.received.packets_lost) = (1_000, 500);
        (before.inbound.total_samples_received, before.inbound.concealed_samples) = (960_000, 480_000);
        (before.inbound.jitter_buffer_emitted_count, before.inbound.jitter_buffer_delay) = (900_000, 90_000.0);
        assert_eq!(arrived(&before, &before), None, "nothing new");
        let mut now = before.clone();
        now.received.packets_received += 2_970;
        now.received.packets_lost += 30;
        now.received.jitter = 0.004;
        now.inbound.total_samples_received += 2_880_000;
        now.inbound.concealed_samples += 14_400;
        now.inbound.jitter_buffer_emitted_count += 2_880_000;
        now.inbound.jitter_buffer_delay += 2_880_000.0 * 0.06;
        let told = arrived(&before, &now);
        assert_eq!(told.as_deref(), Some("1.0% lost, 0.5% made up, 60 ms held back, jitter 4 ms"));
    }

    #[test]
    fn the_way_to_the_server_is_the_one_in_use() {
        let pair = |id: &str, answers| {
            let mut pair = CandidatePairStats::default();
            pair.rtc.id = id.into();
            (pair.candidate_pair.nominated, pair.candidate_pair.responses_received) = (true, answers);
            RtcStats::CandidatePair(pair)
        };
        let transport = |id: &str| {
            let mut transport = TransportStats::default();
            transport.transport.selected_candidate_pair_id = id.into();
            RtcStats::Transport(transport)
        };
        let answers = |stats: &[RtcStats]| path(stats).map(|pair| pair.candidate_pair.responses_received);
        let all = [pair("one", 3), pair("two", 50), transport("two"), pair("three", 1)];
        assert_eq!(answers(&all), Some(50));
        assert_eq!(answers(&[pair("one", 3), transport("")]), None, "none works yet");
        assert_eq!(answers(&[]), None);
    }

    #[test]
    fn whoever_is_muted_stays_muted_however_often_the_call_connects() {
        let microphone = || {
            let _runtime = crate::rt::runtime().enter();
            let source = NativeAudioSource::new(AudioSourceOptions::default(), 48_000, 1, 100);
            LocalAudioTrack::create_audio_track("microphone", RtcAudioSource::Native(source))
        };
        let heard = |microphone: &LocalAudioTrack| {
            assert_eq!(microphone.is_enabled(), !microphone.is_muted());
            microphone.is_enabled()
        };
        let switches = Switches::default();
        let first = microphone();
        // Muted while the call was still connecting.
        switches.set_microphone(false);
        switches.use_microphone(Some(&first));
        assert!(!heard(&first));
        switches.set_microphone(true);
        assert!(heard(&first));
        switches.set_microphone(false);
        // It connects again.
        let second = microphone();
        switches.use_microphone(Some(&second));
        assert!(!heard(&second));
        // Changing the settings doesn't turn it on.
        switches.processing_changed();
        assert!(!heard(&second));
        switches.set_microphone(true);
        switches.processing_changed();
        assert!(heard(&second));
        assert!(!heard(&first), "nothing touches the old one any more");
    }

    /// As the call server answers after it was started again.
    #[test]
    fn nobody_keeps_knocking_at_a_room_that_is_gone() {
        use std::io::{BufRead, BufReader, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("ws://{}", server.local_addr().unwrap());
        let (asked, asks) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for mut stream in server.incoming().flatten() {
                let mut head = BufReader::new(&stream).lines().map_while(Result::ok);
                asked.send(head.next()).unwrap();
                head.find(String::is_empty);
                let answer = "HTTP/1.1 404 Not Found\r\nconnection: close\r\ncontent-length: 29\r\n\r\n\
                              requested room does not exist";
                stream.write_all(answer.as_bytes()).unwrap();
            }
        });
        let joining = Room::connect(&url, "token", RoomOptions::default());
        let error = crate::rt::runtime().block_on(joining).err().unwrap().to_string();
        assert!(error.contains("requested room does not exist"), "{error}");
        // Each try ends with asking why it didn't get in.
        assert_eq!(asks.try_iter().flatten().filter(|line| line.contains("/validate")).count(), 1);
    }

    #[test]
    fn shared_sound_that_fell_behind_catches_up() {
        let mut backlog = Backlog::default();
        // Chunks that come in bursts are all needed.
        assert_eq!((0..300).map(|chunk| backlog.skip(chunk % 5)).sum::<usize>(), 0);
        // 300 ms piled up in a hiccup.
        let mut waiting = 30;
        for _ in 0..300 {
            waiting -= backlog.skip(waiting);
        }
        assert_eq!(waiting, 0);
    }

    #[test]
    fn how_video_arrived_is_told_for_the_time_since() {
        let mut before = InboundRtpStats::default();
        (before.received.packets_received, before.received.packets_lost) = (1_000, 500);
        (before.inbound.frames_decoded, before.inbound.bytes_received) = (900, 1_000_000);
        before.inbound.freeze_count = 3;
        let minute = Duration::from_secs(60);
        assert_eq!(seen(&before, &before, minute), None, "nothing new");
        let mut now = before.clone();
        now.received.packets_received += 980;
        now.received.packets_lost += 20;
        (now.inbound.frame_width, now.inbound.frame_height) = (1920, 1080);
        now.inbound.frames_decoded += 1_800;
        now.inbound.bytes_received += 15_000_000;
        now.inbound.qp_sum += 1_800 * 90;
        now.inbound.jitter_buffer_emitted_count += 1_800;
        now.inbound.jitter_buffer_delay += 1_800.0 * 0.05;
        now.inbound.freeze_count += 1;
        now.inbound.pli_count += 2;
        let told = seen(&before, &now, minute);
        let expected = "30 pictures a second, 1920x1080, 2.0 Mbit/s, roughness 90 of 255, 2.0% lost, 50 ms held back, \
                        stuck 1 times, asked for 2 whole pictures";
        assert_eq!(told.as_deref(), Some(expected));
    }
}
