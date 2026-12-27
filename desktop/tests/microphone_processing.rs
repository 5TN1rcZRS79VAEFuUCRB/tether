//! What calls do to the microphone's sound, without a microphone.

use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

use livekit::webrtc::native::{apm::AudioProcessingModule, microphone};
use tether_voice::Cleaner;

const RATE: usize = 48_000;

/// Something like a voice: a pitch that wanders with many overtones, in
/// syllables. Made with the same numbers every time.
fn voice(seconds: usize, loudness: f32) -> Vec<f32> {
    let mut phase = 0f32;
    (0..seconds * RATE)
        .map(|n| {
            let time = n as f32 / RATE as f32;
            phase += (140. + 25. * (time * 2.1).sin()) / RATE as f32;
            let sound: f32 = (1..40).map(|k| (phase * k as f32 * std::f32::consts::TAU).sin() / k as f32).sum();
            sound * (time * 4. * std::f32::consts::PI).sin().max(0.) * loudness
        })
        .collect()
}

fn hiss(seconds: usize, loudness: f32) -> Vec<f32> {
    let mut state = 1u32;
    (0..seconds * RATE)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((state >> 8) as f32 / (1 << 23) as f32 - 1.) * loudness
        })
        .collect()
}

fn tone(pitch: f32) -> Vec<f32> {
    (0..2 * RATE).map(|n| (n as f32 * pitch / RATE as f32 * std::f32::consts::TAU).sin() * 0.1).collect()
}

/// As in someone's first call.
fn process(sound: &[f32], noise: bool, gain: bool) -> Vec<f32> {
    microphone::set_gain(None);
    process_with(AudioProcessingModule::microphone(false, noise, gain, true), sound)
}

fn process_with(mut processing: AudioProcessingModule, sound: &[f32]) -> Vec<f32> {
    let mut samples: Vec<i16> = sound.iter().map(|sample| (sample * 32_768.) as i16).collect();
    processing.process_stream(&mut samples, RATE as i32, 1).unwrap();
    samples.iter().map(|sample| f32::from(*sample) / 32_768.).collect()
}

/// In dB, over the last second.
fn level(sound: &[f32]) -> f32 {
    let end = &sound[sound.len() - RATE..];
    10. * (end.iter().map(|sample| sample * sample).sum::<f32>() / end.len() as f32 + 1e-12).log10()
}

static CLEANER: Mutex<Option<Cleaner>> = Mutex::new(None);

fn clean(frame: &mut [f32], _rate: u32) -> bool {
    CLEANER.lock().unwrap().as_mut().is_some_and(|cleaner| cleaner.clean(frame))
}

static ECHO: AtomicBool = AtomicBool::new(true);

/// `voice` with its echo taken out, at that rate, while something plays, …
fn without_echo(voice: &[i16], rate: usize, there_is_one: bool) -> Vec<i16> {
    ECHO.store(there_is_one, Ordering::Relaxed);
    let mut processing = AudioProcessingModule::microphone(true, false, false, true);
    let mut out = voice.to_vec();
    for frame in out.chunks_exact_mut(rate / 100) {
        processing.process_reverse_stream(&mut vec![0; rate / 100], rate as i32, 1).unwrap();
        processing.process_stream(frame, rate as i32, 1).unwrap();
    }
    out
}

/// … and how many samples `a` comes after `b`.
fn later(a: &[i16], b: &[i16], rate: usize) -> isize {
    let (from, count, most) = (rate, rate / 2, rate as isize / 50);
    let like = |by: isize| {
        let a = &a[(from as isize + by) as usize..][..count];
        a.iter().zip(&b[from..]).map(|(a, b)| f64::from(*a) * f64::from(*b)).sum::<f64>()
    };
    (-most..=most).max_by(|a, b| like(*a).total_cmp(&like(*b))).unwrap()
}

/// Something else in each ear, with deep tones.
fn music() -> Vec<i16> {
    let (left, right) = (tone(440.), tone(660.));
    let deep = tone(30.);
    let both = left.iter().zip(&right).zip(&deep).flat_map(|((left, right), deep)| [left + deep, right - deep]);
    both.map(|sample| (sample * 32_768.) as i16).collect()
}

/// What comes through a virtual cable, 10 ms at a time.
fn through_a_cable(sound: &[i16], echo: bool) -> Vec<i16> {
    let mut processing = AudioProcessingModule::microphone(echo, false, false, false);
    let mut out = sound.to_vec();
    for frame in out.as_chunks_mut::<{ 2 * RATE / 100 }>().0 {
        processing.process_reverse_stream(&mut vec![0; RATE / 100], RATE as i32, 1).unwrap();
        processing.process_stream(frame, RATE as i32, 2).unwrap();
    }
    out
}

static SENT: Mutex<Vec<f32>> = Mutex::new(Vec::new());

/// One test: there's one cleaner for the whole process.
#[test]
fn a_voice_comes_out_loud_whole_and_without_noise() {
    // The highest sounds are still there: WebRTC's default cuts them off.
    let high = tone(18_000.);
    let kept = level(&process(&high, false, true)) - level(&high);
    assert!(kept > -6., "18 kHz changed by {kept} dB");

    // So are the deepest of a deep voice, also with the echo taken out. What's
    // below that is not.
    for echo in [false, true] {
        let changed = |pitch| {
            let sound = tone(pitch);
            level(&process_with(AudioProcessingModule::microphone(echo, false, false, true), &sound)) - level(&sound)
        };
        assert!(changed(85.).abs() < 1.5, "85 Hz changed by {} dB, echo {echo}", changed(85.));
        assert!(changed(12.) < -20., "12 Hz changed by {} dB, echo {echo}", changed(12.));
    }

    // Where there's no echo the voice is left as it is, and comes neither
    // sooner nor later than where there is one.
    microphone::set_echo_finder(|_, _| (), |_, _| ECHO.load(Ordering::Relaxed));
    for rate in [16_000, 32_000, 48_000] {
        let voice: Vec<i16> = hiss(2, 0.1).iter().take(2 * rate).map(|sample| (sample * 32_768.) as i16).collect();
        let (left, removed) = (without_echo(&voice, rate, false), without_echo(&voice, rate, true));
        assert_eq!(later(&removed, &left, rate), 0, "at {rate} Hz");
    }

    // What comes through a cable isn't touched, in neither ear. It waits 3 ms in
    // case it gets too loud, and may have to for what looks for an echo.
    let music = music();
    ECHO.store(false, Ordering::Relaxed);
    for (echo, late) in [(false, 144), (true, 144 + 431)] {
        let through = through_a_cable(&music, echo);
        assert!(through[2 * RATE / 10..] == music[2 * (RATE / 10 - late)..music.len() - 2 * late], "echo {echo}");
    }
    // An echo is taken out of it all the same.
    ECHO.store(true, Ordering::Relaxed);
    assert!(through_a_cable(&music, true).as_chunks().0.iter().all(|[left, right]| left == right));
    // From a microphone it's one voice, in both ears, and has no deep tones.
    let mut mixed = music.clone();
    AudioProcessingModule::microphone(false, false, false, true).process_stream(&mut mixed, RATE as i32, 2).unwrap();
    assert!(mixed.as_chunks().0.iter().all(|[left, right]| left == right));

    // Whoever wants to know how loud it is hears it as it's sent.
    microphone::set_listener(|frame, rate| {
        assert_eq!((frame.len(), rate), (RATE / 100, RATE as u32));
        SENT.lock().unwrap().extend(frame);
    });
    let heard = process(&hiss(1, 0.1), false, true);
    let far = SENT.lock().unwrap().drain(..).zip(&heard).map(|(told, heard)| (told - heard).abs()).fold(0., f32::max);
    assert!(far < 1e-4, "{far} apart");
    through_a_cable(&music, false);
    assert_eq!(SENT.lock().unwrap().len(), music.len() / 2);

    // A quiet microphone's voice becomes about as loud as a good one's.
    let (quiet, good) = (process(&voice(12, 0.01), false, true), process(&voice(12, 0.2), false, true));
    let apart = level(&good) - level(&quiet);
    assert!(apart.abs() < 10., "{apart} dB apart");
    assert!(level(&quiet) > -32., "{} dB", level(&quiet));

    // When somebody suddenly gets loud there's still room for what else plays,
    // where they're heard. Without the switch it's as loud as they made it.
    let shout: Vec<f32> = [voice(8, 0.1), voice(2, 0.6)].concat();
    let most = |sound: &[f32]| sound.iter().fold(0f32, |most, sample| most.max(sample.abs()));
    let (even, as_it_was) = (process(&shout, false, true), process(&shout, false, false));
    assert!((0.49..0.501).contains(&most(&even)), "up to {}", most(&even));
    assert!((most(&as_it_was) / most(&shout) - 1.).abs() < 0.1, "{} from {}", most(&as_it_was), most(&shout));

    // In the next call that's so from the start.
    let sound = voice(12, 0.002);
    let first = process(&sound, false, true);
    let found = microphone::gain().expect("it had 12 seconds to find out");
    assert!((level(&first) - level(&sound) - found).abs() < 1., "{found} dB");
    let next = process_with(AudioProcessingModule::microphone(false, false, true, true), &sound);
    let start = |sound: &[f32]| level(&sound[..RATE]);
    assert!(start(&next) > level(&first) - 5., "{} dB, later {} dB", start(&next), level(&first));
    assert!(start(&next) > start(&first) + 8., "{} dB, before {} dB", start(&next), start(&first));

    // With the switch off it's left as loud as it was.
    let change = level(&process(&voice(3, 0.05), false, false)) - level(&voice(3, 0.05));
    assert!(change.abs() < 1.5, "changed by {change} dB");

    // Noise goes: some without the cleaner, nearly all with it.
    let noise = hiss(4, 0.03);
    let without = level(&process(&noise, true, false)) - level(&noise);
    assert!(without < -8., "WebRTC's own: {without} dB");
    *CLEANER.lock().unwrap() = Some(Cleaner::new(RATE as u32).unwrap());
    microphone::set_cleaner(clean);
    let with = level(&process(&noise, true, false)) - level(&noise);
    assert!(with < -30., "ours: {with} dB");
    // As much of it with a microphone that has two channels, in both.
    let both: Vec<f32> = noise.iter().zip(&hiss(4, 0.03)[1..]).flat_map(|(left, right)| [*left, *right]).collect();
    let mut samples: Vec<i16> = both.iter().map(|sample| (sample * 32_768.) as i16).collect();
    samples.truncate(3 * 2 * RATE);
    AudioProcessingModule::microphone(true, true, false, true).process_stream(&mut samples, RATE as i32, 2).unwrap();
    for channel in 0..2 {
        let one: Vec<f32> =
            samples.iter().skip(channel).step_by(2).map(|sample| f32::from(*sample) / 32_768.).collect();
        let with = level(&one) - level(&noise);
        assert!(with < -30., "channel {channel}: {with} dB");
    }
    // And stays when that's wanted.
    let kept = level(&process(&noise, false, false)) - level(&noise);
    assert!(kept > -3., "switched off: {kept} dB");
}
