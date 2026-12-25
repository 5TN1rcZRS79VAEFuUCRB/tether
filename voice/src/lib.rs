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

use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant};

use df::tract::{DfParams, DfPlans, DfTract, RuntimeParams};
use ndarray::{ArrayView2, ArrayViewMut2};
use pace::{Pace, SLOW};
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

/// For how many frames the model listens, after a rest, before it's heard: a
/// second to find out what's noise.
const SETTLING: u32 = 100;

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

/// Whether the model keeps up on this device, as busy as it is just now.
fn fast_enough() -> bool {
    let Ok(mut model) = model() else { return false };
    let mut random = 1u32;
    let mut frame = || {
        let noise = (0..FRAME).map(|_| {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((random >> 8) as f32 / (1 << 23) as f32 - 1.) * 0.01
        });
        let input = ArrayView2::from_shape((1, FRAME), &noise.collect::<Vec<f32>>()).expect("a frame").to_owned();
        let mut output = input.clone();
        let start = Instant::now();
        model.process(input.view(), output.view_mut()).map(|_| start.elapsed())
    };
    // What most of them take: the first are slow, and any may have to wait
    // for something else.
    let (mut fast, mut slow) = (0, 0);
    while fast.max(slow) < 25 {
        match frame() {
            Ok(time) if time < SLOW => fast += 1,
            Ok(_) => slow += 1,
            Err(_) => return false,
        }
    }
    fast > slow
}

/// What the model is up to.
enum Doing {
    Cleaning,
    /// Nothing: this device was too slow for it.
    Resting,
    /// Another thread finds out whether it's fast enough by now, and sends a
    /// new one if so.
    Trying(mpsc::Receiver<Cleaner>),
    /// Listening, for so many frames yet, but not heard.
    Settling(u32),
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
    /// Frames in the newest of those.
    listened: usize,
    /// What the frames still inside the model were made louder by, oldest first:
    /// at the start and end of each.
    gains: [f32; LAG + 2],
    /// The last frames as they came, oldest first. Going over to them and
    /// back is no jump, as they're as late as the model's.
    untouched: [Vec<f32>; LAG],
    /// When it got its last frame.
    last: Option<Instant>,
    doing: Doing,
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
            resamplers: resamplers(rate),
            input: vec![0.; FRAME],
            output: vec![0.; FRAME],
            peaks: [0.; 10],
            listened: 0,
            gains: [1.; LAG + 2],
            untouched: std::array::from_fn(|_| vec![0.; rate / 100]),
            last: None,
            doing: Doing::Cleaning,
            pace: Pace::new(),
        })
    }

    /// Finds out whether this device is fast enough for it, and if not, it
    /// rests from the start. Takes longer than a frame.
    pub fn try_out(&mut self) {
        if !fast_enough() {
            self.give_up();
        }
    }

    pub fn rate(&self) -> u32 {
        self.rate as u32
    }

    /// Clean 10 ms of mono sound (from -1 to 1) in place. False when it
    /// couldn't, or while this device is too slow for it; the frame then still
    /// has the noise in it, but goes on from the last one all the same.
    pub fn clean(&mut self, frame: &mut [f32]) -> bool {
        if frame.len() != self.rate / 100 {
            return false;
        }
        if self.last.replace(Instant::now()).is_some_and(|last| last.elapsed() > GAP) {
            self.empty();
        }
        self.untouched.rotate_left(1);
        // `untouched` is what came `LAG` frames ago, and this one takes its place.
        let mut untouched = std::mem::replace(&mut self.untouched[LAG - 1], frame.to_vec());
        match &self.doing {
            Doing::Resting => {
                if self.pace.rest() {
                    self.doing = Doing::Trying(try_again(self.rate as u32));
                }
            }
            Doing::Trying(found) => match found.try_recv() {
                Ok(new) => {
                    (self.model, self.resamplers) = (new.model, new.resamplers);
                    self.doing = Doing::Settling(SETTLING);
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => self.give_up(),
            },
            Doing::Cleaning | Doing::Settling(_) => {
                let start = Instant::now();
                let done = self.run(frame);
                let keeps_up = done && self.pace.took(start.elapsed());
                match self.doing {
                    _ if !done => self.give_up(),
                    Doing::Settling(_) if !keeps_up => self.doing = Doing::Resting,
                    Doing::Settling(0) => {
                        go_over(&mut untouched, frame);
                        self.doing = Doing::Cleaning;
                        frame.copy_from_slice(&untouched);
                        return true;
                    }
                    Doing::Settling(left) => self.doing = Doing::Settling(left - 1),
                    _ if !keeps_up => {
                        go_over(frame, &untouched);
                        self.doing = Doing::Resting;
                        return false;
                    }
                    _ => return true,
                }
            }
        }
        frame.copy_from_slice(&untouched);
        false
    }

    fn give_up(&mut self) {
        self.pace.give_up();
        self.doing = Doing::Resting;
    }

    /// The model's work on a frame. Whether that went well.
    fn run(&mut self, frame: &mut [f32]) -> bool {
        match &mut self.resamplers {
            Some((up, _)) => up.process(frame, &mut self.input),
            None => self.input.copy_from_slice(frame),
        }
        self.make_louder();
        let input = ArrayView2::from_shape((1, FRAME), &self.input).expect("a frame");
        let output = ArrayViewMut2::from_shape((1, FRAME), &mut self.output).expect("a frame");
        if self.model.process(input, output).is_err() {
            return false;
        }
        self.make_as_loud_as_it_was();
        match &mut self.resamplers {
            Some((_, down)) => down.process(&self.output, frame),
            None => frame.copy_from_slice(&self.output),
        }
        true
    }

    /// Nothing that came before is heard any more.
    fn empty(&mut self) {
        self.untouched.iter_mut().for_each(|frame| frame.fill(0.));
        self.resamplers = resamplers(self.rate);
        if self.model.forget().is_err() {
            self.give_up();
        }
    }

    fn make_louder(&mut self) {
        if self.listened == RATE / FRAME {
            self.listened = 0;
            self.peaks.rotate_left(1);
            self.peaks[9] = 0.;
        }
        self.listened += 1;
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

    /// Whether it leaves the noise be for now, as this device was too slow.
    pub fn resting(&self) -> bool {
        !matches!(self.doing, Doing::Cleaning)
    }

    /// Another for sound at another rate. It rests if this one does.
    pub fn at_rate(&self, rate: u32) -> anyhow::Result<Self> {
        let mut other = Self::new(rate)?;
        if self.resting() {
            other.give_up();
        }
        Ok(other)
    }
}

/// To the model's rate and back.
fn resamplers(rate: usize) -> Option<(Resampler, Resampler)> {
    (rate != RATE).then(|| (Resampler::new(rate, RATE), Resampler::new(RATE, rate)))
}

/// A new one, if this device is fast enough by now. Found out on another
/// thread, as it takes longer than a frame.
fn try_again(rate: u32) -> mpsc::Receiver<Cleaner> {
    let (found, new) = mpsc::channel();
    std::thread::spawn(move || {
        if fast_enough()
            && let Ok(cleaner) = Cleaner::new(rate)
        {
            let _ = found.send(cleaner);
        }
    });
    new
}

/// Within a frame from one sound to another, in place of the first.
fn go_over(from: &mut [f32], to: &[f32]) {
    let steps = from.len() as f32;
    for (step, (from, to)) in (1..).zip(from.iter_mut().zip(to)) {
        *from += (to - *from) * step as f32 / steps;
    }
}

/// Evenly from one gain to another over a frame.
fn slide(from: f32, to: f32) -> impl Iterator<Item = f32> {
    (1..=FRAME).map(move |n| from + (to - from) * n as f32 / FRAME as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hum with a bit of hiss, from one frame to the next.
    fn sound(frame: usize) -> Vec<f32> {
        (frame * FRAME..(frame + 1) * FRAME)
            .map(|n| (n as f32 * 0.02).sin() * 0.1 + (n as f32 * n as f32 * 0.37).sin() * 0.01)
            .collect()
    }

    #[test]
    fn giving_way_is_no_jump() {
        let mut cleaner = Cleaner::new(48_000).expect("the model");
        cleaner.give_up();
        // It comes as it was, as late as the model would have it.
        for n in 0..50 {
            let mut frame = sound(n);
            assert!(!cleaner.clean(&mut frame));
            let expected = if n < LAG { vec![0.; FRAME] } else { sound(n - LAG) };
            assert_eq!(frame, expected);
        }
        // And back: nothing is heard of the new one before it has settled.
        let (sender, found) = mpsc::channel();
        sender.send(Cleaner::new(48_000).expect("the model")).unwrap();
        cleaner.doing = Doing::Trying(found);
        let mut last = 0.;
        for n in 50..50 + 2 * SETTLING as usize {
            let mut frame = sound(n);
            let cleaned = cleaner.clean(&mut frame);
            if cleaner.pace.behind() {
                return; // a debug build, or a very busy computer
            }
            assert_eq!(cleaned, n > 50 + SETTLING as usize);
            if !cleaned {
                assert_eq!(frame, sound(n - LAG));
            }
            let step = (frame[0] - last as f32).abs();
            assert!(n == 50 || step < 0.03, "a jump of {step} at {n}");
            last = frame[FRAME - 1];
        }
    }

    #[test]
    fn nothing_from_before_a_gap_is_heard() {
        let mut cleaner = Cleaner::new(48_000).expect("the model");
        for n in 0..30 {
            cleaner.clean(&mut sound(n).iter().map(|sample| sample * 8.).collect::<Vec<_>>());
        }
        cleaner.last = Instant::now().checked_sub(GAP * 2);
        for _ in 0..=LAG {
            let mut frame = vec![0.; FRAME];
            cleaner.clean(&mut frame);
            assert!(frame.iter().all(|sample| sample.abs() < 0.001));
        }
    }
}
