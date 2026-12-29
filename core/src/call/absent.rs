//! Who of a group isn't in its call, and who of them is being rung just now:
//! the same on computers and phones.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// How long it rings where somebody is wanted.
pub const RINGS_FOR: Duration = Duration::from_secs(45);
/// How long it's said that they aren't coming, before they can be rung again.
const SAID_FOR: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ringing {
    /// They can be rung.
    #[default]
    No,
    /// It's ringing where they are.
    Now,
    /// It did, and they turned it down.
    TurnedDown,
    /// It did, and nobody came.
    NoAnswer,
}

#[derive(Default, Debug)]
pub struct Absent {
    /// User ids, with when it began, or stopped as they turned it down.
    rung: HashMap<String, (Instant, bool)>,
}

impl Absent {
    /// Somebody in the call rings them. `false`: somebody else does already.
    pub fn ring(&mut self, user: &str, now: Instant) -> bool {
        if self.of(user, now) == Ringing::Now {
            return false;
        }
        self.rung.insert(user.to_owned(), (now, false));
        true
    }

    pub fn turned_down(&mut self, user: &str, now: Instant) {
        if self.of(user, now) == Ringing::Now {
            self.rung.insert(user.to_owned(), (now, true));
        }
    }

    /// They're there, or couldn't be rung.
    pub fn stop(&mut self, user: &str) {
        self.rung.remove(user);
    }

    pub fn of(&self, user: &str, now: Instant) -> Ringing {
        let Some((since, turned_down)) = self.rung.get(user) else { return Ringing::No };
        match (now.saturating_duration_since(*since), turned_down) {
            (passed, true) if passed < SAID_FOR => Ringing::TurnedDown,
            (passed, false) if passed < RINGS_FOR => Ringing::Now,
            (passed, false) if passed < RINGS_FOR + SAID_FOR => Ringing::NoAnswer,
            _ => Ringing::No,
        }
    }

    /// Whether anybody is being rung.
    pub fn rings(&self, now: Instant) -> bool {
        self.rung.keys().any(|user| self.of(user, now) == Ringing::Now)
    }

    /// When any of this will be different without anything happening.
    pub fn changes_in(&self, now: Instant) -> Option<Duration> {
        let ends = self.rung.values().flat_map(|(since, turned_down)| {
            let ends = if *turned_down { [SAID_FOR; 2] } else { [RINGS_FOR, RINGS_FOR + SAID_FOR] };
            ends.map(|end| *since + end)
        });
        ends.filter(|end| *end > now).min().map(|end| end - now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_rings_for_a_while() {
        let (mut absent, start) = (Absent::default(), Instant::now());
        let after = |seconds: u64| start + Duration::from_secs(seconds);
        assert_eq!((absent.of("mira", start), absent.changes_in(start)), (Ringing::No, None));
        assert!(absent.ring("mira", start));
        // Not twice at once, also when somebody else wants to.
        assert!(!absent.ring("mira", after(20)));
        assert_eq!(absent.of("jonas", after(20)), Ringing::No);
        assert_eq!(absent.changes_in(after(20)), Some(Duration::from_secs(25)));
        assert_eq!((absent.of("mira", after(44)), absent.rings(after(44))), (Ringing::Now, true));
        assert_eq!((absent.of("mira", after(45)), absent.rings(after(45))), (Ringing::NoAnswer, false));
        assert_eq!(absent.changes_in(after(45)), Some(Duration::from_secs(5)));
        assert_eq!((absent.of("mira", after(50)), absent.changes_in(after(50))), (Ringing::No, None));
        // Again, and they come.
        assert!(absent.ring("mira", after(60)));
        absent.stop("mira");
        assert_eq!((absent.of("mira", after(61)), absent.changes_in(after(61))), (Ringing::No, None));
    }

    #[test]
    fn whoever_turns_it_down_can_be_rung_again() {
        let (mut absent, start) = (Absent::default(), Instant::now());
        let after = |seconds: u64| start + Duration::from_secs(seconds);
        // It may be another device of theirs that had rung before.
        absent.turned_down("mira", start);
        assert_eq!(absent.of("mira", start), Ringing::No);
        absent.ring("mira", start);
        absent.ring("jonas", after(4));
        absent.turned_down("mira", after(6));
        assert_eq!(absent.of("mira", after(10)), Ringing::TurnedDown);
        assert_eq!(absent.changes_in(after(10)), Some(Duration::from_secs(1)));
        assert_eq!((absent.of("mira", after(11)), absent.of("jonas", after(11))), (Ringing::No, Ringing::Now));
        assert!(absent.ring("mira", after(12)));
    }
}
