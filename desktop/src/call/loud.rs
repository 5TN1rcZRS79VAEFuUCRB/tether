//! How loud everybody talks, for the line that trembles with their voices. It's
//! taken from the sound itself, as it's played or recorded: the server says it
//! only a few times a second, and late. Nothing is kept of what it hears.

use std::{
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

struct Heard {
    /// How loud it was just now: a share of the loudest there can be.
    level: f32,
    /// The least there was in this stretch of time and in the one before, in
    /// decibels, and since when this one is.
    least: [f32; 2],
    since: Option<Instant>,
    at: Option<Instant>,
}

impl Heard {
    const fn new() -> Self {
        Self { level: 0.0, least: [0.0; 2], since: None, at: None }
    }

    /// 10 ms of it.
    fn sound(&mut self, level: f32, now: Instant) {
        self.at = Some(now);
        self.level = level.max(self.level * LEFT);
        let level = decibels(level);
        match self.since {
            Some(since) if now.saturating_duration_since(since) < STRETCH => self.least[0] = self.least[0].min(level),
            since => {
                self.least = [level, if since.is_some() { self.least[0] } else { level }];
                self.since = Some(now);
            }
        }
    }

    /// From 0 to 1. None if there's nothing to go by.
    fn loudness(&self, now: Instant) -> Option<f64> {
        if now.saturating_duration_since(self.at?) > OLD {
            return None;
        }
        let noise = self.least[0].min(self.least[1]);
        // A long loud note isn't noise.
        let least = (noise + OVER_NOISE).clamp(QUIET, FULL - 10.0);
        Some(f64::from((decibels(self.level) - least) / (FULL - least)).clamp(0.0, 1.0))
    }
}

fn decibels(level: f32) -> f32 {
    20.0 * level.max(1e-5).log10()
}

/// Of the samples' squares, how loud they are together.
fn level(squares: impl ExactSizeIterator<Item = f32>) -> f32 {
    let count = squares.len().max(1) as f32;
    (squares.sum::<f32>() / count).sqrt()
}

static MINE: Mutex<Heard> = Mutex::new(Heard::new());

/// On the thread with the microphone's sound: 10 ms of it, as it's sent.
pub fn mine_was(frame: &[f32]) {
    let level = level(frame.iter().map(|sample| sample * sample));
    MINE.lock().unwrap().sound(level, Instant::now());
}

/// How loud you talk, from 0 to 1. None if nothing comes.
pub fn mine() -> Option<f64> {
    MINE.lock().unwrap().loudness(Instant::now())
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
                let level = level(frame.data.iter().map(|sample| (f32::from(*sample) / 32_768.0).powi(2)));
                hears.lock().unwrap().sound(level, Instant::now());
            }
        });
        Self { heard, task }
    }

    /// From 0 to 1. None if nothing comes.
    pub fn loudness(&self) -> Option<f64> {
        self.heard.lock().unwrap().loudness(Instant::now())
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
                    heard.sound(10f32.powf(decibels / 20.0), now);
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
    fn nothing_says_how_loud_it_is_once_no_sound_comes() {
        let mut heard = Heard::new();
        let now = Instant::now();
        assert_eq!(heard.loudness(now), None);
        heard.sound(0.1, now);
        assert!(heard.loudness(now + Duration::from_millis(400)).is_some());
        assert_eq!(heard.loudness(now + Duration::from_millis(600)), None);
    }
}
