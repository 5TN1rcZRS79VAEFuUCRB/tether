//! Voices small enough for a slow line.
//!
//! A voice goes out at 64 kbit/s, and as each packet carries the two before it
//! as well, it takes 210 kbit/s of the line. Where there's less, as on a mobile
//! plan that's used up or far from the next mast, it would come seconds late
//! and full of holes. At 24 kbit/s it takes half of that, and is hard to tell
//! from the whole one; at 16 it's a little rougher.
//!
//! A voice sends 50 packets a second, whether somebody talks or not. So how
//! many haven't come yet says how late it is, at once. The server's answers go
//! both ways: when they are late and the voices aren't, it's the way there
//! that's full. The others are asked for smaller voices when it's the way
//! here; one's own simply gets smaller when it's the way there.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use super::line::Look;

/// How big a voice is sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Voice {
    Least,
    Small,
    #[default]
    Whole,
}

impl Voice {
    const ALL: [Self; 3] = [Self::Least, Self::Small, Self::Whole];

    /// Bits a second for the sound itself, of a voice that has `whole` of them
    /// where there's room.
    pub fn bits(self, whole: u32) -> u32 {
        (f64::from(whole) * self.share()) as u32
    }

    fn share(self) -> f64 {
        match self {
            Self::Least => 1.0 / 4.0,
            Self::Small => 3.0 / 8.0,
            Self::Whole => 1.0,
        }
    }

    fn more(self) -> Self {
        if self == Self::Least { Self::Small } else { Self::Whole }
    }
}

/// What this end has sent so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sent {
    /// Of the own voice, and how many packets of it the server says it missed.
    pub bytes: u64,
    pub packets: u64,
    pub lost: i64,
    /// Of everything else.
    pub other_bytes: u64,
}

/// How much of a voice is in one packet, in milliseconds.
const PACKET: f64 = 20.0;

/// Bytes that go along with each packet whatever is in it (its address, what
/// it's encrypted with), the part of them that WebRTC doesn't count, and the
/// rest while somebody talks.
const AROUND: f64 = 100.0;
const NOT_COUNTED: f64 = 38.0;
const TALK: f64 = 420.0;

/// This much later than it could, in milliseconds, and the line is full; while
/// bigger voices are only being tried, this much is enough.
const LATE: f64 = 250.0;
const VERY_LATE: f64 = 450.0;
const A_LITTLE_LATE: f64 = 100.0;
/// The same for the share that gets lost, where little may wait.
const LOST: f64 = 0.12;
const SOME_LOST: f64 = 0.04;
/// For so many looks in a row, as many things take a moment longer at times.
const LOOKS: u32 = 2;

/// Less than this share of what's sent gets through in time: it's too much.
const ALL: f64 = 0.95;
/// Voices should leave some of what the line carries.
const FITS: f64 = 0.9;

/// How long all has to be well before bigger voices are tried: if there's room
/// for them as far as that's known, and if that has failed never, once or more
/// often in a row.
const FITS_AFTER: Duration = Duration::from_secs(5);
const AGAIN_AFTER: [Duration; 3] = [Duration::from_secs(40), Duration::from_secs(120), Duration::from_secs(300)];
/// They have to be too much for the line within this time, or they aren't.
const WORKED_AFTER: Duration = Duration::from_secs(20);

/// Once voices are smaller, what waited needs some time to come through. That's
/// over if it hasn't got any less for this long.
const DRAINS: Duration = Duration::from_millis(1500);

/// For how long it counts that smaller voices get lost just as often.
const NO_USE_FOR: Duration = Duration::from_secs(300);

/// Once there are no pictures any more, for how long what they've left on the
/// way may still be in the way.
const PICTURES_FOR: Duration = Duration::from_secs(3);

/// The server's answers count as the latest news for this long.
const NEWS_FOR: Duration = Duration::from_millis(700);

/// The least that something takes is forgotten after once or twice this long:
/// clocks drift apart.
const STRETCH: Duration = Duration::from_secs(60);

/// How long what one call has learnt counts for the next.
const KNOWN_FOR: Duration = Duration::from_secs(1800);

/// How late the server's answers are.
struct Answers {
    count: u64,
    at: Instant,
    /// The least they took in this stretch of time and in the one before.
    least: [f64; 2],
    stretch: Instant,
    late: f64,
    /// How long it was until the last two that came in time.
    every: [Duration; 2],
}

impl Answers {
    fn new(now: Instant) -> Self {
        let every = [Duration::from_secs(3); 2];
        Self { count: 0, at: now, least: [f64::INFINITY; 2], stretch: now, late: 0.0, every }
    }

    /// Whether there's a new one.
    fn look(&mut self, (count, took): (u64, f64), now: Instant) -> bool {
        if count == self.count {
            return false;
        }
        if now - self.stretch >= STRETCH {
            (self.least, self.stretch) = ([f64::INFINITY, self.least[0]], now);
        }
        self.least[0] = self.least[0].min(took);
        self.late = took - self.least[0].min(self.least[1]);
        if self.late < A_LITTLE_LATE {
            self.every = [now - self.at, self.every[0]];
        }
        (self.count, self.at) = (count, now);
        true
    }

    /// In milliseconds by now: the next one may be overdue.
    fn late(&self, now: Instant) -> f64 {
        let overdue = (now - self.at).saturating_sub(self.every[0].max(self.every[1]) * 5 / 4);
        self.late.max(overdue.as_secs_f64() * 1e3)
    }
}

/// How somebody's voice, or the sound of what they share, comes in.
struct Heard {
    /// What has been counted of it, and when, by WebRTC's clock.
    at: f64,
    bytes: u64,
    packets: u64,
    lost: i64,
    /// How much of it hasn't come yet, in milliseconds, but for something
    /// that's always the same: what it was when all was well.
    behind: f64,
    well: f64,
    /// How often in a row that has grown.
    grows: u32,
}

impl Heard {
    fn late(&self) -> f64 {
        self.behind - self.well
    }
}

/// What came or went from one look to the next.
#[derive(Clone, Copy, Default)]
struct Bit {
    seconds: f64,
    bits: f64,
    packets: f64,
    lost: f64,
    /// Packets that should have come.
    due: f64,
}

/// The last few looks, the newest first.
#[derive(Default)]
struct Lately([Bit; 8]);

/// So many of them say how much comes; and all of them how much got lost, as
/// the server tells that only once a second.
const JUST_NOW: usize = 3;

impl Lately {
    fn add(&mut self, bit: Bit) {
        self.0.rotate_right(1);
        self.0[0] = bit;
    }

    fn sum(&self, looks: usize, of: fn(&Bit) -> f64) -> f64 {
        self.0[..looks].iter().map(of).sum()
    }

    /// Bits a second.
    fn rate(&self) -> f64 {
        self.sum(JUST_NOW, |bit| bit.bits) / self.sum(JUST_NOW, |bit| bit.seconds).max(0.1)
    }

    /// The share that got lost, if that's so again and again: one hiccup loses
    /// as much as a full line does.
    fn lost(&self) -> f64 {
        let half = self.0.len() / 2;
        let often = [&self.0[..half], &self.0[half..]].iter().all(|bits| bits.iter().any(|bit| bit.lost > 0.0));
        let all = self.sum(self.0.len(), |bit| bit.packets + bit.lost);
        if often { self.sum(self.0.len(), |bit| bit.lost) / all.max(1.0) } else { 0.0 }
    }
}

/// How one way of the line does.
#[derive(Clone, Copy, Debug)]
struct Seen {
    /// In milliseconds.
    late: f64,
    /// The share that gets lost, and the share that gets through in time.
    lost: f64,
    through: f64,
    /// Bits a second that get through, and what it takes with the voices in
    /// each size, while they talk.
    carries: f64,
    takes: [f64; 3],
}

impl Seen {
    fn fits(&self, size: Voice, room: f64) -> bool {
        self.takes[size as usize] <= room * FITS
    }
}

impl std::fmt::Display for Seen {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (late, lost, carries) = (self.late, self.lost * 100.0, self.carries * 1e-3);
        write!(formatter, "{late:.0} ms late, {lost:.0} % lost, {carries:.0} kbit/s get through")
    }
}

/// The voices that go one way.
struct Way {
    size: Voice,
    /// How often in a row it was full.
    full: u32,
    /// Since when all has been well.
    well: Instant,
    /// They've just got smaller, and what waited still comes through.
    drains: Option<Drains>,
    /// When bigger ones were tried, until that has worked out, and how often
    /// in a row it hasn't.
    raised: Option<Instant>,
    failed: usize,
    /// What it carried when it was full.
    room: Option<f64>,
    /// So much gets lost whatever the size, and since when that's known.
    always_lost: Option<(f64, Instant)>,
}

/// How it was when voices got smaller.
struct Drains {
    lost: f64,
    /// The least that has waited since, in milliseconds, and since when.
    least: f64,
    since: Instant,
}

impl Way {
    fn new(known: Option<(Voice, Option<f64>)>, now: Instant) -> Self {
        let (size, room) = known.unwrap_or_default();
        Self { size, full: 0, well: now, drains: None, raised: None, failed: 0, room, always_lost: None }
    }

    /// Whether the size is another one from now on.
    fn look(&mut self, seen: &Seen, now: Instant) -> bool {
        self.always_lost.take_if(|(_, since)| now - *since >= NO_USE_FOR);
        if let Some(drains) = &mut self.drains {
            if seen.late < drains.least * 0.9 {
                (drains.least, drains.since) = (seen.late, now);
            }
            if seen.late >= A_LITTLE_LATE && now - drains.since < DRAINS || now - drains.since < DRAINS / 2 {
                self.well = now;
                return false;
            }
            if seen.lost >= SOME_LOST && seen.lost > drains.lost * 0.6 {
                self.always_lost = Some((seen.lost, now));
            }
            self.drains = None;
        }

        let lost = self.always_lost.map_or(seen.lost, |(always, _)| (seen.lost - always * 1.4).max(0.0));
        let trying = self.raised.is_some_and(|at| now - at < WORKED_AFTER);
        // If all of it gets through, but late, somebody else fills the line.
        let too_much = seen.through < ALL && seen.late >= if trying { A_LITTLE_LATE } else { LATE } || lost >= LOST;
        if seen.late >= A_LITTLE_LATE || lost >= SOME_LOST {
            self.well = now;
        }
        self.full = if too_much { self.full + 1 } else { 0 };
        let before = self.size;
        if self.full >= if trying { 1 } else { LOOKS } {
            self.smaller(seen, now);
        } else if !too_much {
            self.bigger(seen, now);
        }
        self.size != before
    }

    fn smaller(&mut self, seen: &Seen, now: Instant) {
        // Whatever it seemed to have room for.
        self.room = Some(seen.carries.min(seen.takes[self.size as usize] * 0.95));
        if self.size == Voice::Least {
            return;
        }
        if self.raised.take().is_some() {
            self.failed += 1;
        }
        // What waits comes through soonest with the least behind it.
        let soon = seen.late < VERY_LATE && seen.fits(Voice::Small, seen.carries);
        self.size = if self.size == Voice::Whole && soon { Voice::Small } else { Voice::Least };
        self.drains = Some(Drains { lost: seen.lost, least: seen.late, since: now });
        (self.full, self.well) = (0, now);
    }

    fn bigger(&mut self, seen: &Seen, now: Instant) {
        if self.raised.is_some_and(|at| now - at >= WORKED_AFTER) {
            (self.raised, self.failed) = (None, 0);
        }
        if self.size == Voice::Whole {
            return;
        }
        let next = self.size.more();
        let fits = self.room.is_some_and(|room| seen.fits(next, room));
        let wait = if fits { FITS_AFTER } else { AGAIN_AFTER[self.failed.min(AGAIN_AFTER.len() - 1)] };
        if now - self.well >= wait {
            self.size = next;
            self.well = now;
            self.raised = Some(now);
        }
    }

    /// For the next call.
    fn known(&self) -> (Voice, Option<f64>) {
        (self.size, self.room)
    }
}

/// What a call has learnt about the line.
#[derive(Clone, Copy, Debug)]
pub struct Known {
    at: Instant,
    here: (Voice, Option<f64>),
    there: (Voice, Option<f64>),
}

/// Looks after the voices, twice a second.
pub struct Voices {
    path: String,
    looked: Instant,
    answers: Answers,
    heard: HashMap<u32, Heard>,
    came: Lately,
    sent: Sent,
    went: Lately,
    /// How late the answers were at the last few looks, the newest first.
    waited: [f64; JUST_NOW + 1],
    /// When the last pictures came.
    pictures: Option<Instant>,
    here: Way,
    there: Way,
}

impl Voices {
    pub fn new(known: Option<Known>, now: Instant) -> Self {
        let known = known.filter(|known| now - known.at < KNOWN_FOR);
        Self {
            path: String::new(),
            looked: now,
            answers: Answers::new(now),
            heard: HashMap::new(),
            came: Lately::default(),
            sent: Sent::default(),
            went: Lately::default(),
            waited: [0.0; JUST_NOW + 1],
            pictures: None,
            here: Way::new(known.map(|known| known.here), now),
            there: Way::new(known.map(|known| known.there), now),
        }
    }

    /// What to ask the others for.
    pub fn theirs(&self) -> Voice {
        self.here.size
    }

    /// What there's room for on the way to them.
    pub fn mine(&self) -> Voice {
        self.there.size
    }

    pub fn known(&self, now: Instant) -> Known {
        Known { at: now, here: self.here.known(), there: self.there.known() }
    }

    /// `pictures`: some come, and give way before the voices do. Says what has
    /// changed, for the log.
    pub fn look(&mut self, look: &Look, pictures: bool, now: Instant) -> Vec<String> {
        let seconds = (now - self.looked).as_secs_f64();
        self.looked = now;
        if look.path != self.path {
            // Everything takes another time on another way.
            self.path.clone_from(&look.path);
            self.answers = Answers::new(now);
            self.heard.clear();
        }
        let answered = self.answers.look(look.answer, now);
        let answers = self.answers.late(now);
        let voices = self.come(look, seconds);
        if answered && answers < A_LITTLE_LATE {
            // Then so are the voices, whatever the count says: somebody was
            // muted, or their computer had to catch its breath.
            self.heard.values_mut().for_each(|voice| voice.well = voice.behind);
        }

        // One of them alone may have a slow line at the other end.
        let last = self.heard.values().min_by(|a, b| a.late().total_cmp(&b.late()));
        let late = last.map_or(0.0, |voice| {
            let news = now - self.answers.at < NEWS_FOR;
            let sure = if news { answers > voice.late() * 0.5 } else { voice.grows >= LOOKS };
            if sure { voice.late() } else { 0.0 }
        });

        let mut notes = Vec::new();
        if pictures {
            self.pictures = Some(now);
        }
        let alone = self.pictures.is_none_or(|at| now - at >= PICTURES_FOR);
        if let Some(takes) = voices.filter(|_| alone) {
            let due = self.came.sum(JUST_NOW, |bit| bit.due).max(1.0);
            let through = self.came.sum(JUST_NOW, |bit| bit.packets) / due;
            let seen = Seen { late, lost: self.came.lost(), through, carries: self.came.rate(), takes };
            if self.here.look(&seen, now) {
                notes.push(format!("asking for voices: {:?}, as they're {seen}", self.here.size));
            }
        }

        let rest = self.go(look.sent, seconds, answers);
        let takes = Voice::ALL.map(takes);
        // Pictures of one's own give way by themselves.
        if rest < takes[0] {
            let seconds = self.went.sum(JUST_NOW, |bit| bit.seconds).max(0.1);
            let grows = (self.waited[0] - self.waited[JUST_NOW]).max(0.0) * 1e-3;
            let lost = self.went.lost();
            let through = seconds / (seconds + grows) * (1.0 - lost);
            let carries = self.went.rate() * through;
            let seen = Seen { late: answers - late, lost, through, carries, takes };
            if self.there.look(&seen, now) {
                notes.push(format!("the own voice: {:?}, as the answers are {seen}", self.there.size));
            }
        }
        notes
    }

    /// Counts what the others' voices do, and says how much they take in each
    /// size, if any come.
    fn come(&mut self, look: &Look, seconds: f64) -> Option<[f64; 3]> {
        let mut bit = Bit { seconds, ..Bit::default() };
        let mut voices = 0.0;
        self.heard.retain(|number, _| look.streams.contains_key(number));
        for (number, stream) in look.streams.iter().filter(|(_, stream)| stream.sound) {
            let before = self.heard.get(number).filter(|voice| voice.packets <= stream.packets);
            let mut voice = Heard {
                at: stream.at,
                bytes: stream.bytes,
                packets: stream.packets,
                lost: stream.lost,
                behind: 0.0,
                well: 0.0,
                grows: 0,
            };
            if let Some(before) = before {
                let packets = (stream.packets - before.packets) as f64;
                let lost = (stream.lost - before.lost) as f64;
                let due = (stream.at - before.at) / PACKET;
                bit.packets += packets;
                bit.lost += lost.max(0.0);
                bit.bits += (stream.bytes.saturating_sub(before.bytes) as f64 + packets * NOT_COUNTED) * 8.0;
                (voice.behind, voice.well, voice.grows) = (before.behind, before.well, before.grows);
                // Nothing at all: it's muted, or the line is down.
                if packets > 0.0 {
                    bit.due += due;
                    let missing = due - packets - lost;
                    voice.behind += missing * PACKET;
                    // More has come than was missing.
                    voice.well = voice.well.min(voice.behind);
                    voice.grows = if missing > due * (1.0 - ALL) { voice.grows + 1 } else { 0 };
                    voices += 1.0;
                }
            }
            self.heard.insert(*number, voice);
        }
        self.came.add(bit);
        (voices > 0.0).then(|| Voice::ALL.map(|size| voices * takes(size)))
    }

    /// Counts what goes out, and says how much of it isn't the own voice, in
    /// bits a second.
    fn go(&mut self, sent: Sent, seconds: f64, waited: f64) -> f64 {
        let before = std::mem::replace(&mut self.sent, sent);
        let packets = sent.packets.saturating_sub(before.packets) as f64;
        let bytes = sent.bytes.saturating_sub(before.bytes) as f64;
        let lost = (sent.lost - before.lost).max(0) as f64;
        let bits = (bytes + packets * NOT_COUNTED) * 8.0;
        self.went.add(Bit { seconds, bits, packets: (packets - lost).max(0.0), lost, due: packets });
        self.waited.rotate_right(1);
        self.waited[0] = waited;
        sent.other_bytes.saturating_sub(before.other_bytes) as f64 * 8.0 / seconds.max(0.1)
    }
}

/// Bits a second of the line that somebody's voice takes while they talk.
fn takes(size: Voice) -> f64 {
    8.0 * 1e3 / PACKET * (AROUND + TALK * size.share())
}

/// What's said to the others in a call about it: how many kbit/s of sound
/// somebody has room for from each of them.
#[derive(Serialize, Deserialize)]
struct Ask {
    voice: u32,
}

/// LiveKit's data packets with this are for [`Asks::heard`].
pub const TOPIC: &str = "tether.voice";

/// Said again this often while it's needed: somebody may have come later, or
/// lost their connection. And forgotten if it isn't said any more.
const SAY_EVERY: Duration = Duration::from_secs(10);
const HEARD_FOR: Duration = Duration::from_secs(35);

/// What everyone in the call asks the others for.
#[derive(Default)]
pub struct Asks {
    heard: HashMap<String, (Voice, Instant)>,
    said: Voice,
    /// When, and to whom.
    last: Option<(Instant, Vec<String>)>,
}

impl Asks {
    /// Someone has said what they've room for.
    pub fn heard(&mut self, from: &str, message: &[u8], now: Instant) {
        let Ok(Ask { voice }) = serde_json::from_slice(message) else { return };
        let size = Voice::ALL.into_iter().rev().find(|size| size.bits(64) <= voice).unwrap_or(Voice::Least);
        self.heard.insert(from.to_owned(), (size, now));
    }

    /// How big the own voice may be for all of them, if there's room for `mine`
    /// on the way there. Only between two does one slow line make a voice as
    /// small as it gets: more people would wonder why everyone sounds dull.
    pub fn size(&mut self, mine: Voice, others: &[String], now: Instant) -> Voice {
        self.heard.retain(|who, (_, at)| others.contains(who) && now - *at < HEARD_FOR);
        let theirs = self.heard.values().map(|(size, _)| *size).min().unwrap_or_default();
        mine.min(if others.len() > 1 { theirs.max(Voice::Small) } else { theirs })
    }

    /// What to say to everybody now, if anything, when voices of this size are
    /// wanted.
    pub fn say(&mut self, wanted: Voice, others: &[String], now: Instant) -> Option<Vec<u8>> {
        if others.is_empty() {
            return None;
        }
        let again = self.last.as_ref().is_none_or(|(at, to)| {
            now - *at >= SAY_EVERY || others.iter().any(|other| !to.contains(other))
        });
        if wanted == self.said && (wanted == Voice::Whole || !again) {
            return None;
        }
        (self.said, self.last) = (wanted, Some((now, others.to_vec())));
        serde_json::to_vec(&Ask { voice: wanted.bits(64) }).ok()
    }
}
