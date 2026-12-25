//! Takes everything but the voice out of what a microphone hears: fans,
//! typing, traffic, a television in the next room.
//!
//! A small neural network (DeepFilterNet 3, in `third_party/deep_filter`)
//! does the work, on this device's processor. It hears the full range of a
//! voice (48 kHz) and puts it 30 ms behind.
//!
//! `EchoFinder` tells whether the microphone hears the speakers.

mod echo;
mod pace;
mod resample;

pub use echo::{Echo, EchoFinder};

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use df::tract::{DfParams, DfPlans, DfTract, RuntimeParams};
use ndarray::{ArrayView2, ArrayViewMut2};
use pace::{Next, Pace};
use resample::Resampler;

static MODEL: &[u8] = include_bytes!("../../third_party/deep_filter/model/DeepFilterNet3_onnx.tar.gz");
const RATE: usize = 48_000;
/// 10 ms, which is how WebRTC hands out sound too.
const FRAME: usize = RATE / 100;

/// How many frames behind its input the model's output is.
const LAG: usize = 3;

/// After longer than this without a frame, as while the microphone was muted,
/// what's still in the model is from before that, and is never heard.
const GAP: Duration = Duration::from_millis(500);

/// A microphone whose loudest moments stay below this is made louder for the
/// model, which would take so quiet a voice for noise.
const PEAK: f32 = 0.05;
/// Not louder than this, or the faintest hiss would look like a voice.
const MOST_GAIN: f32 = 20.;
/// By this much a frame: some 6 dB a second.
const GAIN_STEP: f32 = 1.007;

/// Always run all of the model. By default it skips parts for frames it finds
/// clean or hopeless, and the voice jumps in loudness.
fn how() -> RuntimeParams {
    RuntimeParams::default_with_ch(1).with_thresholds(-100., 100., 100.)
}

/// Read once: it takes a while.
fn model() -> anyhow::Result<DfTract> {
    static READ: OnceLock<Result<DfPlans, String>> = OnceLock::new();
    let read = || DfParams::from_bytes(MODEL).and_then(|params| DfPlans::new(params, &how()));
    let plans = READ.get_or_init(|| read().map_err(|error| format!("{error:#}")));
    DfTract::new(plans.as_ref().map_err(|error| anyhow::anyhow!("reading the model: {error}"))?, &how())
}

/// Cleans one microphone's sound, a 10 ms frame at a time.
pub struct Cleaner {
    model: DfTract,
    rate: usize,
    /// To the model's rate and back, when the microphone's is another.
    resamplers: Option<(Resampler, Resampler)>,
    input: Vec<f32>,
    output: Vec<f32>,
    /// The loudest moment of each of the last seconds, the newest last.
    peaks: [f32; 10],
    /// What the frames still inside the model were made louder by, oldest first:
    /// at the start and end of each.
    gains: [f32; LAG + 2],
    /// When it got its last frame.
    last: Option<Instant>,
    pace: Pace,
}

// SAFETY: the model's state counts its references to its own buffers without
// atomics, which is all that keeps it to one thread. Every one of those
// references is inside this struct, so they move together.
unsafe impl Send for Cleaner {}

impl Cleaner {
    /// The first takes a moment (it reads the model), so not on a thread
    /// that carries sound. `rate` is 8, 16, 32 or 48 kHz.
    pub fn new(rate: u32) -> anyhow::Result<Self> {
        let rate = rate as usize;
        anyhow::ensure!(matches!(rate, 8_000 | 16_000 | 32_000 | 48_000), "sound at {rate} Hz");
        Ok(Self {
            model: model()?,
            rate,
            resamplers: (rate != RATE).then(|| (Resampler::new(rate, RATE), Resampler::new(RATE, rate))),
            input: vec![0.; FRAME],
            output: vec![0.; FRAME],
            peaks: [0.; 10],
            gains: [1.; LAG + 2],
            last: None,
            pace: Pace::new(),
        })
    }

    pub fn rate(&self) -> u32 {
        self.rate as u32
    }

    /// Clean 10 ms of mono sound (from -1 to 1) in place. False when it
    /// couldn't, or while this device is too slow for it; the frame is then
    /// as it was.
    pub fn clean(&mut self, frame: &mut [f32]) -> bool {
        if frame.len() != self.rate / 100 {
            return false;
        }
        match self.pace.next() {
            Next::Go => {}
            Next::Rest => return false,
            Next::Afresh => match Self::new(self.rate as u32) {
                Ok(new) => *self = Self { pace: std::mem::replace(&mut self.pace, Pace::new()), ..new },
                Err(_) => {
                    self.pace.give_up();
                    return false;
                }
            },
        }
        if self.last.replace(Instant::now()).is_some_and(|last| last.elapsed() > GAP) {
            self.empty();
        }
        let start = Instant::now();
        match &mut self.resamplers {
            Some((up, _)) => up.process(frame, &mut self.input),
            None => self.input.copy_from_slice(frame),
        }
        self.make_louder();
        let input = ArrayView2::from_shape((1, FRAME), &self.input).expect("a frame");
        let output = ArrayViewMut2::from_shape((1, FRAME), &mut self.output).expect("a frame");
        if self.model.process(input, output).is_err() {
            self.pace.give_up();
            return false;
        }
        self.make_as_loud_as_it_was();
        match &mut self.resamplers {
            Some((_, down)) => down.process(&self.output, frame),
            None => frame.copy_from_slice(&self.output),
        }
        if self.pace.took(start.elapsed()) {
            self.peaks.rotate_left(1);
            self.peaks[9] = 0.;
        }
        true
    }

    /// Silence through the model until nothing of what was in it is left.
    fn empty(&mut self) {
        self.input.fill(0.);
        for _ in 0..=LAG {
            let input = ArrayView2::from_shape((1, FRAME), &self.input).expect("a frame");
            let output = ArrayViewMut2::from_shape((1, FRAME), &mut self.output).expect("a frame");
            let _ = self.model.process(input, output);
            self.gains.rotate_left(1);
            self.gains[LAG + 1] = self.gains[LAG];
        }
    }

    fn make_louder(&mut self) {
        let loudest = self.input.iter().fold(0f32, |most, sample| most.max(sample.abs()));
        self.peaks[9] = self.peaks[9].max(loudest);
        let peak = self.peaks.iter().fold(0f32, |most, peak| most.max(*peak));
        let wanted = (PEAK / peak.max(1e-6)).clamp(1., MOST_GAIN);
        let gain = self.gains[LAG + 1];
        self.gains.rotate_left(1);
        // Down at once for a loud moment, and up slowly.
        self.gains[LAG + 1] = wanted.min(gain * GAIN_STEP);
        for (sample, gain) in self.input.iter_mut().zip(slide(self.gains[LAG], self.gains[LAG + 1])) {
            *sample *= gain;
        }
    }

    fn make_as_loud_as_it_was(&mut self) {
        for (sample, gain) in self.output.iter_mut().zip(slide(self.gains[0], self.gains[1])) {
            *sample /= gain;
        }
    }

    /// Whether it leaves the sound alone for now, as this device was too slow.
    pub fn resting(&self) -> bool {
        self.pace.resting()
    }
}

/// Evenly from one gain to another over a frame.
fn slide(from: f32, to: f32) -> impl Iterator<Item = f32> {
    (1..=FRAME).map(move |n| from + (to - from) * n as f32 / FRAME as f32)
}
