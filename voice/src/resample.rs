//! Between the rates WebRTC uses, a 10 ms frame at a time.

use std::f64::consts::PI;

/// How many samples each new one is made of, at the lower rate.
const WIDTH: usize = 32;

pub struct Resampler {
    up: usize,
    down: usize,
    /// One short filter for each place a new sample can fall between old ones.
    filters: Vec<Vec<f32>>,
    /// The end of what came before, then the current frame.
    samples: Vec<f32>,
    taps: usize,
}

impl Resampler {
    pub fn new(from: usize, to: usize) -> Self {
        let shared = divisor(from, to);
        let (up, down) = (to / shared, from / shared);
        // A windowed sinc that keeps what both rates can hold.
        let cutoff = 0.94 * (1f64).min(to as f64 / from as f64);
        let taps = (WIDTH as f64 * (from as f64 / to as f64).max(1.)).ceil() as usize;
        let middle = taps as f64 / 2.;
        let filters = (0..up)
            .map(|phase| {
                let at = |tap: usize| {
                    let x = tap as f64 + phase as f64 / up as f64 - middle;
                    let sinc = if x == 0. { 1. } else { (PI * x * cutoff).sin() / (PI * x * cutoff) };
                    let window = if x.abs() < middle { 0.5 + 0.5 * (PI * x / middle).cos() } else { 0. };
                    sinc * window
                };
                let sum: f64 = (0..taps).map(at).sum();
                (0..taps).map(|tap| (at(tap) / sum) as f32).collect()
            })
            .collect();
        Self { up, down, filters, samples: vec![0.; taps - 1 + from / 100], taps }
    }

    /// 10 ms in, 10 ms out.
    pub fn process(&mut self, input: &[f32], output: &mut [f32]) {
        let before = self.taps - 1;
        self.samples[before..].copy_from_slice(input);
        for (n, out) in output.iter_mut().enumerate() {
            let (newest, phase) = (before + n * self.down / self.up, n * self.down % self.up);
            *out = self.filters[phase]
                .iter()
                .zip(self.samples[..=newest].iter().rev())
                .map(|(weight, sample)| weight * sample)
                .sum();
        }
        self.samples.copy_within(input.len().., 0);
    }
}

fn divisor(a: usize, b: usize) -> usize {
    if b == 0 { a } else { divisor(b, a % b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: usize, pitch: f64) -> Vec<f32> {
        (0..rate / 2).map(|n| (2. * PI * pitch * n as f64 / rate as f64).sin() as f32 * 0.5).collect()
    }

    fn convert(from: usize, to: usize, input: &[f32]) -> Vec<f32> {
        let mut resampler = Resampler::new(from, to);
        let mut output = vec![0.; to / 100];
        input
            .chunks_exact(from / 100)
            .flat_map(|frame| {
                resampler.process(frame, &mut output);
                output.clone()
            })
            .collect()
    }

    /// There and back again, a tone is the same but for a delay.
    #[test]
    fn a_tone_survives_the_round_trip() {
        for rate in [8_000, 16_000, 32_000] {
            let input = tone(rate, 1_000.);
            let output = convert(48_000, rate, &convert(rate, 48_000, &input));
            // The filters' delay, half of each: a whole number of samples.
            let delay = WIDTH / 2 + WIDTH / 2;
            let error = (rate / 10..rate * 4 / 10).map(|n| (output[n + delay] - input[n]).abs()).fold(0f32, f32::max);
            assert!(error < 0.005, "{rate}: off by {error}");
        }
    }

    /// What the lower rate can't hold goes away instead of folding back.
    #[test]
    fn nothing_folds_back() {
        let output = convert(48_000, 16_000, &tone(48_000, 11_000.));
        let loudest = output[2_000..].iter().fold(0f32, |most, sample| most.max(sample.abs()));
        assert!(loudest < 0.005, "{loudest} is left");
    }
}
