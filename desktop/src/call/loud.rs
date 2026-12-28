//! How loud everybody talks, for the line that trembles with their voices. It's
//! taken from the sound itself, as it's played or recorded: the server says it
//! only a few times a second, and late. Nothing is kept of what it hears, only
//! how loud it was, for the log.

use std::{
    fmt,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use futures_util::StreamExt;
use livekit::webrtc::{audio_stream::native::NativeAudioStream, audio_track::RtcAudioTrack};

/// Less is silence, in decibels below the loudest there can be, and a voice
/// doesn't get louder than the other.
const QUIET: f32 = -48.0;
const FULL: f32 = -16.0;
/// Something is a voice when it's this much louder than the noise there is.
const OVER_NOISE: f32 = 8.0;
/// Nobody talks this long without a gap between two sounds. The least there was
/// in twice this time is the noise.
const STRETCH: Duration = Duration::from_millis(1_500);
/// What's left of a sound after each 10 ms of something quieter. It's asked for
/// less often than that.
const LEFT: f32 = 0.85;
/// Nobody listens any more once there was nothing for this long.
const OLD: Duration = Duration::from_millis(500);
/// So many times 10 ms of a voice say what it's like.
const ENOUGH: u32 = 300;

struct Heard {
    /// How loud it was just now: a share of the loudest there can be.
    level: f32,
    /// The least there was in this stretch of time and in the one before, in
    /// decibels, and since when this one is.
    least: [f32; 2],
    since: Option<Instant>,
    at: Option<Instant>,
    /// Since the log was told last.
    lately: Lately,
}

impl Heard {
    const fn new() -> Self {
        Self { level: 0.0, least: [0.0; 2], since: None, at: None, lately: Lately::new() }
    }

    /// 10 ms of it.
    fn sound(&mut self, frame: &[f32], now: Instant) {
        self.at = Some(now);
        let power = mean(frame.iter().map(|sample| sample * sample));
        let level = power.sqrt();
        self.level = level.max(self.level * LEFT);
        let level = decibels(level);
        match self.since {
            Some(since) if now.saturating_duration_since(since) < STRETCH => self.least[0] = self.least[0].min(level),
            since => {
                self.least = [level, if since.is_some() { self.least[0] } else { level }];
                self.since = Some(now);
            }
        }
        self.lately.sound(frame, power, level > self.voice_from());
    }

    /// What's louder is a voice, in decibels.
    fn voice_from(&self) -> f32 {
        let noise = self.least[0].min(self.least[1]);
        // A long loud note isn't noise.
        (noise + OVER_NOISE).clamp(QUIET, FULL - 10.0)
    }

    fn lately(&mut self) -> Option<Voice> {
        std::mem::replace(&mut self.lately, Lately::new()).voice()
    }

    /// From 0 to 1. None if there's nothing to go by.
    fn loudness(&self, now: Instant) -> Option<f64> {
        if now.saturating_duration_since(self.at?) > OLD {
            return None;
        }
        let least = self.voice_from();
        Some(f64::from((decibels(self.level) - least) / (FULL - least)).clamp(0.0, 1.0))
    }
}

/// Sums of what was heard, 10 ms at a time.
struct Lately {
    talked: u32,
    voice: f32,
    highs: f32,
    top: f32,
    paused: u32,
    pauses: f32,
}

impl Lately {
    const fn new() -> Self {
        Self { talked: 0, voice: 0.0, highs: 0.0, top: 0.0, paused: 0, pauses: 0.0 }
    }

    fn sound(&mut self, frame: &[f32], power: f32, talks: bool) {
        if !talks {
            self.paused += 1;
            self.pauses += power;
            return;
        }
        self.talked += 1;
        self.voice += power;
        // The difference from one sample to the next, four times over: that
        // leaves as good as nothing of what's below 4 kHz.
        let highs = frame.windows(5).map(|x| (x[0] - 4.0 * x[1] + 6.0 * x[2] - 4.0 * x[3] + x[4]).powi(2) / 70.0);
        self.highs += mean(highs);
        self.top = frame.iter().fold(self.top, |top, sample| top.max(sample.abs()));
    }

    fn voice(&self) -> Option<Voice> {
        let mean = |sum: f32, count: u32| decibels((sum / count.max(1) as f32).sqrt());
        let level = mean(self.voice, self.talked);
        (self.talked >= ENOUGH).then(|| Voice {
            level,
            top: decibels(self.top),
            highs: mean(self.highs, self.talked) - level,
            pauses: mean(self.pauses, self.paused),
        })
    }
}

/// What a voice was like, in decibels, for the log. When somebody sounded bad,
/// that tells whether it was their microphone: too quiet, too loud, noisy, or
/// like a telephone (without its highs: they're 20 to 35 dB below the voice, and
/// 50 or more with many a headset over Bluetooth).
#[derive(Debug)]
pub struct Voice {
    level: f32,
    top: f32,
    highs: f32,
    pauses: f32,
}

impl fmt::Display for Voice {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Self { level, top, highs, pauses } = self;
        write!(f, "a voice at {level:.0} dB, tops {top:.0}, highs {highs:.0}, pauses {pauses:.0}")
    }
}

fn decibels(level: f32) -> f32 {
    20.0 * level.max(1e-5).log10()
}

fn mean(values: impl ExactSizeIterator<Item = f32>) -> f32 {
    let count = values.len().max(1) as f32;
    values.sum::<f32>() / count
}

static MINE: Mutex<Heard> = Mutex::new(Heard::new());

/// On the thread with the microphone's sound: 10 ms of it, as it's sent.
pub fn mine_was(frame: &[f32]) {
    MINE.lock().unwrap().sound(frame, Instant::now());
}

/// How loud you talk, from 0 to 1. None if nothing comes.
pub fn mine() -> Option<f64> {
    MINE.lock().unwrap().loudness(Instant::now())
}

/// What your voice was like since this was asked last. None if there was hardly any.
pub fn mine_lately() -> Option<Voice> {
    MINE.lock().unwrap().lately()
}

/// Listens to somebody's voice, for as long as it's kept.
pub struct Listening {
    heard: Arc<Mutex<Heard>>,
    task: tokio::task::JoinHandle<()>,
}

impl Listening {
    pub fn to(track: RtcAudioTrack) -> Self {
        let heard = Arc::new(Mutex::new(Heard::new()));
        let hears = heard.clone();
        let task = tokio::spawn(async move {
            // As it was sent: deafened, or with their volume down, it's still
            // there.
            let mut sound = NativeAudioStream::new(track, 48_000, 1);
            while let Some(frame) = sound.next().await {
                let frame: Vec<f32> = frame.data.iter().map(|sample| f32::from(*sample) / 32_768.0).collect();
                hears.lock().unwrap().sound(&frame, Instant::now());
            }
        });
        Self { heard, task }
    }

    /// From 0 to 1. None if nothing comes.
    pub fn loudness(&self) -> Option<f64> {
        self.heard.lock().unwrap().loudness(Instant::now())
    }

    /// What their voice was like since this was asked last. None if there was hardly any.
    pub fn lately(&self) -> Option<Voice> {
        self.heard.lock().unwrap().lately()
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// The same for what the server says somebody's level is.
pub fn said(level: f32) -> f64 {
    f64::from((decibels(level) - QUIET) / (FULL - QUIET)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One after the other, so many 10 ms of so many decibels, and how loud it
    /// is said to be at the end of each.
    fn after(parts: &[(u64, f32)]) -> Vec<f64> {
        let mut heard = Heard::new();
        let mut now = Instant::now();
        parts
            .iter()
            .map(|(frames, decibels)| {
                for _ in 0..*frames {
                    now += Duration::from_millis(10);
                    heard.sound(&[10f32.powf(decibels / 20.0); 480], now);
                }
                heard.loudness(now).unwrap()
            })
            .collect()
    }

    #[test]
    fn a_voice_is_there_at_once_and_soon_gone() {
        let [before, talks, louder, shortly, gone] =
            after(&[(200, -70.0), (1, -30.0), (1, -16.0), (3, -70.0), (30, -70.0)])[..]
        else {
            panic!()
        };
        assert_eq!(before, 0.0);
        assert!((0.5..0.6).contains(&talks), "{talks}");
        assert!(louder > 0.99, "{louder}");
        assert!((0.7..0.95).contains(&shortly), "{shortly}: it isn't missed when it's asked for now and then");
        assert_eq!(gone, 0.0);
    }

    #[test]
    fn a_noise_that_stays_is_no_voice() {
        // A fan starts. After three seconds it's known, and a voice still shows.
        let loud = after(&[(200, -90.0), (10, -38.0), (320, -38.0), (3, -20.0), (100, -38.0)]);
        assert!(loud[1] > 0.2, "{loud:?}");
        assert_eq!(loud[2], 0.0, "{loud:?}");
        assert!(loud[3] > 0.6, "{loud:?}");
        assert_eq!(loud[4], 0.0, "{loud:?}");
    }

    #[test]
    fn a_long_note_stays_one() {
        let loud = after(&[(1, -20.0), (1_000, -18.0)]);
        assert!(loud[1] > 0.7, "{loud:?}");
    }

    #[test]
    fn the_log_says_what_a_voice_was_like() {
        // Words of 200 ms with 100 ms in between, of low sounds and some hiss.
        let mut random = 1u32;
        let mut frame = |at: u32, voice: f32, hiss: f32| -> Vec<f32> {
            let angle = std::f32::consts::TAU * 200.0 / 48_000.0;
            (0..480)
                .map(|n| {
                    random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let noise = (random >> 8) as f32 / (1 << 23) as f32 - 1.0;
                    let on = if at % 30 < 20 { voice } else { 0.0 };
                    on * (angle * (at * 480 + n) as f32).sin() * 2f32.sqrt() + hiss * noise * 3f32.sqrt()
                })
                .collect()
        };
        let mut heard = Heard::new();
        let mut now = Instant::now();
        let mut hear = |heard: &mut Heard, times: u32, voice: f32, hiss: f32| {
            for at in 0..times {
                now += Duration::from_millis(10);
                heard.sound(&frame(at, voice, hiss), now);
            }
        };
        hear(&mut heard, 600, 0.1, 0.001);
        let voice = heard.lately().unwrap();
        assert!((voice.level + 20.0).abs() < 0.3, "{voice:?}");
        assert!((voice.top + 17.0).abs() < 0.3, "{voice:?}");
        assert!((voice.highs + 40.0).abs() < 1.0, "{voice:?}");
        assert!((voice.pauses + 60.0).abs() < 0.5, "{voice:?}");
        assert_eq!(voice.to_string(), "a voice at -20 dB, tops -17, highs -40, pauses -60");
        // Only what came since then: a telephone's sound, half as loud.
        hear(&mut heard, 600, 0.05, 0.00001);
        let voice = heard.lately().unwrap();
        assert!((voice.level + 26.0).abs() < 0.3 && voice.highs < -60.0 && voice.pauses < -90.0, "{voice:?}");
        // A few words don't say much.
        hear(&mut heard, 300, 0.1, 0.001);
        assert!(heard.lately().is_none());
    }

    #[test]
    fn nothing_says_how_loud_it_is_once_no_sound_comes() {
        let mut heard = Heard::new();
        let now = Instant::now();
        assert_eq!(heard.loudness(now), None);
        heard.sound(&[0.1; 480], now);
        assert!(heard.loudness(now + Duration::from_millis(400)).is_some());
        assert_eq!(heard.loudness(now + Duration::from_millis(600)), None);
    }
}
