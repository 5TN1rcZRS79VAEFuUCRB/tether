//! Whether this device is fast enough for the model.

use std::time::Duration;

/// A second of 10 ms frames: how long it's judged over.
const JUDGED: u32 = 100;
/// Slower than this on average, and a frame leaves too little time for the
/// rest of a call. Given up on only after so many seconds of that in a row:
/// one can be anything, like a game that loads or the call itself starting.
pub const SLOW: Duration = Duration::from_millis(5);
const PATIENCE: u32 = 4;
/// A frame is 10 ms, and more is done to it than this. Whatever takes longer
/// leaves the voice behind, and it breaks up as soon as it's this far behind.
const FRAME: Duration = Duration::from_millis(8);
const BEHIND: Duration = Duration::from_millis(60);
/// No frame counts for more. One that took this long had to wait for
/// something else, which happens to the fastest device.
const MOST: Duration = Duration::from_millis(25);
/// How many frames until it's tried again, as whatever kept the device busy
/// may be over. When that's in vain too, it stays as it is: a voice that keeps
/// changing how it sounds is worse than some noise.
const REST: u32 = 30 * JUDGED;

pub struct Pace {
    spent: Duration,
    frames: u32,
    /// Slow seconds in a row.
    slow: u32,
    behind: Duration,
    /// How often it was given up on.
    given_up: u32,
    /// Frames since then.
    rested: u32,
}

impl Pace {
    pub fn new() -> Self {
        Self { spent: Duration::ZERO, frames: 0, slow: 0, behind: Duration::ZERO, given_up: 0, rested: 0 }
    }

    /// How long a frame took. False when that was one too many.
    pub fn took(&mut self, time: Duration) -> bool {
        self.behind = (self.behind + time.min(MOST)).saturating_sub(FRAME);
        self.spent += time;
        self.frames += 1;
        if self.frames == JUDGED {
            self.slow = if self.spent / JUDGED > SLOW { self.slow + 1 } else { 0 };
            (self.spent, self.frames) = (Duration::ZERO, 0);
        }
        let keeps_up = self.behind < BEHIND && self.slow < PATIENCE;
        if !keeps_up {
            self.give_up();
        }
        keeps_up
    }

    pub fn give_up(&mut self) {
        *self = Self { given_up: self.given_up + 1, ..Self::new() };
    }

    #[cfg(test)]
    pub fn behind(&self) -> bool {
        self.given_up > 1
    }

    /// A frame went by without it. Whether it's time to try again.
    pub fn rest(&mut self) -> bool {
        self.rested += 1;
        self.given_up < 2 && self.rested == REST
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many frames that take so long it does, of so many seconds.
    fn run(pace: &mut Pace, seconds: u32, millis: u64) -> u32 {
        let frames = seconds * JUDGED;
        (0..frames).find(|_| !pace.took(Duration::from_millis(millis))).map_or(frames, |last| last + 1)
    }

    #[test]
    fn a_slow_moment_is_put_up_with() {
        let mut pace = Pace::new();
        for _ in 0..20 {
            assert_eq!(run(&mut pace, 3, 7), 300);
            assert_eq!(run(&mut pace, 1, 1), 100);
            // Something else had the processor.
            assert!(pace.took(Duration::from_millis(200)));
        }
    }

    #[test]
    fn it_gives_way_before_the_voice_breaks_up() {
        // Slow, but it keeps up.
        assert_eq!(run(&mut Pace::new(), 20, 7), 400);
        assert_eq!(run(&mut Pace::new(), 20, 12), 15);
        assert_eq!(run(&mut Pace::new(), 20, 30), 4);
    }

    #[test]
    fn it_gets_one_more_chance() {
        let mut pace = Pace::new();
        run(&mut pace, 1, 20);
        let tries = |pace: &mut Pace| (0..100 * REST).filter(|_| pace.rest()).collect::<Vec<_>>();
        assert_eq!(tries(&mut pace), [REST - 1]);
        run(&mut pace, 1, 20);
        assert_eq!(tries(&mut pace), []);
    }
}
