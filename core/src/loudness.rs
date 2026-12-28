//! A voice message is drawn as a line that swings as far as somebody talked
//! loudly. Whoever records it measures that, and it goes along with the
//! message, so that the others see it before they've fetched any of it.

/// So many go along with a message at most: as wide as the line is drawn, it
/// doesn't turn more often.
const MOST: usize = 64;
/// How much quieter than its loudest parts a recording is where the line is
/// straight, in decibels: as its own quiet parts are, within these.
const REACH: (f32, f32) = (14.0, 32.0);
/// What's never loud, whatever the rest is like: a silent room.
const QUIET: f32 = -46.0;
/// Where nobody talks, it still swings this much, of 1.
const LEAST: f32 = 0.05;

/// How loud a recording is from its start to its end, each of 255. All
/// `moments` it's made from are equally long; they're amplitudes, of 1.
pub(crate) fn outline(moments: &[f32]) -> Vec<u8> {
    let (all, count) = (moments.len(), moments.len().min(MOST));
    if count == 0 {
        return Vec::new();
    }
    let loud: Vec<f32> = (0..count)
        .map(|at| {
            let part = &moments[at * all / count..(at + 1) * all / count];
            let power = part.iter().map(|moment| moment * moment).sum::<f32>() / part.len() as f32;
            (10.0 * power.log10()).max(-100.0)
        })
        .collect();
    let mut sorted = loud.clone();
    sorted.sort_by(f32::total_cmp);
    // Not the very loudest: that may be the button that was pressed.
    let top = sorted[(count - 1) * 97 / 100];
    let reach = (top - sorted[(count - 1) / 10]).clamp(REACH.0, REACH.1);
    let top = top.max(QUIET);
    loud.iter().map(|loud| ((1.0 + (loud - top) / reach).clamp(0.0, 1.0) * 255.0).round() as u8).collect()
}

/// How far the line is from its middle where it turns, up to 1 and down to -1,
/// with this many `pieces` of the same length between its turns. It begins and
/// ends in the middle. With messages from older apps nobody knows how loud they
/// are: the line swings a little all the way.
pub fn swings(loudness: &[u8], pieces: usize) -> Vec<f32> {
    let pieces = pieces.max(2);
    (0..=pieces)
        .map(|turn| {
            let far = if loudness.is_empty() {
                // Every third swing is a big one.
                0.36 + 0.14 * (turn as f32 * std::f32::consts::FRAC_PI_3).cos()
            } else {
                let from = (turn as f32 - 0.5) / pieces as f32;
                mean(loudness, from, from + 1.0 / pieces as f32).max(LEAST)
            };
            let end = (turn.min(pieces - turn) as f32 / 2.0).min(1.0);
            if turn % 2 == 0 { far * end } else { -far * end }
        })
        .collect()
}

/// How loud it is between two places, all of it being 1 long.
fn mean(loudness: &[u8], from: f32, to: f32) -> f32 {
    let count = loudness.len() as f32;
    let (from, to) = (from.max(0.0) * count, to.min(1.0) * count);
    let sum = |(at, loud): (usize, &u8)| {
        let here = to.min(at as f32 + 1.0) - from.max(at as f32);
        here.max(0.0) * f32::from(*loud) / 255.0
    };
    loudness.iter().enumerate().map(sum).sum::<f32>() / (to - from)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// So many moments of a voice, a pause or a room.
    fn moments(parts: &[(usize, f32)]) -> Vec<f32> {
        parts.iter().flat_map(|(count, loud)| std::iter::repeat_n(*loud, *count)).collect()
    }

    #[test]
    fn loud_and_quiet_parts() {
        let line = outline(&moments(&[(160, 0.2), (160, 0.002), (320, 0.1)]));
        assert_eq!(line.len(), 64);
        assert_eq!(line[..16], [255; 16]);
        assert_eq!(line[16..32], [0; 16]);
        // Half as loud: 6 of 32 decibels less.
        assert_eq!(line[32..], [207; 32]);
    }

    #[test]
    fn what_hardly_changes_is_no_pause() {
        // 2 decibels up and down.
        let line = outline(&moments(&[(32, 0.2), (32, 0.16)]));
        assert_eq!((line[0], line[63]), (255, 220));
    }

    #[test]
    fn half_the_time_is_half_the_power() {
        // Two moments in each, of which one's silent: as loud as the others all the time.
        let on_and_off = [0.2, 0.0].repeat(32);
        let line = outline(&[on_and_off, vec![0.2 * std::f32::consts::FRAC_1_SQRT_2; 64]].concat());
        assert!(line.iter().all(|loud| *loud >= 254), "{line:?}");
    }

    #[test]
    fn a_quiet_microphone_is_no_different() {
        let loud = moments(&[(100, 0.5), (30, 0.01), (70, 0.2)]);
        let quiet: Vec<f32> = loud.iter().map(|moment| moment / 25.0).collect();
        assert_eq!(outline(&loud), outline(&quiet));
    }

    #[test]
    fn pauses_show_in_a_noisy_room() {
        // The noise is only 15 decibels quieter than the voice.
        let line = outline(&moments(&[(300, 0.2), (100, 0.2 * 0.178), (240, 0.2)]));
        assert_eq!((line[0], line[35]), (255, 0));
    }

    #[test]
    fn one_knock_doesnt_flatten_the_rest() {
        let line = outline(&moments(&[(1, 1.0), (63, 0.05)]));
        assert_eq!(line, [255; 64]);
        // Where there's nothing else at all, it's still there.
        assert_eq!(outline(&moments(&[(63, 0.0), (1, 0.2)]))[62..], [0, 255]);
    }

    #[test]
    fn nobody_talks() {
        assert!(outline(&[]).is_empty());
        assert_eq!(outline(&[0.0; 200]), [0; 64]);
        // A silent room, and what no microphone should say.
        assert_eq!(outline(&[0.0007; 200]), [0; 64]);
        assert_eq!(outline(&[f32::NAN, f32::INFINITY, -0.2, 0.0]).len(), 4);
    }

    #[test]
    fn short_ones_have_fewer() {
        assert_eq!(outline(&[0.1, 0.1, 0.0001]), [255, 255, 0]);
    }

    #[test]
    fn the_line_follows() {
        // Loud, then a pause, then half as far.
        let loudness: Vec<u8> = [[255; 20], [0; 20], [128; 20]].concat();
        let line = swings(&loudness, 30);
        assert_eq!(line.len(), 31);
        assert_eq!((line[0], line[30]), (0.0, 0.0));
        assert_eq!((line[4], line[5]), (1.0, -1.0));
        assert_eq!((line[14], line[15]), (0.05, -0.05));
        assert!((line[24] - 0.502).abs() < 0.001 && (line[25] + 0.502).abs() < 0.001, "{line:?}");
        // The first and the last turn are small.
        assert_eq!((line[1], line[29]), (-0.5, -0.5 * 128.0 / 255.0));
    }

    #[test]
    fn the_same_from_both_ends() {
        let mut loudness: Vec<u8> = (0..64).map(|at| at * 4).collect();
        let there = swings(&loudness, 30);
        loudness.reverse();
        let back = swings(&loudness, 30);
        assert!(
            there.iter().zip(back.iter().rev()).all(|(one, other)| (one - other).abs() < 1e-5),
            "{there:?} {back:?}"
        );
    }

    #[test]
    fn nothing_is_left_out_of_a_short_line() {
        // One short word is seen however few turns there are.
        for pieces in 2..=64 {
            for word in 0..64 {
                let mut loudness = [0; 64];
                loudness[word] = 255;
                let all: f32 = (0..=pieces)
                    .map(|turn| {
                        let from = (turn as f32 - 0.5) / pieces as f32;
                        let to = from + 1.0 / pieces as f32;
                        mean(&loudness, from, to) * (to.min(1.0) - from.max(0.0))
                    })
                    .sum();
                assert!((all - 1.0 / 64.0).abs() < 1e-4, "{pieces} {word}: {all}");
            }
        }
    }

    #[test]
    fn older_messages_swing_a_little() {
        let line = swings(&[], 40);
        assert_eq!((line.len(), line[0], line[40]), (41, 0.0, 0.0));
        assert!(line[2..=38].iter().all(|far| (0.2..=0.51).contains(&far.abs())), "{line:?}");
        assert!(line[1..40].windows(2).all(|two| two[0] * two[1] < 0.0), "{line:?}");
        // However little room there is.
        assert_eq!(swings(&[], 0).len(), 3);
        assert_eq!(swings(&[255], 1), [0.0, -0.5, 0.0]);
    }
}
