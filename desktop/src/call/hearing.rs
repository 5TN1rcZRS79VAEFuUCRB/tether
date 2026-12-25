//! Whether the microphone hears anything at all in a call, to tell someone
//! whose microphone is silent. Nothing is kept of what it hears.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

/// Even in a very quiet room a microphone rustles more than this.
const SILENCE: f32 = 2.0 / 32_768.0;
/// This long without the slightest sound isn't just someone listening.
const SILENT_FOR: Duration = Duration::from_secs(15);
/// Shorter silences say nothing about the microphone.
const PAUSE: Duration = Duration::from_secs(1);

struct Heard {
    /// Since when it's been silent.
    silent: Option<Instant>,
    /// When it was last listened to before anything was done to its sound.
    raw: Option<Instant>,
    /// Some microphones are silent between words, because they or a program
    /// take the noise out: their silence means nothing.
    pauses: bool,
}

impl Heard {
    const fn new() -> Self {
        Self { silent: None, raw: None, pauses: false }
    }

    fn sound(&mut self, frame: &[f32], now: Instant) {
        if frame.iter().all(|sample| sample.abs() < SILENCE) {
            self.silent.get_or_insert(now);
        } else if let Some(since) = self.silent.take()
            && now - since >= PAUSE
        {
            self.pauses = true;
        }
    }

    fn silent(&self, now: Instant) -> bool {
        !self.pauses && self.silent.is_some_and(|since| now - since >= SILENT_FOR)
    }
}

static HEARD: Mutex<Heard> = Mutex::new(Heard::new());

/// A call begins, or another microphone was chosen.
pub fn start() {
    *HEARD.lock().unwrap() = Heard::new();
}

/// Muted, it's off, and that isn't silence.
pub fn muted() {
    HEARD.lock().unwrap().silent = None;
}

/// On the thread with the microphone's sound: 10 ms as they came.
pub fn raw(frame: &[f32]) {
    let (mut heard, now) = (HEARD.lock().unwrap(), Instant::now());
    heard.raw = Some(now);
    heard.sound(frame, now);
}

/// The same without the echo, for when nobody listened before that.
pub fn without_echo(frame: &[f32]) {
    let (mut heard, now) = (HEARD.lock().unwrap(), Instant::now());
    if heard.raw.is_none_or(|raw| now - raw > PAUSE) {
        heard.sound(frame, now);
    }
}

/// It hasn't made the slightest sound for a while.
pub fn silent() -> bool {
    HEARD.lock().unwrap().silent(Instant::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dead_microphone_is_told_from_one_that_waits_for_words() {
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let mut heard = Heard::new();
        heard.sound(&[0.0; 4], at(0));
        heard.sound(&[0.0; 4], at(14));
        assert!(!heard.silent(at(14)));
        assert!(heard.silent(at(15)));
        // Switched back on.
        heard.sound(&[0.0, 0.001], at(20));
        assert!(!heard.silent(at(20)));

        let mut heard = Heard::new();
        heard.sound(&[0.01], at(0));
        heard.sound(&[0.0], at(1));
        heard.sound(&[0.01], at(4));
        heard.sound(&[0.0], at(5));
        assert!(!heard.silent(at(60)), "it was silent between words before");
    }
}
