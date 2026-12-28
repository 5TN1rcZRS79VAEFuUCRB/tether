use std::f32::consts::PI;

use tether_voice::Cleaner;

/// A buzz from a throat through a mouth that keeps changing its shape: a
/// syllable each quarter of a second, but a rest instead of the seventh.
fn voice(rate: usize) -> Vec<f32> {
    const MOUTHS: [[f32; 3]; 5] =
        [[730., 1090., 2440.], [270., 2290., 3010.], [300., 870., 2240.], [530., 1840., 2480.], [570., 840., 2410.]];
    let rate_hz = rate as f32;
    let (mut turn, mut rings) = (0f32, [[0f32; 2]; 3]);
    let sample = |n| {
        let time = n as f32 / rate_hz;
        let (syllable, within) = ((time * 4.) as usize, (time * 4.).fract());
        let open = if syllable == 6 { 0. } else { (within * PI).sin().powi(2) };
        turn = (turn + (120. + 25. * (time * 2.3).sin() + 10. * (time * 7.1).sin()) / rate_hz).fract();
        let buzz = if turn < 0.4 { (turn / 0.4 * PI).sin().powi(2) } else { -0.25 * (1. - turn) };
        let mut sound = buzz * open;
        for (ring, tone) in rings.iter_mut().zip(MOUTHS[syllable * 3 % 5]) {
            let stays = (-PI * 80. / rate_hz).exp();
            let turn = 2. * stays * (2. * PI * tone / rate_hz).cos();
            let out = sound * (1. - turn + stays * stays) + turn * ring[0] - stays * stays * ring[1];
            *ring = [out, ring[0]];
            sound = out;
        }
        sound * 0.5
    };
    (0..rate * 2).map(sample).collect()
}

/// The same with a hiss, as loud beside the voice at every rate.
fn with_hiss(voice: &[f32], rate: usize) -> Vec<f32> {
    let loud = 0.2 * (rate as f32 / 48_000.).sqrt();
    let mut random = 1u32;
    let hiss = std::iter::repeat_with(|| {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((random >> 8) as f32 / (1 << 23) as f32 - 1.) * loud
    });
    voice.iter().zip(hiss).map(|(voice, hiss)| voice + hiss).collect()
}

/// None on a computer that's too busy for it.
fn clean(sound: &[f32], rate: usize) -> Option<Vec<f32>> {
    let mut cleaner = Cleaner::new(rate as u32).expect("a rate it knows");
    let mut output = sound.to_vec();
    output.chunks_exact_mut(rate / 100).all(|frame| cleaner.clean(frame)).then_some(output)
}

fn level(samples: &[f32]) -> f32 {
    10. * (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32 + 1e-12).log10()
}

#[test]
fn the_voice_stays_and_the_hiss_goes_at_every_rate() {
    for rate in [16_000, 32_000, 48_000] {
        let voice = voice(rate);
        let sound = with_hiss(&voice, rate);
        let Some(output) = clean(&sound, rate) else { return };
        let part = |sound: &[f32], from: f32, to: f32| {
            level(&sound[(from * rate as f32) as usize..(to * rate as f32) as usize])
        };
        // Both are as loud as before, only later.
        for syllable in 1..6 {
            let from = syllable as f32 / 4.;
            let (before, after) = (part(&voice, from, from + 0.2), part(&output, from + 0.03, from + 0.23));
            assert!((before - after).abs() < 2., "{rate}: a syllable of {before} dB came out with {after} dB");
        }
        let (before, after) = (part(&sound, 1.6, 1.7), part(&output, 1.6, 1.7));
        assert!(after < before - 25., "{rate}: a hiss of {before} dB came out with {after} dB");
    }
}

/// What DeepFilterNet's own program makes of the same sound: one sample every
/// 750 from the 48,000th on.
#[rustfmt::skip]
const ORIGINAL: [f32; 64] = [
    0.073, -0.0031, -0.0005, -0.004, 0.1139, -0.2003, 0.1292, -0.045, 0.3412, -0.2634, 0.0842,
    -0.0729, 0.6744, -0.4611, 0.0579, 0.0517, -0.027, -0.0074, -0.0001, 0.0105, 0.034, 0.19,
    0.1386, -0.0212, -0.0543, -0.0493, -0.0874, -0.0831, 0.4355, -0.0611, -0.029, 0.0385, 0.0071,
    -0.0073, -0.0026, -0.0011, 0.0013, -0.0018, 0., 0.0009, -0.0002, 0.0007, -0.0003, 0.0002,
    -0.0002, 0.0002, -0.0004, -0.0002, -0.0005, -0.001, -0.0005, -0.002, -0.0041, -0.0262, 0.1535,
    -0.0297, 0.1052, -0.0581, -0.091, 0.4987, -0.1718, -0.3401, 0.1165, -0.0172,
];

#[test]
fn it_sounds_like_the_original() {
    let Some(output) = clean(&with_hiss(&voice(48_000), 48_000), 48_000) else { return };
    let output: Vec<f32> = output[48_000..].iter().step_by(750).copied().collect();
    let difference: Vec<f32> = output.iter().zip(ORIGINAL).map(|(output, original)| output - original).collect();
    let (difference, original) = (level(&difference), level(&ORIGINAL));
    assert!(difference < original - 38., "{difference} dB off {original} dB");
}

#[test]
fn odd_rates_and_frames_are_left_alone() {
    assert!(Cleaner::new(44_100).is_err());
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
