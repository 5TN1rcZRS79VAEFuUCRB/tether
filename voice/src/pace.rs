//! Whether this device is fast enough for the model.

use std::time::Duration;

/// A second of 10 ms frames: how long it's judged over.
const JUDGED: u32 = 100;
/// Slower than this on average, and a frame leaves too little time for the
/// rest of a call. Given up on only after so many seconds of that in a row:
/// one can be anything, like a game that loads or the call itself starting.
const SLOW: Duration = Duration::from_millis(5);
const PATIENCE: u32 = 4;
/// Slower than this, and the voice breaks up. Given up on after one second.
const TOO_SLOW: Duration = Duration::from_millis(9);
/// For how long, at first. Then it's tried again, as whatever kept the device
/// busy may be over, and each time that's in vain the wait is four times as
/// long.
const REST: u32 = 30 * JUDGED;

/// What to do with the next frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    Go,
    /// Go, but it's been a while: what's still in the model is old.
    Afresh,
    Rest,
}

pub struct Pace {
    spent: Duration,
    frames: u32,
    /// Slow seconds in a row.
    slow: u32,
    /// Frames until the next try.
    left: u32,
    /// How many there will be the next time.
    rest: u32,
}

impl Pace {
    pub fn new() -> Self {
        Self { spent: Duration::ZERO, frames: 0, slow: 0, left: 0, rest: REST }
    }

    pub fn next(&mut self) -> Next {
        match self.left {
            0 => Next::Go,
            1 => {
                self.left = 0;
                Next::Afresh
            }
            _ => {
                self.left -= 1;
                Next::Rest
            }
        }
    }

    /// How long a frame took. Whether that was the last of a second.
    pub fn took(&mut self, time: Duration) -> bool {
        self.spent += time;
        self.frames += 1;
        if self.frames < JUDGED {
            return false;
        }
        let average = self.spent / JUDGED;
        (self.spent, self.frames) = (Duration::ZERO, 0);
        self.slow = if average > SLOW { self.slow + 1 } else { 0 };
        if average > TOO_SLOW || self.slow == PATIENCE {
            self.give_up();
        }
        true
    }

    pub fn give_up(&mut self) {
        (self.spent, self.frames, self.slow) = (Duration::ZERO, 0, 0);
        self.left = self.rest;
        self.rest = self.rest.saturating_mul(4);
    }

    pub fn resting(&self) -> bool {
        self.left > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// So many seconds of frames that take that long each. How many it did.
    fn run(pace: &mut Pace, seconds: u32, millis: u64) -> u32 {
        (0..seconds * JUDGED)
            .filter(|_| {
                let go = pace.next() != Next::Rest;
                if go {
                    pace.took(Duration::from_millis(millis));
                }
                go
            })
            .count() as u32
    }

    #[test]
    fn a_slow_moment_is_put_up_with() {
        let mut pace = Pace::new();
        for _ in 0..20 {
            assert_eq!(run(&mut pace, 3, 7), 300);
            assert_eq!(run(&mut pace, 1, 1), 100);
        }
        assert!(!pace.resting());
    }

    #[test]
    fn a_busy_device_gets_another_chance() {
        let mut pace = Pace::new();
        // Slow, but it keeps up: that's put up with for four seconds.
        assert_eq!(run(&mut pace, 20, 7), 400);
        assert!(pace.resting());
        // 30 s after that it's not busy anymore.
        assert_eq!(run(&mut pace, 14, 1), 1);
        assert!(!pace.resting());
        assert_eq!(run(&mut pace, 60, 1), 6_000);
    }

    #[test]
    fn a_slow_device_is_left_alone_for_longer_and_longer() {
        let mut pace = Pace::new();
        let hour = run(&mut pace, 3_600, 20);
        assert!((300..=500).contains(&hour), "{hour} frames broke up");
    }

    #[test]
    fn what_is_in_the_model_after_a_rest_is_old() {
        let mut pace = Pace::new();
        assert_eq!(pace.next(), Next::Go);
        pace.give_up();
        let next = (0..REST).map(|_| pace.next()).collect::<Vec<_>>();
        assert!(next[..next.len() - 1].iter().all(|next| *next == Next::Rest));
        assert_eq!(next.last(), Some(&Next::Afresh));
        assert_eq!(pace.next(), Next::Go);
    }
}
