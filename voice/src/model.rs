//! The noise removal itself: sound in, the voice in it out, 30 ms later.
//!
//! How a sound becomes what the network hears, and how what it says becomes
//! a sound again, is from DeepFilterNet's own program by Hendrik Schröter.

mod learnt;
mod network;
mod product;

use std::sync::Arc;

use network::{BANDS, Heard, Memory, Network, Said, TAPS, TONES};
use realfft::num_complex::Complex32;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

/// 10 ms at 48 kHz.
pub const FRAME: usize = 480;
/// All the tones there are in it, 50 Hz apart.
const ALL_TONES: usize = FRAME + 1;
type Spectrum = [Complex32; ALL_TONES];

/// How much of what it has learnt about a sound's usual loudness stays from
/// one frame to the next: it takes a second or so.
const STAYS: f32 = 0.99;

/// After this many silent frames, a second of them, it does nothing.
const SILENT: u32 = 100;

pub struct Model {
    network: &'static Network,
    memory: Memory,
    /// The last frame, and what's still to come of the one put out before.
    before: [f32; FRAME],
    rest: [f32; FRAME],
    /// The last frames' tones, the newest last.
    spectra: [Spectrum; TAPS],
    /// How loud each band and each of the lower tones usually is.
    bands: [f32; BANDS],
    tones: [f32; TONES],
    /// For how many frames there has been nothing to hear.
    silent: u32,
    /// How many tones are in each band.
    widths: [usize; BANDS],
    window: [f32; FRAME * 2],
    forward: Arc<dyn RealToComplex<f32>>,
    back: Arc<dyn ComplexToReal<f32>>,
    /// Room for both of them to work in.
    sound: Vec<f32>,
    room: Vec<Complex32>,
}

impl Model {
    pub fn new() -> Self {
        let mut planner = RealFftPlanner::new();
        let (forward, back) = (planner.plan_fft_forward(FRAME * 2), planner.plan_fft_inverse(FRAME * 2));
        let evenly = |from: f32, to: f32, n: usize, of: usize| from + (to - from) / (of - 1) as f32 * n as f32;
        Self {
            network: Network::get(),
            memory: Memory::new(),
            before: [0.; _],
            rest: [0.; _],
            spectra: [[Complex32::ZERO; _]; _],
            bands: std::array::from_fn(|n| evenly(-60., -90., n, BANDS)),
            tones: std::array::from_fn(|n| evenly(0.001, 0.0001, n, TONES)),
            silent: 0,
            widths: widths(),
            window: std::array::from_fn(|n| {
                let sine = (std::f64::consts::FRAC_PI_2 * (n as f64 + 0.5) / FRAME as f64).sin();
                (std::f64::consts::FRAC_PI_2 * sine * sine).sin() as f32
            }),
            sound: vec![0.; FRAME * 2],
            room: vec![Complex32::ZERO; forward.get_scratch_len().max(back.get_scratch_len())],
            forward,
            back,
        }
    }

    pub fn process(&mut self, input: &[f32; FRAME], output: &mut [f32; FRAME]) {
        let power = input.iter().map(|sample| sample * sample).sum::<f32>() / FRAME as f32;
        // What isn't a number would stay in its memory for good.
        let input = if power.is_finite() { input } else { &[0.; FRAME] };
        self.silent = if power < 1e-7 { self.silent + 1 } else { 0 };
        if self.silent > SILENT {
            output.fill(0.);
            return;
        }
        self.listen(input);
        let heard = self.hear();
        let said = self.network.hear(&mut self.memory, &heard);
        self.speak(self.voice(&said), output);
    }

    /// What's voice of the tones of two frames ago: the network knows by now
    /// what came after them.
    fn voice(&self, said: &Said) -> Spectrum {
        let mut voice = self.spectra[TAPS - 3];
        let mut tones = &mut voice[..];
        for (gain, width) in said.gains.iter().zip(self.widths) {
            let (band, rest) = tones.split_at_mut(width);
            band.iter_mut().for_each(|tone| *tone *= gain);
            tones = rest;
        }
        // The lower ones are put together from those of all five.
        for (n, (tone, filter)) in voice.iter_mut().zip(&said.filters).enumerate() {
            let parts = self.spectra.iter().zip(filter);
            *tone = parts.map(|(tones, [real, imaginary])| tones[n] * Complex32::new(*real, *imaginary)).sum();
        }
        voice
    }

    /// The tones of this frame and the last one together.
    fn listen(&mut self, input: &[f32; FRAME]) {
        let sound = self.before.iter().chain(input).zip(&self.window);
        for (place, (sample, window)) in self.sound.iter_mut().zip(sound) {
            *place = sample * window;
        }
        self.before = *input;
        self.spectra.rotate_left(1);
        let tones = &mut self.spectra[TAPS - 1];
        self.forward.process_with_scratch(&mut self.sound, tones, &mut self.room).expect("as long as it wants");
        tones.iter_mut().for_each(|tone| *tone *= 1. / (FRAME * 2) as f32);
    }

    /// What's special about the newest frame.
    fn hear(&mut self) -> Heard {
        let spectrum = &self.spectra[TAPS - 1];
        let mut heard = Heard { bands: [0.; _], tones: [[0.; _]; _] };
        let mut tones = &spectrum[..];
        for ((heard, usual), width) in heard.bands.iter_mut().zip(&mut self.bands).zip(self.widths) {
            let (band, rest) = tones.split_at(width);
            let power = band.iter().map(Complex32::norm_sqr).sum::<f32>() / width as f32;
            let loud = 10. * (power + 1e-10).log10();
            *usual = loud * (1. - STAYS) + *usual * STAYS;
            *heard = (loud - *usual) / 40.;
            tones = rest;
        }
        let [reals, imaginaries] = &mut heard.tones;
        for (((tone, usual), real), imaginary) in spectrum.iter().zip(&mut self.tones).zip(reals).zip(imaginaries) {
            *usual = tone.norm() * (1. - STAYS) + *usual * STAYS;
            let tone = tone / usual.sqrt();
            (*real, *imaginary) = (tone.re, tone.im);
        }
        heard
    }

    /// Back to sound: half of it now, and the other half with the next one's first.
    fn speak(&mut self, mut tones: Spectrum, output: &mut [f32; FRAME]) {
        // A sound's lowest and highest have no imaginary part. It leaves them
        // out, and only says so.
        let _ = self.back.process_with_scratch(&mut tones, &mut self.sound, &mut self.room);
        for (sample, window) in self.sound.iter_mut().zip(&self.window) {
            *sample *= window;
        }
        let (now, later) = self.sound.split_at(FRAME);
        for (output, (now, rest)) in output.iter_mut().zip(now.iter().zip(&self.rest)) {
            *output = now + rest;
        }
        self.rest.copy_from_slice(later);
    }

    /// The sound that's still inside goes; what it has learnt about the noise stays.
    pub fn forget(&mut self) {
        self.before.fill(0.);
        self.rest.fill(0.);
        self.spectra.as_flattened_mut().fill(Complex32::ZERO);
    }
}

/// How many tones are in each band: as wide as an ear's (ERB), but at least two.
fn widths() -> [usize; BANDS] {
    const EAR: f32 = 9.265;
    let highest = EAR * (24_000f32 / (24.7 * EAR)).ln_1p();
    let (mut last, mut too_many) = (0, 0);
    let mut widths = std::array::from_fn(|n| {
        let frequency = 24.7 * EAR * (((n + 1) as f32 * (highest / BANDS as f32) / EAR).exp() - 1.);
        let end = (frequency / 50.).round() as i32;
        let width = end - last - too_many;
        last = end;
        // What a band has too many, the next ones have less.
        too_many = (2 - width).max(0);
        width.max(2) as usize
    });
    let others: usize = widths[..BANDS - 1].iter().sum();
    widths[BANDS - 1] = ALL_TONES - others;
    widths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tone_is_in_a_band() {
        let widths = widths();
        assert_eq!(widths.iter().sum::<usize>(), ALL_TONES);
        assert_eq!(widths[..9], [2; 9]);
        assert_eq!(widths[31], 67);
    }

    /// If nothing's taken away, the sound comes out as it went in.
    #[test]
    fn it_all_comes_30_ms_later() {
        let mut model = Model::new();
        let mut said = Said { gains: [1.; _], filters: [[[0.; _]; _]; _] };
        said.filters.iter_mut().for_each(|filter| filter[TAPS - 3][0] = 1.);
        let noise: Vec<f32> = (0..FRAME * 12).map(|n| (n as f32 * n as f32 * 0.01).sin()).collect();
        let mut outputs = Vec::new();
        for input in noise.as_chunks().0 {
            model.listen(input);
            let mut output = [0.; FRAME];
            model.speak(model.voice(&said), &mut output);
            outputs.extend(output);
        }
        for (n, (output, input)) in outputs[FRAME * 3..].iter().zip(&noise).enumerate() {
            assert!((output - input).abs() < 1e-5, "{n}: {output}, not {input}");
        }
    }

    #[test]
    fn each_band_gets_its_own_gain() {
        let mut model = Model::new();
        model.spectra[TAPS - 3].fill(Complex32::ONE);
        let said = Said { gains: std::array::from_fn(|band| band as f32), filters: [[[0.; _]; _]; _] };
        let voice = model.voice(&said).map(|tone| tone.re);
        // The lower tones go by their filters alone.
        assert_eq!(voice[..TONES], [0.; TONES]);
        assert_eq!((voice[413], voice[414], voice[480]), (30., 31., 31.));
    }

    #[test]
    fn what_is_no_number_leaves_nothing_behind() {
        let mut model = Model::new();
        let mut output = [0.; FRAME];
        for odd in [f32::NAN, f32::INFINITY, f32::MAX, 1e18] {
            model.process(&[odd; FRAME], &mut output);
            model.process(&std::array::from_fn(|n| (n as f32 * 0.1).sin()), &mut output);
            assert!(output.iter().all(|sample| sample.is_finite()));
        }
    }
}
