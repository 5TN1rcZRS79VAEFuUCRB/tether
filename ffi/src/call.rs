//! Looks after what comes in during a call, for the phone apps. They tell what
//! WebRTC counts and how big each video is shown, and hear what to ask of
//! LiveKit's server: videos no bigger than they're shown and than the
//! connection can take, so that the voices come through, and anew what has
//! stopped for good. Where there's no room for whole voices either, they hear
//! how big to send their own, and what to say to the others.

use std::{
    collections::{BTreeMap, HashMap},
    sync::Mutex,
    time::{Duration, Instant},
};

use tether_core::call::{
    Source, from_computer,
    line::{Known, Line, Look, Most, Stream, Video},
    readable::{Arrived, Readable},
    sizes::{Asked, Size},
    stuck::{Come, Watch},
    voices::{self, Asks, Sent, Told, Voices},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CallSource {
    Voice,
    Camera,
    Screen,
    ScreenSound,
}

/// Something that someone else in the call sends.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CallTrack {
    /// LiveKit's number for it (SID).
    pub id: String,
    pub identity: String,
    pub source: CallSource,
    /// Such as "video/VP9", which only computers send.
    pub mime_type: String,
    /// Whether it's sent several times, each in another size ("simulcast"). A
    /// computer's videos have their sizes within one stream.
    pub simulcast: bool,
    /// How big its pictures are, as its sender said; 0 if they didn't.
    pub width: u32,
    pub height: u32,
    /// How big it's shown: its shorter side in the display's pixels, with what
    /// is cut off; 0 if it isn't. Nothing if that says nothing about whether
    /// it's wanted, as when it's hidden because it can't be decrypted.
    pub shown: Option<u32>,
    /// It's muted, or its sender's connection is gone.
    pub quiet: bool,
    /// Once LiveKit has subscribed to it.
    pub counters: Option<CallCounters>,
}

/// What WebRTC has counted of a track so far, under its own names: from
/// `inbound-rtp` and, for the last three, `remote-outbound-rtp`. The times are
/// in milliseconds, by the server's clock and by this phone's.
#[derive(Clone, Debug, Default, uniffi::Record)]
pub struct CallCounters {
    pub ssrc: u32,
    /// When these were counted, by this phone's clock.
    pub counted_at: f64,
    pub bytes_received: u64,
    pub header_bytes_received: u64,
    pub packets_received: u64,
    pub packets_lost: i64,
    pub frames_decoded: u64,
    pub frame_width: u32,
    pub frame_height: u32,
    pub total_samples_received: u64,
    pub concealed_samples: u64,
    pub jitter_buffer_emitted_count: u64,
    pub jitter_buffer_minimum_delay: f64,
    pub reports_sent: u64,
    pub report_sent_at: f64,
    pub report_came_at: f64,
}

/// The phone's connection to the call server.
#[derive(Clone, Debug, Default, uniffi::Record)]
pub struct CallConnection {
    /// The phone's network, in whatever words: another one may be faster.
    pub network: String,
    /// Not while LiveKit is getting it back.
    pub connected: bool,
    /// The person wants to save data.
    pub saving: bool,
    /// The `id` of the `candidate-pair` in use, which the `transport` knows:
    /// more of them can be `nominated`, as with mobile data beside the Wi-Fi.
    pub pair: String,
    /// From that one, the time in seconds.
    pub responses_received: u64,
    pub current_round_trip_time: f64,
    /// Everybody else in the call, by identity.
    pub others: Vec<String>,
    /// Once it's published.
    pub sound: Option<CallSound>,
    /// Of one's own videos, with their headers, from `outbound-rtp`.
    pub video_bytes_sent: u64,
    /// From the `candidate-pair` in use of the connection that sends, 0 if
    /// that's unknown.
    pub available_outgoing_bitrate: f64,
}

/// One's own sound, as it goes out.
#[derive(Clone, Debug, Default, uniffi::Record)]
pub struct CallSound {
    /// LiveKit's number for it (SID), another one once it's published again.
    pub id: String,
    /// The bits a second that it's published with.
    pub published: u32,
    /// From `outbound-rtp`: what its encoder has now, 0 if that's unknown.
    pub target_bitrate: u32,
    pub packets_sent: u64,
    /// From `remote-inbound-rtp`: how many the server says it missed.
    pub packets_missed: i64,
}

/// What to do about it.
#[derive(Clone, Debug, Default, PartialEq, uniffi::Record)]
pub struct CallCare {
    pub asks: Vec<CallAsk>,
    /// These have stopped for good: unsubscribe from them, and subscribe again
    /// half a second later. If the server hears of both at once, it takes that
    /// for no change at all.
    pub stopped: Vec<String>,
    /// The connection is too slow for any video just now.
    pub too_slow: bool,
    /// Whose media can't be decrypted, or can again, as far as that's news.
    pub decryption: Vec<CallDecryption>,
    /// The bits a second to give one's own sound from now on: the `maxBitrate`
    /// of its sender. WebRTC may make less of it, which the next look puts
    /// right, so that this isn't always the size it goes out with.
    pub sound: Option<u32>,
    /// For everybody else in the call, as one of LiveKit's data packets.
    pub word: Option<CallWord>,
    /// Look again in half a second, not only in 1.5.
    pub soon: bool,
    /// For the log.
    pub notes: Vec<String>,
}

/// Ask the server for a track in this size, or for nothing of it, and for so
/// many pictures a second at most.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CallAsk {
    pub id: String,
    pub size: Option<CallSize>,
    pub pictures: Option<u32>,
}

/// LiveKit's names for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CallSize {
    Low,
    Medium,
    High,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CallWord {
    pub topic: String,
    pub payload: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CallDecryption {
    pub identity: String,
    pub works: bool,
}

/// Phones ask the server only every 2.5 seconds whether it's still there, and
/// iPhones count once a second. So everything that comes counts as an answer,
/// and it takes longer to be sure that something has stopped.
const ANSWER_WITHIN: Duration = Duration::from_millis(5_500);
const LEAST_PATIENCE: Duration = Duration::from_secs(6);

/// This often to look whether something has stopped or can't be decrypted.
const CHECK_EVERY: Duration = Duration::from_millis(1_900);

/// How long to wait for a track that was asked for anew before asking once
/// more; twice as long each time.
const COMES_WITHIN: Duration = Duration::from_millis(5_500);
const COMES_WITHIN_AT_MOST: Duration = Duration::from_secs(60);

/// Where there's room: Opus loses nothing of a voice with this.
const WHOLE_SOUND: u32 = 64_000;

/// How often a phone counts what has come, in milliseconds.
const COUNTED_EVERY: f64 = if cfg!(target_os = "ios") { 1000.0 } else { 0.0 };

/// What the last call has learnt about each network.
static KNOWN: Mutex<BTreeMap<String, (Known, voices::Known)>> = Mutex::new(BTreeMap::new());

/// Looks after one call.
#[derive(uniffi::Object)]
pub struct CallWatch(Mutex<State>);

#[uniffi::export]
impl CallWatch {
    #[uniffi::constructor]
    #[expect(clippy::new_without_default, reason = "Kotlin and Swift have a use for it, Rust doesn't")]
    pub fn new() -> Self {
        Self(Mutex::new(State::new(Instant::now())))
    }

    /// LiveKit has subscribed to this track, for the first time or once more.
    pub fn subscribed(&self, track: CallTrack) {
        self.0.lock().unwrap().subscribed(&track, Instant::now());
    }

    /// The bits a second to publish one's own sound with now, for the first
    /// time or once more.
    pub fn sound(&self) -> u32 {
        self.0.lock().unwrap().size(Instant::now())
    }

    /// Somebody else in the call has sent this data packet. As in
    /// [`CallCare::sound`], but at once: they may not hear anything just now.
    pub fn heard(&self, identity: String, word: CallWord) -> Option<u32> {
        self.0.lock().unwrap().heard(&identity, &word, Instant::now())
    }

    /// Somebody has come, and these are the others now, by identity. As in
    /// [`CallCare::sound`]: there may be less room at their end.
    pub fn joined(&self, others: Vec<String>) -> Option<u32> {
        self.0.lock().unwrap().joined(others, Instant::now())
    }

    /// Look at everything that the others send, as often as [`CallCare::soon`]
    /// says.
    pub fn look(&self, connection: CallConnection, tracks: Vec<CallTrack>) -> CallCare {
        self.0.lock().unwrap().look(&connection, &tracks, Instant::now())
    }

    /// A video is shown so big now (as in `CallTrack`), which can't wait until
    /// the next look: it may just have come into sight.
    pub fn shown(&self, id: String, side: u32) -> Option<CallAsk> {
        self.0.lock().unwrap().shown(&id, side, Instant::now())
    }
}

struct State {
    network: Option<String>,
    line: Line,
    voices: Voices,
    asks: Asks,
    sound: Option<Own>,
    /// Everybody else, by identity.
    others: Vec<String>,
    /// To save data.
    at_most: Most,
    /// By their id.
    tracks: HashMap<String, Track>,
    /// By identity.
    readable: HashMap<String, Readable<String>>,
}

struct Track {
    identity: String,
    source: Source,
    /// There's nothing smaller to ask for.
    one_size: bool,
    /// It's a video that can come: nobody has switched it off.
    runs: bool,
    asked: Asked,
    /// The shorter side of the pictures that came last.
    comes: i32,
    watch: Watch,
    checked: Option<Instant>,
    /// How often in a row it has been asked for anew, and until when it should
    /// have come.
    tries: u32,
    coming: Option<Coming>,
}

/// One's own sound, as long as it goes out by this id.
struct Own {
    id: String,
    told: Told,
    /// How many packets it had sent when it was counted last.
    counted: u64,
    /// It was told another size since: iPhones only count once a second, so the
    /// next count may still be from before that.
    waits: bool,
}

#[derive(Clone, Copy)]
struct Coming {
    until: Instant,
    within: Duration,
}

impl State {
    fn new(now: Instant) -> Self {
        let voices = voices(None, now);
        let mut asks = Asks::default();
        asks.mine = voices.mine();
        Self {
            network: None,
            line: Line::new(None, now),
            voices,
            asks,
            sound: None,
            others: Vec::new(),
            at_most: Most::Whole,
            tracks: HashMap::new(),
            readable: HashMap::new(),
        }
    }

    fn subscribed(&mut self, now_is: &CallTrack, now: Instant) {
        let track = self.tracks.entry(now_is.id.clone()).or_insert_with(|| Track::new(now_is, now));
        // It can be asked for in the right size before the first picture is here.
        track.runs = now_is.is_video() && !now_is.quiet;
        track.is_said_to_be(now_is);
        track.coming = None;
        track.comes = 0;
        track.asked.forgotten();
        track.watch = watch(track.source, track.tries, now);
    }

    fn look(&mut self, connection: &CallConnection, tracks: &[CallTrack], now: Instant) -> CallCare {
        let mut care = CallCare::default();
        if self.network.as_ref() != Some(&connection.network) {
            self.network = Some(connection.network.clone());
            let (line, of_voices) = KNOWN.lock().unwrap().get(&connection.network).copied().unzip();
            self.line = Line::new(line, now);
            self.voices = voices(of_voices, now);
        }
        self.forget_all_but(tracks, &mut care);

        // Whatever comes shows that the server can be reached.
        let counters = || tracks.iter().filter_map(|track| track.counters.as_ref());
        let answers = connection.responses_received
            + counters().map(|counters| counters.packets_received + counters.reports_sent).sum::<u64>();
        for track in tracks {
            self.look_after(track, answers, connection.connected, now, &mut care);
        }

        let sound = connection.sound.clone().unwrap_or_default();
        let mut look = Look {
            path: connection.pair.clone(),
            answer: (connection.responses_received, connection.current_round_trip_time * 1e3),
            sent: Sent {
                packets: sound.packets_sent,
                lost: sound.packets_missed,
                other_bytes: connection.video_bytes_sent,
                room: connection.available_outgoing_bitrate,
            },
            ..Look::default()
        };
        let counted = tracks.iter().filter_map(|track| Some((track, track.counters.as_ref()?)));
        for (track, counters) in counted.filter(|(_, counters)| counters.ssrc != 0) {
            let sound = matches!(track.source, CallSource::Voice | CallSource::ScreenSound);
            // What doesn't come of somebody who's muted isn't late.
            if !sound || !track.quiet {
                look.streams.insert(counters.ssrc, stream(counters, sound));
            }
        }
        self.at_most = if connection.saving { Most::Half } else { Most::Whole };
        for video in tracks {
            let track = &self.tracks[&video.id];
            let wanted = track.asked.wanted().min(self.at_most);
            let (size, whole) = if track.one_size { (0, 0) } else { track.asked.sizes() };
            if track.runs && wanted > Most::Nothing {
                look.videos.push(Video { screen: video.source == CallSource::Screen, wanted, size, whole });
            }
        }
        if let Some((most, state)) = self.line.look(&look, now) {
            care.notes.push(format!("the connection takes {most:?}: {state}"));
        }
        care.too_slow = self.line.most() == Most::Nothing && !look.videos.is_empty();
        let pictures = (!look.videos.is_empty() && !care.too_slow).then(|| self.line.most());
        care.notes.extend(self.voices.look(&look, pictures, now));
        remember(&connection.network, (self.line.known(now), self.voices.known(now)));
        care.soon = !look.videos.is_empty() || !self.voices.calm();
        self.others.clone_from(&connection.others);
        self.asks.mine = self.voices.mine();
        care.sound = self.correct(&sound);
        care.sound = self.resize(now).or(care.sound);
        // Nothing can be said while the connection is being got back.
        if connection.connected {
            let word = self.asks.say(self.voices.theirs(), &self.others, now);
            care.word = word.map(|payload| CallWord { topic: voices::TOPIC.into(), payload });
        }

        let most = self.line.most().min(self.at_most);
        for video in tracks {
            let track = self.tracks.get_mut(&video.id).filter(|track| track.runs);
            let Some(ask) = track.and_then(|track| track.ask(&video.id, most)) else { continue };
            let (size, pictures) = (ask.size, ask.pictures);
            care.notes.push(format!("asking for {size:?} {pictures:?} of {}'s {:?}", video.identity, video.source));
            care.asks.push(ask);
        }
        care
    }

    fn heard(&mut self, identity: &str, word: &CallWord, now: Instant) -> Option<u32> {
        if word.topic == voices::TOPIC {
            self.asks.heard(identity, &word.payload, now);
        }
        self.resize(now)
    }

    fn joined(&mut self, others: Vec<String>, now: Instant) -> Option<u32> {
        self.others = others;
        self.resize(now)
    }

    /// How big one's own sound is to go out.
    fn size(&mut self, now: Instant) -> u32 {
        self.asks.size(&self.others, now).bits(WHOLE_SOUND)
    }

    /// What to tell WebRTC, if it's to go out in another size from now on.
    fn resize(&mut self, now: Instant) -> Option<u32> {
        let size = self.size(now);
        let own = self.sound.as_mut()?;
        let tell = own.told.want(size);
        own.waits |= tell.is_some();
        tell
    }

    /// What to tell WebRTC, if it has made something else of the last size.
    fn correct(&mut self, sound: &CallSound) -> Option<u32> {
        if sound.id.is_empty() {
            self.sound = None;
        } else if self.sound.as_ref().is_none_or(|own| own.id != sound.id) {
            let told = Told::new(sound.published, voices::AROUND_ON_PHONES);
            self.sound = Some(Own { id: sound.id.clone(), told, counted: 0, waits: false });
        }
        let own = self.sound.as_mut()?;
        let anew = std::mem::replace(&mut own.counted, sound.packets_sent) != sound.packets_sent;
        if !anew || std::mem::take(&mut own.waits) {
            return None;
        }
        let tell = own.told.has(sound.target_bitrate);
        own.waits = tell.is_some();
        tell
    }

    fn shown(&mut self, id: &str, side: u32, now: Instant) -> Option<CallAsk> {
        let most = self.line.most().min(self.at_most);
        let track = self.tracks.get_mut(id).filter(|track| track.runs)?;
        track.is_shown(side, now);
        track.ask(id, most)
    }

    /// What has ended.
    fn forget_all_but(&mut self, tracks: &[CallTrack], care: &mut CallCare) {
        let readable = &mut self.readable;
        self.tracks.retain(|id, track| {
            let stays = tracks.iter().any(|now| now.id == *id);
            if !stays && readable.get_mut(&track.identity).is_some_and(|all| all.ended(id)) {
                care.decryption.push(CallDecryption { identity: track.identity.clone(), works: true });
            }
            stays
        });
    }

    fn look_after(&mut self, now_is: &CallTrack, answers: u64, connected: bool, now: Instant, care: &mut CallCare) {
        let CallTrack { id, identity, .. } = now_is;
        let track = self.tracks.entry(id.clone()).or_insert_with(|| Track::new(now_is, now));
        track.runs = now_is.is_video() && !now_is.quiet && now_is.counters.is_some();
        if let Some(coming) = &mut track.coming {
            if now >= coming.until {
                coming.within = (coming.within * 2).min(COMES_WITHIN_AT_MOST);
                coming.until = now + coming.within;
                care.notes.push(format!("{identity}'s {:?} still doesn't come", now_is.source));
                care.stopped.push(id.clone());
            }
            return;
        }
        let Some(counters) = &now_is.counters else { return };
        if now_is.is_video() {
            track.comes(now_is, counters, now);
            if let Some(side) = now_is.shown {
                track.is_shown(side, now);
            }
        }
        if track.checked.is_some_and(|checked| now - checked < CHECK_EVERY) {
            return;
        }
        track.checked = Some(now);

        let made = if now_is.is_video() {
            counters.frames_decoded
        } else {
            counters.total_samples_received.saturating_sub(counters.concealed_samples)
        };
        let arrived = Arrived { packets: counters.packets_received, lost: counters.packets_lost, made };
        let readable = self.readable.entry(identity.clone()).or_default();
        if let Some(works) = readable.look(id.clone(), arrived, now) {
            care.notes.push(format!("what {identity} sends can{} be decrypted", if works { "" } else { "'t" }));
            care.decryption.push(CallDecryption { identity: identity.clone(), works });
        }

        let nothing_asked = now_is.is_video() && track.asked.wanted().min(self.line.most()) == Most::Nothing;
        if now_is.quiet || nothing_asked || !connected {
            track.watch.rest(now);
        }
        let pictures = now_is.is_video().then_some(counters.frames_decoded as u32);
        if let Some(tries) = track.watch.look(Come { bytes: counters.bytes_received, pictures, answers }, now) {
            track.tries = tries;
            track.coming = Some(Coming { until: now + COMES_WITHIN, within: COMES_WITHIN });
            care.notes.push(format!("nothing comes of {identity}'s {:?} any more, try {tries}", now_is.source));
            care.stopped.push(id.clone());
        }
    }
}

fn voices(known: Option<voices::Known>, now: Instant) -> Voices {
    let mut voices = Voices::new(known, now);
    voices.counted_every = COUNTED_EVERY;
    voices
}

/// Android has a new name for a network each time it connects. Tests have one
/// each, and all of them share what's known.
const NETWORKS: usize = if cfg!(test) { 1000 } else { 20 };

fn remember(network: &str, known: (Known, voices::Known)) {
    let mut all = KNOWN.lock().unwrap();
    if all.len() >= NETWORKS && !all.contains_key(network) {
        all.clear();
    }
    all.insert(network.to_owned(), known);
}

fn watch(source: Source, tries: u32, now: Instant) -> Watch {
    Watch::new(source.patience().max(LEAST_PATIENCE), ANSWER_WITHIN, tries, now)
}

impl Track {
    fn new(track: &CallTrack, now: Instant) -> Self {
        let computer = from_computer(&track.mime_type);
        let source = match track.source {
            CallSource::Voice => Source::Voice,
            CallSource::Camera => Source::Camera { computer },
            CallSource::Screen => Source::Screen { computer },
            CallSource::ScreenSound => Source::ScreenSound,
        };
        Self {
            identity: track.identity.clone(),
            source,
            one_size: !track.simulcast && !computer,
            runs: false,
            asked: Asked::new(source),
            comes: 0,
            watch: watch(source, 0, now),
            checked: None,
            tries: 0,
            coming: None,
        }
    }

    /// How big a video's pictures are.
    fn comes(&mut self, video: &CallTrack, counters: &CallCounters, now: Instant) {
        let comes = counters.frame_width.min(counters.frame_height) as i32;
        if comes > 0 && std::mem::replace(&mut self.comes, comes) != comes {
            self.asked.arrives(comes, now);
        }
        self.is_said_to_be(video);
    }

    /// As big as its sender said.
    fn is_said_to_be(&mut self, video: &CallTrack) {
        self.asked.is(video.width.min(video.height) as i32);
    }

    /// How much of a video there's a use for.
    fn is_shown(&mut self, side: u32, now: Instant) {
        let side = side as i32;
        let screen = matches!(self.source, Source::Screen { .. });
        if side == 0 {
            self.asked.want(Most::Nothing, now);
        } else if self.one_size {
            self.asked.want(Most::Whole, now);
        } else {
            // A phone's pixels are so small that a bit less looks the same.
            self.asked.shown(if screen { side * 7 / 10 } else { side }, now);
        }
    }

    /// For what the server doesn't know yet.
    fn ask(&mut self, id: &str, most: Most) -> Option<CallAsk> {
        let (size, pictures) = self.asked.ask(most)?.of(self.source);
        Some(CallAsk { id: id.to_owned(), size: size.map(Into::into), pictures })
    }
}

impl CallTrack {
    fn is_video(&self) -> bool {
        matches!(self.source, CallSource::Camera | CallSource::Screen)
    }
}

fn stream(counters: &CallCounters, sound: bool) -> Stream {
    Stream {
        sound,
        at: counters.counted_at,
        bytes: counters.bytes_received + counters.header_bytes_received,
        packets: counters.packets_received,
        lost: counters.packets_lost,
        report: (counters.reports_sent > 0)
            .then_some((counters.reports_sent, counters.report_came_at - counters.report_sent_at)),
        held: (counters.jitter_buffer_emitted_count, counters.jitter_buffer_minimum_delay * 1e3),
    }
}

impl From<Size> for CallSize {
    fn from(size: Size) -> Self {
        match size {
            Size::Low => Self::Low,
            Size::Medium => Self::Medium,
            Size::High => Self::High,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A call that's looked at twice a second, with alba's voice and screen.
    struct Call {
        state: State,
        now: Instant,
        connection: CallConnection,
        voice: CallTrack,
        screen: CallTrack,
        /// Bits a second that the connection takes, if it's slow.
        room: Option<f64>,
        /// The part of the screen that the server was asked for.
        asked: f64,
        /// The kbit/s of sound that alba was asked for, and does send.
        word: u32,
        /// What WebRTC was told for the own sound, and how much of that it takes
        /// off. Of what it was published with it takes nothing.
        told: u32,
        /// At every so many looks it's counted what the own sound has.
        counted_every: u32,
        taken_off: u32,
        /// The screen's packets come, but not from the encoder.
        blocked: bool,
        /// How long what comes has to wait, in seconds.
        waits: f64,
        /// For which part of the time alba isn't muted.
        talks: f64,
        looks: u32,
    }

    impl Call {
        fn new(network: &str) -> Self {
            let track = |id: &str, source, mime_type: &str, ssrc| CallTrack {
                id: id.into(),
                identity: "alba".into(),
                source,
                mime_type: mime_type.into(),
                simulcast: false,
                width: 0,
                height: 0,
                shown: Some(1080),
                quiet: false,
                counters: Some(CallCounters { ssrc, ..Default::default() }),
            };
            let now = Instant::now();
            Self {
                state: State::new(now),
                now,
                connection: CallConnection {
                    network: network.into(),
                    connected: true,
                    others: vec!["alba".into()],
                    sound: Some(CallSound { id: "own".into(), published: 20_000, ..Default::default() }),
                    ..Default::default()
                },
                voice: track("voice", CallSource::Voice, "audio/red", 1),
                screen: track("screen", CallSource::Screen, "video/VP9", 2),
                room: None,
                asked: 1.0,
                word: 64,
                told: 0,
                counted_every: 1,
                taken_off: voices::AROUND_ON_PHONES,
                blocked: false,
                waits: 0.0,
                talks: 1.0,
                looks: 0,
            }
        }

        /// Half a second goes by.
        fn look(&mut self) -> CallCare {
            const TIME: f64 = 0.5;
            self.now += Duration::from_secs_f64(TIME);
            self.looks += 1;
            let video = if self.blocked || self.asked == 0.0 { 0.0 } else { 5.7e6 * self.asked };
            let sound = 70e3 + 2e3 * f64::from(self.word);
            let sent = sound + video;
            let room = self.room.unwrap_or(1e9);
            // As much as there's room for waits, up to a second.
            let before = self.waits;
            let waits = self.waits + (sent / room - 1.0) * TIME;
            let lost = if waits > 1.0 { ((waits - 1.0) * room / (sent * TIME)).clamp(0.0, 1.0) } else { 0.0 };
            self.waits = waits.clamp(0.0, 1.0);
            let late = self.waits * 1e3;
            let came_at = f64::from(self.looks) * TIME * 1e3;
            let reports = self.looks / 6;
            let come = |counters: &mut CallCounters, bits: f64, packets: f64| {
                counters.counted_at = came_at;
                counters.bytes_received += (bits * TIME / 8.0 * (1.0 - lost)) as u64;
                counters.packets_received += (packets * TIME * (1.0 - lost)) as u64;
                counters.packets_lost += (packets * TIME * lost) as i64;
                if u64::from(reports) != counters.reports_sent {
                    counters.reports_sent = reports.into();
                    counters.report_sent_at = came_at - late - 20.0;
                    counters.report_came_at = came_at;
                }
            };
            let voice = self.voice.counters.as_mut().unwrap();
            // What still waits hasn't come.
            let behind = (self.waits - before) / TIME;
            come(voice, sound, 50.0 * (1.0 - behind) * self.talks);
            voice.total_samples_received += 24_000;
            voice.concealed_samples += (24_000.0 * lost) as u64;
            voice.jitter_buffer_emitted_count += 24_000;
            voice.jitter_buffer_minimum_delay += 24_000.0 * (0.06 + self.waits);
            if let Some(screen) = &mut self.screen.counters {
                come(screen, video, video / 9_000.0);
                if video > 0.0 && lost < 0.02 {
                    screen.frames_decoded += 15;
                    let size = if self.asked == 1.0 { 1080 } else { 540 };
                    (screen.frame_width, screen.frame_height) = (size * 16 / 9, size);
                }
            }
            self.connection.responses_received += u64::from(self.looks.is_multiple_of(5));
            self.connection.current_round_trip_time = 0.03 + self.waits;
            let counted = self.looks.is_multiple_of(self.counted_every);
            if let Some(own) = self.connection.sound.as_mut().filter(|_| counted) {
                own.packets_sent += 25 * u64::from(self.counted_every);
                own.target_bitrate = if self.told == 0 { own.published } else { self.told - self.taken_off };
            }
            let care = self.state.look(&self.connection, &[self.voice.clone(), self.screen.clone()], self.now);
            self.told = care.sound.unwrap_or(self.told);
            if let Some(word) = &care.word {
                assert_eq!(word.topic, voices::TOPIC);
                let digits =
                    String::from_utf8_lossy(&word.payload).replace(|letter: char| !letter.is_ascii_digit(), "");
                self.word = digits.parse().unwrap();
            }
            for ask in &care.asks {
                self.asked = match ask.size {
                    Some(CallSize::High) => 1.0,
                    Some(CallSize::Medium) => 0.4,
                    Some(CallSize::Low) if ask.pictures.is_none() => 0.16,
                    Some(CallSize::Low) => 0.1,
                    None => 0.0,
                };
            }
            care
        }

        /// What was asked for in this many seconds.
        fn asks(&mut self, seconds: u32) -> Vec<Option<CallSize>> {
            (0..2 * seconds).flat_map(|_| self.look().asks).map(|ask| ask.size).collect()
        }

        /// How big the own sound goes out.
        fn own(&self) -> u32 {
            self.connection.sound.as_ref().unwrap().target_bitrate
        }

        /// After how many seconds something was asked for anew.
        fn stops(&mut self, within: u32) -> Option<f64> {
            (1..=2 * within).find(|_| !self.look().stopped.is_empty()).map(|looks| f64::from(looks) / 2.0)
        }
    }

    #[test]
    fn a_video_comes_as_big_as_its_shown() {
        let mut call = Call::new("shown");
        assert_eq!(call.asks(10), [Some(CallSize::High)]);
        // Upright.
        call.screen.shown = Some(726);
        assert_eq!(call.asks(2), [], "it may be turned back right away");
        assert_eq!(call.asks(3), [Some(CallSize::Medium)]);
        // Zoomed in on.
        call.screen.shown = Some(1452);
        assert_eq!(call.asks(1), [Some(CallSize::High)]);
        // Tether is in the background.
        call.screen.shown = Some(0);
        assert_eq!(call.asks(8), [], "for a moment perhaps");
        assert_eq!(call.asks(4), [None]);
        assert_eq!(call.stops(600), None, "nothing is meant to come");
        call.screen.shown = Some(1080);
        assert_eq!(call.asks(1), [Some(CallSize::High)]);
    }

    #[test]
    fn a_video_that_comes_into_sight_is_asked_for_at_once() {
        let mut call = Call::new("in sight");
        let at_once = |call: &mut Call, side| call.state.shown("screen", side, call.now).map(|ask| ask.size);
        assert_eq!(at_once(&mut call, 1080), None, "LiveKit hasn't subscribed yet");
        call.asks(10);
        call.screen.shown = Some(0);
        assert_eq!(at_once(&mut call, 0), None, "it may be back right away");
        assert_eq!(call.asks(12), [None]);
        assert_eq!(at_once(&mut call, 400), Some(Some(CallSize::Medium)));
        call.screen.shown = Some(400);
        assert_eq!(call.asks(5), []);
        assert_eq!(at_once(&mut call, 1080), Some(Some(CallSize::High)));
        assert_eq!(at_once(&mut call, 1080), None);
    }

    #[test]
    fn a_screen_is_asked_for_in_the_right_size_before_it_comes() {
        let mut call = Call::new("before it comes");
        (call.screen.width, call.screen.height, call.screen.shown) = (1920, 1080, Some(584));
        call.state.subscribed(&call.screen, call.now);
        assert_eq!(call.state.shown("screen", 0, call.now), None, "it has no place yet");
        let ask = call.state.shown("screen", 584, call.now).unwrap();
        assert_eq!((ask.size, ask.pictures), (Some(CallSize::Medium), None));
        call.asked = 0.4;
        assert_eq!(call.asks(10), []);
    }

    #[test]
    fn a_phones_camera_has_sizes_if_livekit_says_so() {
        let mut call = Call::new("phone's camera");
        call.screen.source = CallSource::Camera;
        call.screen.mime_type = "video/VP8".into();
        (call.screen.width, call.screen.height) = (720, 1280);
        call.screen.shown = Some(200);
        assert_eq!(call.asks(10), [Some(CallSize::High)]);
        call = Call { screen: CallTrack { simulcast: true, ..call.screen }, ..Call::new("phone's camera") };
        assert_eq!(call.asks(10), [Some(CallSize::Low)]);
    }

    #[test]
    fn a_phones_screen_comes_in_two_sizes() {
        let mut call = Call::new("phone's");
        call.screen.mime_type = "video/VP8".into();
        call.screen.shown = Some(200);
        assert_eq!(call.asks(10), [Some(CallSize::High)], "in one, up to 0.2.57");
        let mut call = Call { screen: CallTrack { simulcast: true, ..call.screen }, ..Call::new("phone's") };
        assert_eq!(call.asks(10), [Some(CallSize::Low)]);
        call.screen.shown = Some(1080);
        assert_eq!(call.asks(1), [Some(CallSize::High)]);
        call.screen.shown = Some(0);
        assert_eq!(call.asks(12), [None]);
    }

    #[test]
    fn a_slow_connection_gets_smaller_pictures() {
        let mut call = Call::new("slow");
        call.asks(10);
        call.room = Some(3e6);
        let asks = call.asks(20);
        assert!(call.asked < 0.5 && call.waits < 0.1, "{asks:?}, then {} s late", call.waits);
        // The next call over this network knows, one over another doesn't.
        let mut next = Call::new("slow");
        next.look();
        assert!(next.asked < 0.5);
        let mut other = Call::new("fast");
        assert_eq!(other.asks(5), [Some(CallSize::High)]);
        other.connection.network = "slow".into();
        other.look();
        assert!(other.asked < 0.5);
    }

    #[test]
    fn a_line_too_slow_for_a_voice_gets_a_smaller_one() {
        let mut call = Call::new("too slow for a voice");
        call.asks(60);
        assert!(call.look().soon, "there's a video");
        call.screen.shown = Some(0);
        call.asks(60);
        assert!(!call.look().soon, "all is well");
        assert_eq!(call.word, 64);
        call.room = Some(150e3);
        let notes: Vec<_> = (0..6).flat_map(|_| call.look().notes).collect();
        assert!(notes.iter().any(|note| note.starts_with("asking for voices: Least")), "{notes:?}");
        assert!(call.word < 64);
        assert!(call.look().soon, "it may have to get smaller still");
        call.asks(10);
        assert!(call.waits < 0.05, "it comes {} s late", call.waits);
        // The next call over this network knows.
        let mut next = Call::new("too slow for a voice");
        next.look();
        assert!(next.word < 64);
        // Pictures give way first, but a voice hardly needs all of its room.
        let mut other = Call::new("too slow for pictures");
        other.asks(60);
        assert_eq!(other.word, 64);
        // Up to now it has been good, so the next call begins with whole voices,
        // until the phone goes over to another network.
        let mut next = Call { word: 0, ..Call::new("too slow for pictures") };
        next.look();
        assert_eq!(next.word, 64);
        next.asks(6);
        assert_eq!(next.own(), WHOLE_SOUND);
        next.connection.network = "too slow for a voice".into();
        next.look();
        assert!(next.word < 64);
        other.room = Some(0.5e6);
        other.asks(20);
        assert!(other.waits < 0.1);
        assert_eq!(other.word, 32);
    }

    /// What doesn't come any more looks as if the bigger voice that's just being
    /// tried were too much for the line.
    #[test]
    fn whoever_mutes_isnt_late() {
        let mut call = Call::new("a mute");
        call.look();
        assert!((1..100).any(|_| call.look().word.is_some() && call.word == 64));
        (call.voice.quiet, call.talks) = (true, 0.2);
        call.look();
        call.talks = 0.0;
        call.asks(5);
        (call.voice.quiet, call.talks) = (false, 1.0);
        call.asks(5);
        assert_eq!(call.word, 64);
    }

    /// What the others say about how big a voice they have room for.
    fn word(kilobits: u32) -> CallWord {
        CallWord { topic: voices::TOPIC.into(), payload: format!("{{\"voice\": {kilobits}}}").into_bytes() }
    }

    /// iPhones count only once a second what the own sound has, and it's looked at
    /// twice. What was counted before it was told another size says nothing.
    #[test]
    fn the_own_voice_settles_although_its_counted_late() {
        for counted_every in [1, 2] {
            let mut call = Call { counted_every, ..Call::new("counted late") };
            call.asks(60);
            for kilobits in [20, 64, 12, 32] {
                call.told = call.state.heard("alba", &word(kilobits), call.now).unwrap();
                call.asks(5);
                let sizes: Vec<_> = (0..20).map(|_| call.look()).map(|care| (care.sound, kilobits)).collect();
                assert_eq!(sizes, [(None, kilobits); 20], "counted at every {counted_every} looks");
                assert_eq!(call.own(), kilobits * 1000);
            }
        }
    }

    #[test]
    fn the_own_voice_is_as_big_as_the_others_have_room_for() {
        let mut call = Call::new("their room");
        assert_eq!(call.state.size(call.now), 20_000, "alba has just come, perhaps to a slow line");
        call.asks(60);
        assert_eq!(call.own(), WHOLE_SOUND);
        let hear = |call: &mut Call, word: CallWord| call.state.heard("alba", &word, call.now);
        let tell = 12_000 + voices::AROUND_ON_PHONES;
        assert_eq!(hear(&mut call, word(12)), Some(tell), "more than wanted, as that's taken off");
        assert_eq!(hear(&mut call, word(12)), None);
        assert_eq!(hear(&mut call, CallWord { topic: "chat".into(), ..word(64) }), None);
        assert_eq!(call.state.size(call.now), 12_000);
        call.told = tell;
        call.asks(2);
        assert_eq!(call.own(), 12_000);
        call.connection.others.push("dana".into());
        call.asks(2);
        assert_eq!(call.own(), 20_000, "it's for dana as well");
        call.connection.others.remove(0);
        call.asks(8);
        assert_eq!(call.own(), WHOLE_SOUND, "alba has left");
        call.connection.available_outgoing_bitrate = 300e3;
        for _ in 0..4 {
            call.connection.video_bytes_sent += 20_000;
            call.look();
        }
        assert_eq!(call.own(), 32_000, "there's more room for the own camera's pictures");
        call.asks(60);
        // Of the 25 packets that go out between two looks.
        for (lost, size) in [([0, 1], WHOLE_SOUND), ([6, 6], 20_000)] {
            for look in 0..20 {
                call.connection.sound.as_mut().unwrap().packets_missed += lost[look % 2];
                call.look();
            }
            assert_eq!(call.own(), size, "{lost:?} get lost");
        }
    }

    #[test]
    fn whoever_comes_gets_a_small_voice_at_first() {
        let mut call = Call::new("somebody comes");
        call.asks(60);
        let both = || vec!["alba".to_owned(), "dana".to_owned()];
        assert_eq!(call.state.joined(both(), call.now), Some(39_200));
        assert_eq!(call.state.joined(both(), call.now), None);
        assert_eq!(call.state.heard("dana", &word(64), call.now), Some(83_200));
    }

    #[test]
    fn the_own_voice_gets_the_right_size_whatever_webrtc_takes_off() {
        let mut call = Call::new("taken off");
        let mut packets = 0;
        let mut own = |has: u32| {
            packets += 25;
            let sound = CallSound { id: "own".into(), published: 20_000, packets_sent: packets, ..Default::default() };
            CallSound { target_bitrate: has, ..sound }
        };
        assert_eq!(call.state.correct(&own(0)), None, "it isn't known yet");
        assert_eq!(call.state.correct(&own(20_000)), None);
        call.state.asks.mine = voices::Voice::Whole;
        assert_eq!(call.state.resize(call.now), Some(WHOLE_SOUND + voices::AROUND_ON_PHONES));
        assert_eq!(call.state.resize(call.now), None, "somebody says the same again");
        assert_eq!(call.state.correct(&own(20_000)), None, "that may have been counted before");
        let taken_off = own(WHOLE_SOUND + voices::AROUND_ON_PHONES - 24_000);
        assert_eq!(call.state.correct(&taken_off), Some(WHOLE_SOUND + 24_000));
        assert_eq!(call.state.correct(&taken_off), None, "it hasn't been counted anew");
        assert_eq!(call.state.correct(&own(WHOLE_SOUND + voices::AROUND_ON_PHONES - 24_000)), None);
        assert_eq!(call.state.correct(&own(WHOLE_SOUND)), None);
        // It's been published again, with what `CallWatch::sound` said.
        let again = CallSound { id: "again".into(), published: WHOLE_SOUND, ..own(WHOLE_SOUND) };
        assert_eq!((call.state.correct(&again), call.state.resize(call.now)), (None, None));
        // Not in the call, or without a microphone.
        assert_eq!((call.state.correct(&CallSound::default()), call.state.resize(call.now)), (None, None));
    }

    #[test]
    fn the_own_voice_is_put_right_at_the_next_look() {
        let mut call = Call::new("put right");
        call.asks(60);
        // WebRTC may suddenly take off more.
        call.taken_off = 48_000;
        call.asks(1);
        assert_eq!(call.own(), WHOLE_SOUND);
        // Just when it's to go out in another size.
        call.taken_off = 28_000;
        call.connection.others.push("dana".into());
        call.asks(1);
        assert_eq!(call.own(), 20_000);
        call.asks(10);
        assert_eq!(call.own(), WHOLE_SOUND);
        // It's been published again, with what `CallWatch::sound` said when one
        // more had come.
        call.connection.others.push("maya".into());
        let own = call.connection.sound.as_mut().unwrap();
        (own.id, own.published, call.told) = ("again".into(), 20_000, 0);
        assert_eq!(call.look().sound, None);
        call.asks(10);
        assert_eq!(call.own(), WHOLE_SOUND);
        // Without a microphone there's nothing to put right.
        call.connection.sound = None;
        call.connection.others.push("robin".into());
        assert_eq!(call.look().sound, None);
    }

    #[test]
    fn nothing_is_said_while_the_connection_is_gone() {
        let mut call = Call::new("gone");
        // What alba shares has sound, which tells as much as a voice.
        call.voice.source = CallSource::ScreenSound;
        call.screen.shown = Some(0);
        call.asks(60);
        call.room = Some(150e3);
        call.connection.connected = false;
        call.asks(5);
        assert_eq!(call.word, 64);
        call.connection.connected = true;
        call.look();
        assert!(call.word < 64);
    }

    #[test]
    fn nothing_big_is_asked_for_to_save_data() {
        let mut call = Call::new("saving");
        call.connection.saving = true;
        assert_eq!(call.asks(60), [Some(CallSize::Medium)]);
        call.connection.saving = false;
        assert_eq!(call.asks(1), [Some(CallSize::High)]);
    }

    #[test]
    fn what_has_stopped_is_asked_for_anew() {
        let mut call = Call::new("stops");
        assert_eq!(call.stops(60), None);
        call.blocked = true;
        let after = call.stops(30).unwrap();
        assert!((6.0..=8.0).contains(&after), "{after} s");
        // It doesn't come.
        call.screen.counters = None;
        assert_eq!(call.stops(30), Some(5.5));
        assert_eq!(call.stops(30), Some(11.0));
        // It does, from the beginning.
        call.state.subscribed(&call.screen, call.now);
        call.screen.counters = Some(CallCounters { ssrc: 3, ..Default::default() });
        call.blocked = false;
        assert_eq!(call.asks(1), [Some(CallSize::High)], "the server has forgotten");
        assert_eq!(call.stops(60), None);
    }

    #[test]
    fn a_lost_connection_is_no_reason_to_ask_anew() {
        let mut call = Call::new("lost");
        assert_eq!(call.stops(20), None);
        let before = call.connection.clone();
        for _ in 0..60 {
            call.now += Duration::from_millis(500);
            call.connection.connected = false;
            let tracks = [call.voice.clone(), call.screen.clone()];
            assert_eq!(call.state.look(&call.connection, &tracks, call.now).stopped, [""; 0]);
        }
        call.connection = before;
        assert_eq!(call.stops(20), None);
    }

    #[test]
    fn whose_media_cant_be_decrypted_shows() {
        let mut call = Call::new("decrypts");
        let mut news = |wrong: bool, seconds: u32| -> Vec<CallDecryption> {
            let looks = 0..2 * seconds;
            let news = looks.flat_map(|_| {
                let before = (call.voice.counters.clone().unwrap(), call.screen.counters.clone().unwrap());
                if wrong {
                    // Packets come, and nothing is made of them.
                    let voice = call.voice.counters.as_mut().unwrap();
                    voice.concealed_samples += 24_000;
                }
                let care = call.look();
                if wrong {
                    call.screen.counters.as_mut().unwrap().frames_decoded = before.1.frames_decoded;
                }
                care.decryption
            });
            news.collect()
        };
        let alba = |works| CallDecryption { identity: "alba".into(), works };
        assert_eq!(news(false, 10), [alba(true)]);
        assert_eq!(news(true, 30), [alba(false)]);
        assert_eq!(news(false, 10), [alba(true)]);
        // They're gone.
        assert_eq!(news(true, 30), [alba(false)]);
        let care = call.state.look(&call.connection, &[], call.now);
        assert_eq!(care.decryption, [alba(true)]);
    }

    #[test]
    fn what_is_hidden_as_it_cant_be_decrypted_still_comes() {
        let mut call = Call::new("hidden");
        call.asks(5);
        call.screen.shown = None;
        assert_eq!(call.asks(10), []);
    }
}
