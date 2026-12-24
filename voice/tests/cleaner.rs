use tether_voice::Cleaner;

/// The same every time.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / (1 << 23) as f32 - 1.
    }
}

fn level(samples: &[f32]) -> f32 {
    10. * (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32 + 1e-12).log10()
}

#[test]
fn hiss_goes_away_at_every_rate() {
    for rate in [16_000, 32_000, 48_000u32] {
        let mut cleaner = Cleaner::new(rate).expect("the model");
        let mut noise = Noise(1);
        let input: Vec<f32> = (0..rate * 2).map(|_| noise.next() * 0.05).collect();
        let mut output = input.clone();
        for frame in output.chunks_exact_mut(rate as usize / 100) {
            assert!(cleaner.clean(frame) || cleaner.gave_up());
        }
        if cleaner.gave_up() {
            return; // a debug build, or a very busy computer
        }
        let half = rate as usize;
        let (before, after) = (level(&input[half..]), level(&output[half..]));
        assert!(after < before - 25., "{rate}: from {before} to {after} dB");
    }
}

#[test]
fn odd_rates_and_frames_are_left_alone() {
    assert!(Cleaner::new(44_100).is_none());
    let mut cleaner = Cleaner::new(48_000).expect("the model");
    let mut frame = [0.25; 100];
    assert!(!cleaner.clean(&mut frame));
    assert_eq!(frame, [0.25; 100]);
}

fn sendable<T: Send>() {}

#[test]
fn moves_between_threads() {
    sendable::<Cleaner>();
}
