//! Notices when what someone sends can't be decrypted, so that the window can
//! say so.
//!
//! This WebRTC build doesn't tell, but it shows: packets keep coming, and
//! nothing of them can be heard or seen. On a slow connection that happens as
//! well, when too much of a picture gets lost, and is nothing to warn about.

use std::{
    collections::HashMap,
    hash::Hash,
    time::{Duration, Instant},
};

/// What has come so far of a track.
#[derive(Clone, Copy, Debug, Default)]
pub struct Arrived {
    pub packets: u64,
    pub lost: i64,
    /// The pictures, or the bits of sound, that were made of it.
    pub made: u64,
}

/// Quiet senders send almost nothing; only a steady stream says something: this
/// many packets in two seconds.
const STEADY: u64 = 20;

/// For this many looks in a row nothing is made of what comes, though no more
/// than one packet in this many gets lost.
const LOOKS: u32 = 3;
const HARDLY_LOST: u64 = 20;

/// What a track has shown counts for this long.
const LATELY: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Track {
    before: Option<Arrived>,
    nothing: u32,
    readable: Option<(bool, Instant)>,
}

/// Everything that one person sends: voice, camera, screen and its sound.
pub struct Readable<K> {
    tracks: HashMap<K, Track>,
    told: Option<bool>,
}

impl<K> Default for Readable<K> {
    fn default() -> Self {
        Self { tracks: HashMap::new(), told: None }
    }
}

impl<K: Eq + Hash> Readable<K> {
    /// Looks at a track, about every two seconds: whether what they send can be
    /// decrypted, if that's news.
    pub fn look(&mut self, track: K, arrived: Arrived, now: Instant) -> Option<bool> {
        let track = self.tracks.entry(track).or_default();
        let before = track.before.replace(arrived)?;
        let packets = arrived.packets.saturating_sub(before.packets);
        if packets >= STEADY {
            let lost = u64::try_from(arrived.lost - before.lost).unwrap_or(0);
            let made = arrived.made > before.made;
            track.nothing = if made || lost * HARDLY_LOST > packets { 0 } else { track.nothing + 1 };
            if made || track.nothing >= LOOKS {
                track.readable = Some((made, now));
            }
        }
        // It all has the same key: if some of it can be decrypted, that isn't
        // what's wrong with the rest.
        let lately = self.tracks.values().filter_map(|track| track.readable);
        let readable = lately.filter(|(_, at)| now - *at < LATELY).map(|(readable, _)| readable).max()?;
        (self.told.replace(readable) != Some(readable)).then_some(readable)
    }

    /// A track has ended. Whether nothing is left that can't be decrypted, if
    /// that's news.
    pub fn ended(&mut self, track: &K) -> bool {
        self.tracks.remove(track);
        let left = self.tracks.values().any(|track| track.readable.is_some_and(|(readable, _)| !readable));
        self.told.take_if(|readable| !*readable && !left).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Someone who's looked at every two seconds.
    struct Person {
        readable: Readable<&'static str>,
        start: Instant,
        looks: u32,
        voice: Arrived,
        screen: Arrived,
    }

    impl Person {
        fn new() -> Self {
            let (voice, screen) = Default::default();
            Self { readable: Readable::default(), start: Instant::now(), looks: 0, voice, screen }
        }

        /// What comes of their voice and screen: packets, how many get lost,
        /// and how much is made of it.
        fn look(&mut self, voice: (u64, i64, u64), screen: (u64, i64, u64)) -> Vec<bool> {
            self.looks += 1;
            let now = self.start + Duration::from_secs(2) * self.looks;
            let mut news = Vec::new();
            for (name, all, new) in [("voice", &mut self.voice, voice), ("screen", &mut self.screen, screen)] {
                all.packets += new.0;
                all.lost += new.1;
                all.made += new.2;
                news.extend(self.readable.look(name, *all, now));
            }
            news
        }

        fn looks(&mut self, looks: u32, voice: (u64, i64, u64), screen: (u64, i64, u64)) -> Vec<bool> {
            (0..looks).flat_map(|_| self.look(voice, screen)).collect()
        }
    }

    const NO_NEWS: [bool; 0] = [];
    const NOTHING: (u64, i64, u64) = (0, 0, 0);
    const VOICE: (u64, i64, u64) = (100, 0, 96_000);
    const SCREEN: (u64, i64, u64) = (1_000, 0, 60);

    #[test]
    fn another_key_shows_within_seconds_and_so_does_the_right_one() {
        let mut person = Person::new();
        assert_eq!(person.looks(5, VOICE, SCREEN), [true]);
        assert_eq!(person.looks(2, (100, 0, 0), (1_000, 0, 0)), NO_NEWS);
        assert_eq!(person.looks(5, (100, 0, 0), (1_000, 0, 0)), [false]);
        assert_eq!(person.looks(5, VOICE, SCREEN), [true]);
    }

    #[test]
    fn nothing_is_said_about_a_slow_connection() {
        let mut person = Person::new();
        assert_eq!(person.looks(5, VOICE, SCREEN), [true]);
        // Hardly a packet of the voice in time, and never a whole picture.
        assert_eq!(person.looks(50, (60, 40, 0), (100, 30, 0)), NO_NEWS);
        // Nothing gets lost, but a big picture takes long.
        assert_eq!(person.looks(50, VOICE, (30, 0, 0)), NO_NEWS);
        let mut muted = Person::new();
        assert_eq!(muted.looks(50, NOTHING, (100, 30, 0)), NO_NEWS);
    }

    #[test]
    fn a_muted_voice_says_nothing_about_a_screen_that_comes_later() {
        let mut person = Person::new();
        assert_eq!(person.looks(5, VOICE, NOTHING), [true]);
        assert_eq!(person.looks(5, NOTHING, NOTHING), NO_NEWS);
        assert_eq!(person.looks(5, NOTHING, (1_000, 0, 0)), [false]);
    }

    #[test]
    fn what_has_ended_is_nothing_to_warn_about() {
        let mut person = Person::new();
        assert_eq!(person.looks(5, NOTHING, (1_000, 0, 0)), [false]);
        assert!(!person.readable.ended(&"voice"));
        assert!(person.readable.ended(&"screen"));
        assert!(!person.readable.ended(&"screen"));
        assert_eq!(person.looks(5, VOICE, NOTHING), [true]);
    }

    #[test]
    fn a_track_that_is_asked_for_anew_starts_from_nothing() {
        let mut person = Person::new();
        assert_eq!(person.looks(5, NOTHING, SCREEN), [true]);
        person.screen = Arrived::default();
        assert_eq!(person.looks(5, NOTHING, SCREEN), NO_NEWS);
    }
}
