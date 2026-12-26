//! Notices when someone's picture or sound has stopped although the connection
//! works, so that it's asked for anew.
//!
//! LiveKit's server (1.13) can let go of a shared screen for good: a packet
//! that only fills the line and overtakes another makes it take the video for
//! a different kind, and it waits forever for a picture it would recognise.
//! Tether keeps those packets apart since 0.2.56, but the one who shares may
//! have an older version. A new subscription starts afresh.

use std::time::{Duration, Instant};

/// How much has come so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Come {
    /// Of sound or pictures: packets that only fill the line don't count.
    pub bytes: u64,
    /// Pictures that could be shown; sound has none.
    pub pictures: Option<u32>,
    /// The server's answers to whether it's still there.
    pub answers: u64,
}

/// How long to wait before asking once more when that hasn't helped once,
/// twice, or more often. Someone may mean to send nothing.
const AGAIN_AFTER: [Duration; 3] = [Duration::from_secs(20), Duration::from_secs(60), Duration::from_secs(300)];

/// When something comes, but nothing that could be shown. On a slow line the
/// first picture takes a while.
const PICTURE_WITHIN: Duration = Duration::from_secs(15);

/// Computers ask the server twice a second whether it's still there. After this
/// long without an answer it's the connection that doesn't work.
pub const ANSWER_WITHIN: Duration = Duration::from_secs(3);

/// This many looks in a row with something new to show, and all is well again.
const WELL_AFTER: u32 = 3;

/// Looks after one track, about every two seconds.
pub struct Watch {
    /// How long nothing may come at all, and no answer.
    patience: Duration,
    answer_within: Duration,
    /// How often asking anew hasn't helped.
    tries: u32,
    come: Come,
    /// Whether anything has come since it was last asked for.
    came: bool,
    /// Looks in a row that found something new to show.
    well: u32,
    /// Since when nothing has come, and nothing to show.
    nothing: Instant,
    not_shown: Instant,
    /// The server's last answer, and since when they've come without a gap.
    answered: Instant,
    reachable: Instant,
}

impl Watch {
    /// `tries`: what [`Self::look`] said when it was last asked for, if it was.
    pub fn new(patience: Duration, answer_within: Duration, tries: u32, now: Instant) -> Self {
        Self {
            patience,
            answer_within,
            tries,
            come: Come::default(),
            came: false,
            well: 0,
            nothing: now,
            not_shown: now,
            answered: now,
            reachable: now,
        }
    }

    /// Nothing is meant to come just now.
    pub fn rest(&mut self, now: Instant) {
        (self.nothing, self.not_shown) = (now, now);
    }

    /// Whether to ask for it anew, and which try in a row that is.
    pub fn look(&mut self, come: Come, now: Instant) -> Option<u32> {
        let before = std::mem::replace(&mut self.come, come);
        let more = come.bytes != before.bytes;
        let shown = come.pictures.map_or(more, |pictures| pictures != before.pictures.unwrap_or_default());
        if more {
            self.came = true;
            self.nothing = now;
        }
        if shown {
            self.not_shown = now;
        }
        self.well = if shown { self.well + 1 } else { 0 };
        if self.well >= WELL_AFTER {
            self.tries = 0;
        }
        // While nothing gets through, asking would only make it longer. And
        // after a gap everything needs a moment to come back.
        if come.answers == before.answers {
            return None;
        }
        if now - self.answered > self.answer_within {
            self.reachable = now;
        }
        self.answered = now;
        let since = |stopped: Instant| now - stopped.max(self.reachable);

        let again = match self.tries {
            0 => Duration::ZERO,
            tries => AGAIN_AFTER[AGAIN_AFTER.len().min(tries as usize) - 1],
        };
        if since(self.not_shown) >= again.max(PICTURE_WITHIN).max(self.patience) {
            return Some(self.tries + 1);
        }
        // It did help, and has stopped again.
        if self.came && since(self.nothing) >= self.patience {
            return Some(1);
        }
        (since(self.nothing) >= again.max(self.patience)).then_some(self.tries + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A track, looked at every two seconds. The server answers twice a second.
    struct Track {
        watch: Watch,
        start: Instant,
        looks: u32,
        come: Come,
        answering: bool,
    }

    const COMPUTER: Duration = Duration::from_millis(3_500);
    const PHONE: Duration = Duration::from_secs(30);

    impl Track {
        fn new(patience: Duration, tries: u32) -> Self {
            let start = Instant::now();
            let watch = Watch::new(patience, ANSWER_WITHIN, tries, start);
            Self { watch, start, looks: 0, come: Come::default(), answering: true }
        }

        fn look(&mut self, bytes: u64, pictures: u32) -> Option<u32> {
            self.looks += 1;
            let now = Duration::from_secs(2) * self.looks;
            self.come.bytes += bytes;
            self.come.pictures = Some(self.come.pictures.unwrap_or_default() + pictures);
            if self.answering {
                self.come.answers = (now.as_millis() / 480) as u64;
            }
            self.watch.look(self.come, self.start + now)
        }

        /// How many seconds of nothing it takes to be stuck, and which try that is.
        fn stuck_after(&mut self, bytes: u64) -> Option<(u32, u32)> {
            (1..=300).find_map(|look| self.look(bytes, 0).map(|tries| (2 * look, tries)))
        }
    }

    #[test]
    fn a_screen_that_stops_for_good_is_asked_for_anew() {
        let mut track = Track::new(COMPUTER, 0);
        // A picture a second, while nothing moves.
        assert!((0..100).all(|_| track.look(900, 2).is_none()));
        let (seconds, tries) = track.stuck_after(0).unwrap();
        assert!((4..=6).contains(&seconds) && tries == 1, "{seconds} s, try {tries}");
    }

    #[test]
    fn it_is_asked_for_less_and_less_often_if_that_does_not_help() {
        let waits = [(1, 20), (2, 60), (3, 300), (9, 300)].map(|(tries, least)| {
            let (seconds, next) = Track::new(COMPUTER, tries).stuck_after(0).unwrap();
            assert_eq!(next, tries + 1);
            (least..=least + 2).contains(&seconds)
        });
        assert_eq!(waits, [true; 4]);
        // Pictures came for a moment, so it does help.
        let mut track = Track::new(COMPUTER, 3);
        assert_eq!(track.look(20_000, 1), None);
        let (seconds, tries) = track.stuck_after(0).unwrap();
        assert!((4..=6).contains(&seconds) && tries == 1, "{seconds} s, try {tries}");
    }

    #[test]
    fn a_lost_connection_is_not_what_that_is_for() {
        let mut track = Track::new(COMPUTER, 0);
        assert!((0..10).all(|_| track.look(100_000, 60).is_none()));
        track.answering = false;
        assert_eq!(track.stuck_after(0), None);
        // It's back, and the picture takes a moment longer.
        track.answering = true;
        assert_eq!(track.look(0, 0), None);
        assert_eq!(track.look(30_000, 1), None);
        assert!((0..10).all(|_| track.look(100_000, 60).is_none()));
        assert!(track.stuck_after(0).is_some());
    }

    #[test]
    fn nothing_is_missing_while_it_is_muted() {
        let mut track = Track::new(COMPUTER, 0);
        assert_eq!(track.look(100_000, 60), None);
        for _ in 0..100 {
            track.watch.rest(track.start + Duration::from_secs(2) * (track.looks + 1));
            assert_eq!(track.look(0, 0), None);
        }
        // The first look after it's turned on again.
        assert_eq!(track.look(0, 0), None);
    }

    #[test]
    fn pictures_that_cannot_be_shown_get_more_time() {
        let mut track = Track::new(COMPUTER, 0);
        let (seconds, tries) = track.stuck_after(10_000).unwrap();
        assert!((15..=18).contains(&seconds) && tries == 1, "{seconds} s, try {tries}");
        // It still doesn't help.
        let (seconds, tries) = Track::new(COMPUTER, 2).stuck_after(10_000).unwrap();
        assert!((60..=62).contains(&seconds) && tries == 3, "{seconds} s, try {tries}");
    }

    #[test]
    fn a_phone_with_a_still_screen_is_left_alone_for_longer() {
        let mut track = Track::new(PHONE, 0);
        assert_eq!(track.look(20_000, 5), None);
        let (seconds, _) = track.stuck_after(0).unwrap();
        assert!((30..=32).contains(&seconds), "{seconds} s");
        let (seconds, _) = Track::new(PHONE, 2).stuck_after(0).unwrap();
        assert!((60..=62).contains(&seconds), "{seconds} s");
    }

    #[test]
    fn sound_counts_by_what_comes_of_it() {
        let start = Instant::now();
        let mut watch = Watch::new(Duration::from_secs(6), ANSWER_WITHIN, 0, start);
        let mut look = |second: u64, bytes| {
            watch.look(Come { bytes, pictures: None, answers: second }, start + Duration::from_secs(second))
        };
        assert!((1..30).all(|turn| look(2 * turn, 1_000 * turn).is_none()));
        assert!((30..32).all(|turn| look(2 * turn, 29_000).is_none()));
        assert_eq!(look(64, 29_000), Some(1));
    }
}
