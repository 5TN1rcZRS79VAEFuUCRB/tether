//! Whether the microphone hears the speakers, with sound that's put together.

use tether_voice::{Echo, EchoFinder};

const RATE: usize = 48_000;
/// 10 ms, as calls hand it over.
const FRAME: usize = RATE / 100;

/// Syllables of nothing but breath, each a bit different. Another `seed` is
/// someone else.
fn talk(seconds: usize, mut seed: u32, loudness: f32) -> Vec<f32> {
    let mut random = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / (1 << 24) as f32
    };
    let mut sound = Vec::new();
    while sound.len() < seconds * RATE {
        let (long, loud) = (RATE / 10 + (random() * RATE as f32 * 0.2) as usize, 0.3 + 0.7 * random());
        sound.extend(
            (0..long).map(|n| {
                (n as f32 / long as f32 * std::f32::consts::PI).sin() * loud * loudness * (2. * random() - 1.)
            }),
        );
        sound.extend(std::iter::repeat_n(0., (random() * RATE as f32 * 0.2) as usize));
    }
    sound.truncate(seconds * RATE);
    sound
}

/// What comes out of the speakers again: later, quieter and off a wall too.
fn echo(played: &[f32], seconds_later: f32, loudness: f32) -> Vec<f32> {
    let later = (seconds_later * RATE as f32) as usize;
    let at = |n: usize, later: usize| n.checked_sub(later).map_or(0., |n| played[n]);
    (0..played.len()).map(|n| (at(n, later) + 0.5 * at(n, later + 700)) * loudness).collect()
}

fn mix(a: &[f32], b: &[f32]) -> Vec<f32> {
    a.iter().zip(b).map(|(a, b)| a + b).collect()
}

/// What it makes of it, and after how many seconds each time.
fn listen(finder: &mut EchoFinder, played: &[f32], heard: &[f32]) -> Vec<(f32, Echo)> {
    let mut found = Vec::new();
    let mut last = finder.echo();
    let frames = played.as_chunks::<FRAME>().0.iter().zip(heard.as_chunks::<FRAME>().0);
    for (n, (played, heard)) in frames.enumerate() {
        finder.played(played, RATE as u32);
        let echo = finder.heard(heard, RATE as u32);
        if echo != last {
            last = echo;
            found.push(((n + 1) as f32 / 100., echo));
        }
    }
    found
}

#[test]
fn two_people_talking_are_no_echo() {
    let mut finder = EchoFinder::new(Echo::Unknown);
    let found = listen(&mut finder, &talk(20, 1, 0.3), &talk(20, 2, 0.3));
    assert!(matches!(found[..], [(after, Echo::None)] if after < 5.), "{found:?}");
}

#[test]
fn the_speakers_are_heard_under_a_voice() {
    // Loud ones right away, faint ones a bit later.
    for (later, loudness, within) in [(0.03, 0.5, 2.), (0.12, 0.1, 4.), (0.45, 0.1, 4.)] {
        let played = talk(12, 1, 0.3);
        let heard = mix(&talk(12, 2, 0.3), &echo(&played, later, loudness));
        for start in [Echo::Unknown, Echo::None] {
            let found = listen(&mut EchoFinder::new(start), &played, &heard);
            assert!(
                matches!(found[..], [.., (after, Echo::Heard)] if after < within),
                "{later} s, {loudness}: {found:?}"
            );
        }
    }
}

#[test]
fn it_follows_headphones_going_in_and_out() {
    let (played, voice) = (talk(50, 1, 0.3), talk(50, 2, 0.3));
    let heard = mix(&voice, &echo(&played, 0.08, 0.2));
    let cut = 15 * RATE;
    let mut finder = EchoFinder::new(Echo::Unknown);
    let found = listen(&mut finder, &played[..cut], &heard[..cut]);
    assert!(matches!(found[..], [(_, Echo::Heard)]), "{found:?}");
    // In: only after a while, as a pause isn't the end of it.
    let found = listen(&mut finder, &played[cut..2 * cut + 10 * RATE], &voice[cut..2 * cut + 10 * RATE]);
    assert!(matches!(found[..], [(after, Echo::None)] if (8. ..25.).contains(&after)), "{found:?}");
    let found = listen(&mut finder, &played[2 * cut + 10 * RATE..], &heard[2 * cut + 10 * RATE..]);
    assert!(matches!(found[..], [(after, Echo::Heard)] if after < 5.), "{found:?}");
}

#[test]
fn silence_says_nothing() {
    let quiet = vec![0.; 20 * RATE];
    for start in [Echo::Unknown, Echo::None, Echo::Heard] {
        assert_eq!(listen(&mut EchoFinder::new(start), &quiet, &talk(20, 2, 0.3)), []);
    }
    // But a microphone that's off hears no speakers.
    let mut finder = EchoFinder::new(Echo::Unknown);
    listen(&mut finder, &talk(20, 1, 0.3), &quiet);
    assert_eq!(finder.echo(), Echo::None);
}

/// A headset over Bluetooth records at another rate than the speakers play.
#[test]
fn rates_can_differ() {
    let played = talk(8, 1, 0.3);
    let heard = mix(&talk(8, 2, 0.3), &echo(&played, 0.2, 0.3));
    // The average of each three: good enough a way down to 16 kHz here.
    let heard: Vec<f32> = heard.as_chunks::<3>().0.iter().map(|three| three.iter().sum::<f32>() / 3.).collect();
    let mut finder = EchoFinder::new(Echo::None);
    for (played, heard) in played.as_chunks::<FRAME>().0.iter().zip(heard.as_chunks::<160>().0) {
        finder.played(played, 48_000);
        finder.heard(heard, 16_000);
    }
    assert_eq!(finder.echo(), Echo::Heard);
}
