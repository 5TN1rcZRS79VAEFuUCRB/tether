//! The media side of a call: a LiveKit room with end-to-end encryption,
//! the microphone and speakers, and incoming video.
//!
//! Everything here runs on the tokio runtime; the window hears about changes
//! through [`Update`]s.

use std::sync::{Arc, Mutex};

use futures_util::StreamExt;
use livekit::{
    e2ee::{
        E2eeOptions, EncryptionType,
        key_provider::{KeyProvider, KeyProviderOptions},
    },
    prelude::*,
    webrtc::{
        audio_source::native::NativeAudioSource,
        audio_stream::native::NativeAudioStream,
        native::frame_cryptor::EncryptionState,
        prelude::{AudioFrame, AudioSourceOptions, RtcAudioSource, RtcVideoSource, VideoFormatType, VideoResolution},
        stats::RtcStats,
        video_source::native::NativeVideoSource,
        video_stream::native::NativeVideoStream,
    },
};
use tether_core::CallJoin;

use super::camera::{self, Camera};

/// One decoded video frame, ready for a GTK texture (bytes in R, G, B, A order).
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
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
    Left {
        identity: String,
    },
    Muted {
        identity: String,
        muted: bool,
    },
    Speaking {
        identities: Vec<String>,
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
    Reconnecting,
    Reconnected,
    Ended {
        reason: String,
    },
}

pub struct Engine {
    room: Room,
    key_provider: KeyProvider,
    _audio: Option<PlatformAudio>,
    /// Muting the publication (not just the track) tells the others.
    microphone: Option<LocalTrackPublication>,
    camera: tokio::sync::Mutex<Option<(Camera, LocalTrackPublication)>>,
    updates: async_channel::Sender<Update>,
    tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
}

/// Test rigs without sound hardware send a tone and log what they hear.
fn test_audio() -> bool {
    std::env::var_os("TETHER_TEST_AUDIO").is_some()
}

impl Engine {
    pub async fn connect(join: &CallJoin) -> anyhow::Result<(Arc<Self>, async_channel::Receiver<Update>)> {
        // The microphone and speakers go through WebRTC's own audio device
        // module, which also cancels echo.
        let audio = if test_audio() {
            None
        } else {
            match PlatformAudio::new() {
                Ok(audio) => Some(audio),
                Err(error) => {
                    tracing::warn!("no sound devices: {error}");
                    None
                }
            }
        };
        let mut key = join.key.clone();
        if std::env::var_os("TETHER_TEST_WRONG_KEY").is_some() {
            // Test rigs: prove others can't decode media sent with another key.
            key.iter_mut().for_each(|byte| *byte ^= 0x5a);
        }
        // Keys change per MLS epoch, never by ratcheting; and report frames
        // that won't decrypt instead of retrying them forever.
        let key_options =
            KeyProviderOptions { ratchet_window_size: 0, failure_tolerance: 10, ..KeyProviderOptions::default() };
        let key_provider = KeyProvider::with_shared_key(key_options, key.clone());
        key_provider.set_shared_key(key, join.key_index.into());
        let mut options = RoomOptions::default();
        options.auto_subscribe = true;
        options.adaptive_stream = false;
        options.dynacast = true;
        options.encryption =
            Some(E2eeOptions { encryption_type: EncryptionType::Gcm, key_provider: key_provider.clone() });
        let (room, events) = Room::connect(&join.url, &join.token, options).await?;
        let (sender, receiver) = async_channel::unbounded();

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
        let microphone = match microphone {
            Some(track) => {
                let options = TrackPublishOptions { source: TrackSource::Microphone, dtx: true, ..Default::default() };
                Some(room.local_participant().publish_track(LocalTrack::Audio(track), options).await?)
            }
            None => None,
        };

        let engine = Arc::new(Self {
            room,
            key_provider,
            _audio: audio,
            microphone,
            camera: tokio::sync::Mutex::default(),
            updates: sender.clone(),
            tasks: Mutex::default(),
        });
        // People already in the room.
        for participant in engine.room.remote_participants().values() {
            let _ = sender
                .send(Update::Joined { identity: participant.identity().to_string(), name: participant.name() })
                .await;
        }
        let handle = tokio::spawn(engine.clone().run(events, sender));
        engine.tasks.lock().unwrap().push(handle);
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
        while let Some(event) = events.recv().await {
            match event {
                RoomEvent::ParticipantConnected(participant) => {
                    send(Update::Joined { identity: participant.identity().to_string(), name: participant.name() })
                        .await;
                }
                RoomEvent::ParticipantDisconnected(participant) => {
                    send(Update::Left { identity: participant.identity().to_string() }).await;
                }
                RoomEvent::TrackSubscribed { track, publication, participant } => {
                    let identity = participant.identity().to_string();
                    let handle = tokio::spawn(watch_decryption(track.clone(), identity.clone(), sender.clone()));
                    self.tasks.lock().unwrap().push(handle);
                    match track {
                        RemoteTrack::Video(video) => {
                            let screen = publication.source() == TrackSource::Screenshare;
                            let slot = FrameSlot::default();
                            send(Update::VideoStarted { identity: identity.clone(), screen, slot: slot.clone() }).await;
                            let handle = tokio::spawn(receive_video(video, identity, screen, slot, sender.clone()));
                            self.tasks.lock().unwrap().push(handle);
                        }
                        RemoteTrack::Audio(audio) if test_audio() => {
                            let handle = tokio::spawn(measure_audio(audio, identity));
                            self.tasks.lock().unwrap().push(handle);
                        }
                        RemoteTrack::Audio(_) => {}
                    }
                }
                RoomEvent::TrackUnsubscribed { track: RemoteTrack::Video(_), publication, participant } => {
                    let screen = publication.source() == TrackSource::Screenshare;
                    send(Update::VideoStopped { identity: participant.identity().to_string(), screen }).await;
                }
                RoomEvent::TrackMuted { participant, publication } if publication.kind() == TrackKind::Audio => {
                    send(Update::Muted { identity: participant.identity().to_string(), muted: true }).await;
                }
                RoomEvent::TrackUnmuted { participant, publication } if publication.kind() == TrackKind::Audio => {
                    send(Update::Muted { identity: participant.identity().to_string(), muted: false }).await;
                }
                RoomEvent::ActiveSpeakersChanged { speakers } => {
                    let identities = speakers.iter().map(|speaker| speaker.identity().to_string()).collect();
                    send(Update::Speaking { identities }).await;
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
                RoomEvent::Reconnecting => send(Update::Reconnecting).await,
                RoomEvent::Reconnected => send(Update::Reconnected).await,
                RoomEvent::Disconnected { reason } => {
                    send(Update::Ended { reason: format!("{reason:?}") }).await;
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
    }

    pub fn set_microphone(&self, on: bool) {
        // Telling the others spawns a task, so this needs the runtime even
        // when called from the window.
        let _runtime = crate::rt::runtime().enter();
        if let Some(publication) = &self.microphone {
            if on { publication.unmute() } else { publication.mute() }
        }
    }

    /// Turn the camera on or off. Others see it as a video track that comes
    /// and goes; your own tile shows it too.
    pub async fn set_camera(&self, on: bool) -> anyhow::Result<()> {
        let mut camera = self.camera.lock().await;
        let identity = self.room.local_participant().identity().to_string();
        if !on {
            if let Some((capture, publication)) = camera.take() {
                drop(capture);
                self.room.local_participant().unpublish_track(&publication.sid()).await?;
                let _ = self.updates.send(Update::VideoStopped { identity, screen: false }).await;
            }
            return Ok(());
        }
        if camera.is_some() {
            return Ok(());
        }
        let source = NativeVideoSource::new(VideoResolution { width: camera::WIDTH, height: camera::HEIGHT }, false);
        let preview = FrameSlot::default();
        let capture = {
            let (source, preview, updates, identity) =
                (source.clone(), preview.clone(), self.updates.clone(), identity.clone());
            tokio::task::spawn_blocking(move || {
                Camera::start(source, preview, move || {
                    let _ = updates.try_send(Update::VideoFrame { identity: identity.clone(), screen: false });
                })
            })
            .await??
        };
        let track = LocalVideoTrack::create_video_track("camera", RtcVideoSource::Native(source));
        let options = TrackPublishOptions { source: TrackSource::Camera, simulcast: true, ..Default::default() };
        let publication = self.room.local_participant().publish_track(LocalTrack::Video(track), options).await?;
        let _ = self.updates.send(Update::VideoStarted { identity, screen: false, slot: preview }).await;
        *camera = Some((capture, publication));
        Ok(())
    }

    pub fn has_microphone(&self) -> bool {
        self.microphone.is_some()
    }

    pub fn others(&self) -> usize {
        self.room.remote_participants().len()
    }

    pub async fn leave(&self) {
        self.camera.lock().await.take();
        for handle in self.tasks.lock().unwrap().drain(..) {
            handle.abort();
        }
        if let Err(error) = self.room.close().await {
            tracing::warn!("leaving the call: {error}");
        }
    }
}

async fn receive_video(
    track: RemoteVideoTrack,
    identity: String,
    screen: bool,
    slot: FrameSlot,
    sender: async_channel::Sender<Update>,
) {
    let mut stream = NativeVideoStream::new(track.rtc_track());
    while let Some(frame) = stream.next().await {
        let buffer = &frame.buffer;
        let (width, height) = (buffer.width(), buffer.height());
        if width == 0 || height == 0 {
            continue;
        }
        let mut rgba = vec![0u8; (width * height * 4) as usize];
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

/// This WebRTC build doesn't report media it can't decrypt, so watch for it
/// directly: packets keep arriving but nothing decodes.
async fn watch_decryption(track: RemoteTrack, identity: String, sender: async_channel::Sender<Update>) {
    let audio = matches!(track, RemoteTrack::Audio(_));
    let mut interval = tokio::time::interval(std::time::Duration::from_secs(2));
    let mut last: Option<(u64, u64)> = None;
    let mut reported = None;
    loop {
        interval.tick().await;
        let Ok(stats) = track.get_stats().await else { continue };
        let Some(inbound) = stats.into_iter().find_map(|stat| match stat {
            RtcStats::InboundRtp(inbound) => Some(inbound),
            _ => None,
        }) else {
            continue;
        };
        let packets = inbound.received.packets_received;
        let decoded = if audio {
            inbound.inbound.total_samples_received.saturating_sub(inbound.inbound.concealed_samples)
        } else {
            inbound.inbound.frames_decoded.into()
        };
        // Quiet senders send almost nothing; only judge a steady stream.
        if let Some((last_packets, last_decoded)) = last
            && packets.saturating_sub(last_packets) >= 20
        {
            let ok = decoded > last_decoded;
            if reported != Some(ok) {
                reported = Some(ok);
                if !ok {
                    tracing::warn!(%identity, "media arriving but none of it decrypts");
                }
                if sender.send(Update::Encryption { identity: identity.clone(), ok }).await.is_err() {
                    break;
                }
            }
        }
        last = Some((packets, decoded));
    }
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
async fn measure_audio(track: RemoteAudioTrack, identity: String) {
    let mut stream = NativeAudioStream::new(track.rtc_track(), 48_000, 1);
    let (mut sum, mut count) = (0f64, 0usize);
    while let Some(frame) = stream.next().await {
        for sample in frame.data.iter() {
            sum += f64::from(*sample) * f64::from(*sample);
        }
        count += frame.data.len();
        if count >= 48_000 {
            let rms = (sum / count as f64).sqrt();
            tracing::info!(%identity, rms = rms as i64, "test audio level");
            (sum, count) = (0.0, 0);
        }
    }
}
