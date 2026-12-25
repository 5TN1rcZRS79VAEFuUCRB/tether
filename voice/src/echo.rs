//! Tells whether a microphone hears what the speakers play.
//!
//! WebRTC takes echo out by turning the microphone down wherever there might
//! be some, and until proven otherwise it takes it that there is. Whoever
//! wears headphones, and has no echo, then loses parts of what they say
//! whenever someone else talks too. So look for the echo first: what's played
//! turns up in the microphone a bit later, quieter and changed by the room,
//! but it still lines up at one delay, which nothing else does.

use std::sync::Arc;

use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

use crate::resample::Resampler;

/// Enough of a voice to line up.
const RATE: usize = 8_000;
/// This much of the microphone is compared at a time, …
const PIECE: usize = 2_048;
/// … this often.
const STEP: usize = PIECE / 2;
/// How much later than it's played something may be heard, at most. Bluetooth
/// takes long.
const LONGEST: usize = 4_800;
/// And how much earlier: the two come from different threads.
const EARLIEST: usize = 800;
const PLAYED: usize = EARLIEST + LONGEST + PIECE;
const SIZE: usize = 8_192;
/// From here up: below are hum and rumble, which line up with any other hum.
const LOWEST_PITCH: usize = 300;
const HIGHEST_PITCH: usize = 3_600;

/// What's played counts from this loudness on.
const PLAYING: f32 = 0.003;
/// A microphone below this hears nothing at all.
const SILENCE: f32 = 0.000_2;
/// Two voices, or a note and a voice, line up by chance now and then, but not
/// for long. So the pieces go to two memories by turns, this many at a time,
/// and only what's in both counts.
const TURN: usize = 4;
/// How far the best delay must stand out from the others in both of them, in
/// standard deviations of theirs. Chance makes some 3 of it, and in 80
/// minutes of calls without an echo it never made more than this.
const FOUND: f32 = 6.5;
/// Once found it's still there down to this.
const LOST: f32 = 4.5;
/// There's none once this many pieces in a row, with something playing, had
/// nothing like it: 3 s, …
const ENOUGH: u32 = 24;
/// … or 10 s where there was one before.
const ENOUGH_AFTER_ONE: u32 = 80;
/// An echo that much quieter than the voice is lost in it.
const INAUDIBLE: f32 = 0.004;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Echo {
    /// Too little has been played to tell.
    Unknown,
    None,
    Heard,
}

/// The newest samples, and how many there have been in all.
struct Track {
    rate: usize,
    resampler: Option<Resampler>,
    samples: Vec<f32>,
    total: usize,
    keep: usize,
}

impl Track {
    fn new(keep: usize) -> Self {
        Self { rate: RATE, resampler: None, samples: vec![0.; keep], total: 0, keep }
    }

    fn push(&mut self, frame: &[f32], rate: u32) -> bool {
        let rate = rate as usize;
        if !matches!(rate, 8_000 | 16_000 | 32_000 | 48_000) || frame.len() != rate / 100 {
            return false;
        }
        if rate != self.rate {
            self.rate = rate;
            self.resampler = (rate != RATE).then(|| Resampler::new(rate, RATE));
        }
        let mut new = [0.; RATE / 100];
        match &mut self.resampler {
            Some(resampler) => resampler.process(frame, &mut new),
            None => new.copy_from_slice(frame),
        }
        if self.samples.len() >= 2 * self.keep {
            self.samples.drain(..self.samples.len() - self.keep);
        }
        self.samples.extend_from_slice(&new);
        self.total += new.len();
        true
    }

    /// `count` samples up to the one with this number.
    fn piece(&self, end: usize, count: usize) -> Option<&[f32]> {
        let after = self.total.checked_sub(end)?;
        let end = self.samples.len().checked_sub(after)?;
        self.samples.get(end.checked_sub(count)?..end)
    }
}

/// How well everything lined up at each delay, over a while.
struct Memory {
    sum: Vec<Complex32>,
}

impl Memory {
    /// By this much a piece fades with each one that follows: a memory of
    /// some 6 s.
    const FADE: f32 = 0.96;

    fn new() -> Self {
        Self { sum: vec![Complex32::default(); SIZE / 2 + 1] }
    }

    fn add(&mut self, piece: &[Complex32]) {
        for (sum, new) in self.sum.iter_mut().zip(piece) {
            *sum = *sum * Self::FADE + new;
        }
    }

    fn forget(&mut self) {
        self.sum.fill(Complex32::default());
    }
}

pub struct EchoFinder {
    played: Track,
    heard: Track,
    /// How many more samples have been played than heard, when last compared.
    ahead: Option<isize>,
    compared: usize,
    forward: Arc<dyn RealToComplex<f32>>,
    back: Arc<dyn ComplexToReal<f32>>,
    memories: [Memory; 2],
    /// How many pieces they've had.
    pieces: usize,
    /// How many in a row had no echo.
    without: u32,
    /// The loudest the microphone has been lately, on average over a piece.
    loudest: f32,
    echo: Echo,
}

impl EchoFinder {
    /// `echo` is what to go by until it's known.
    pub fn new(echo: Echo) -> Self {
        let mut planner = RealFftPlanner::new();
        Self {
            played: Track::new(PLAYED + 2 * RATE),
            heard: Track::new(PIECE + RATE),
            ahead: None,
            compared: 0,
            forward: planner.plan_fft_forward(SIZE),
            back: planner.plan_fft_inverse(SIZE),
            memories: [Memory::new(), Memory::new()],
            pieces: 0,
            without: 0,
            loudest: 0.,
            echo,
        }
    }

    /// 10 ms of what the speakers play, mono, from -1 to 1.
    pub fn played(&mut self, frame: &[f32], rate: u32) {
        self.played.push(frame, rate);
    }

    /// 10 ms of what the microphone hears.
    pub fn heard(&mut self, frame: &[f32], rate: u32) -> Echo {
        if self.heard.push(frame, rate) && self.heard.total >= self.compared + STEP {
            self.compared = self.heard.total;
            self.compare();
        }
        self.echo
    }

    fn compare(&mut self) {
        // By count, not by when they came: they come in bursts. Unless one of
        // them stopped for a while.
        let ahead = self.played.total as isize - self.heard.total as isize;
        let expected = match self.ahead {
            Some(expected) if (ahead - expected).unsigned_abs() < EARLIEST => expected,
            _ => {
                self.memories.iter_mut().for_each(Memory::forget);
                self.pieces = 0;
                *self.ahead.insert(ahead)
            }
        };
        let end = (self.heard.total as isize + expected + EARLIEST as isize).min(self.played.total as isize);
        // What's missing of the newest is silence.
        let missing = (self.heard.total as isize + expected + EARLIEST as isize - end) as usize;
        let (Some(heard), Some(played)) = (
            self.heard.piece(self.heard.total, PIECE),
            usize::try_from(end).ok().and_then(|end| self.played.piece(end, PLAYED - missing)),
        ) else {
            return;
        };
        let loudness = level(heard);
        self.loudest = (self.loudest * 0.99).max(loudness);
        if level(played) < PLAYING {
            return;
        }
        if loudness < SILENCE {
            return self.nothing();
        }

        let spectrum = |samples: &[f32]| {
            let mut input = self.forward.make_input_vec();
            input[..samples.len()].copy_from_slice(samples);
            let mut output = self.forward.make_output_vec();
            // Only fails for wrong lengths.
            let _ = self.forward.process(&mut input, &mut output);
            output
        };
        let (a, b) = (spectrum(heard), spectrum(played));
        // Every pitch counts the same, however loud: the room and the speaker
        // change that, but not when it's heard.
        let pitches = LOWEST_PITCH * SIZE / RATE..HIGHEST_PITCH * SIZE / RATE;
        let mut same = vec![Complex32::default(); SIZE / 2 + 1];
        for k in pitches {
            let both = a[k].conj() * b[k];
            let size = both.norm();
            if size > 1e-12 {
                same[k] = both / size;
            }
        }
        self.memories[self.pieces / TURN % 2].add(&same);
        self.pieces += 1;
        let (at, clear) = self.best();
        if clear > if self.echo == Echo::Heard { LOST } else { FOUND } && self.audible(at, heard, played) {
            self.without = 0;
            self.echo = Echo::Heard;
        } else {
            self.nothing();
        }
    }

    fn nothing(&mut self) {
        self.without += 1;
        if self.without >= if self.echo == Echo::Heard { ENOUGH_AFTER_ONE } else { ENOUGH } {
            self.echo = Echo::None;
        }
    }

    /// Where it lined up best, and how far that stands out.
    fn best(&self) -> (usize, f32) {
        let [mut one, other] = self.memories.each_ref().map(|memory| {
            let mut sum = memory.sum.clone();
            let mut delays = self.back.make_output_vec();
            let _ = self.back.process(&mut sum, &mut delays);
            delays.truncate(EARLIEST + LONGEST + 1);
            let usual = level(&delays).max(f32::MIN_POSITIVE);
            delays.iter_mut().for_each(|value| *value = value.abs() / usual);
            delays
        });
        one.iter_mut().zip(other).for_each(|(one, other)| *one = one.min(other));
        one.into_iter().enumerate().max_by(|(_, a), (_, b)| a.total_cmp(b)).unwrap_or_default()
    }

    /// Whether anyone could hear it next to the voice. Headphones let out a bit.
    fn audible(&self, at: usize, heard: &[f32], played: &[f32]) -> bool {
        let Some(played) = played.get(at..(at + PIECE).min(played.len())) else { return true };
        let same: f32 = heard.iter().zip(played).map(|(a, b)| a * b).sum();
        let all: f32 = played.iter().map(|sample| sample * sample).sum();
        // Reflections add about as much again.
        let echo = 2. * (same / all.max(1e-9)).abs() * level(played);
        echo > INAUDIBLE * self.loudest.max(0.01)
    }

    pub fn echo(&self) -> Echo {
        self.echo
    }
}

fn level(samples: &[f32]) -> f32 {
    (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len().max(1) as f32).sqrt()
}
