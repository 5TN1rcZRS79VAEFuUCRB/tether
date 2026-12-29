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
        let overdue = (now - self.at).saturating_sub(self.every[0].max(self.every[1]) * 9 / 4);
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
    /// in a row it hasn't, for each size.
    raised: Option<Instant>,
    failed: [usize; 3],
    /// What it carried when it was full.
    room: Option<f64>,
}

/// How it was when voices got smaller.
struct Drains {
    /// The least that has waited since, in milliseconds, and since when.
    least: f64,
    since: Instant,
}

impl Way {
    fn new(known: Option<(Voice, Option<f64>)>, now: Instant) -> Self {
        let (size, room) = known.unwrap_or_default();
        Self { size, full: 0, well: now, drains: None, raised: None, failed: [0; 3], room }
    }

    /// Whether the size is another one from now on.
    fn look(&mut self, seen: &Seen, now: Instant) -> bool {
        if let Some(drains) = &mut self.drains {
            if seen.late < drains.least * 0.9 {
                (drains.least, drains.since) = (seen.late, now);
            }
            if seen.late >= A_LITTLE_LATE && now - drains.since < DRAINS || now - drains.since < DRAINS / 2 {
                self.well = now;
                return false;
            }
            self.drains = None;
        }

        let trying = self.raised.is_some_and(|at| now - at < WORKED_AFTER);
        // If all of it gets through, but late, somebody else fills the line.
        let late = seen.through < ALL && seen.late >= if trying { A_LITTLE_LATE } else { LATE };
        let too_much = late || seen.lost >= LOST;
        if seen.late >= A_LITTLE_LATE || seen.lost >= SOME_LOST {
            self.well = now;
        }
        self.full = if too_much { self.full + 1 } else { 0 };
        let before = self.size;
        if self.full >= if trying { 1 } else { LOOKS } {
            self.smaller(seen, late, now);
        } else if !too_much {
            self.bigger(seen, now);
        }
        self.size != before
    }

    fn smaller(&mut self, seen: &Seen, late: bool, now: Instant) {
        // Whatever it seemed to have room for.
        self.room = Some(seen.carries.min(seen.takes[self.size as usize] * 0.95));
        // What only gets lost may do so whatever the size.
        if self.size == Voice::Least || self.size == Voice::Small && !late {
            return;
        }
        let tried = self.raised.take().is_some();
        self.failed[self.size as usize] += usize::from(tried);
        // What waits comes through soonest with the least behind it, but the
        // size before was all right until just now.
        let soon = !late || seen.late < VERY_LATE && (tried || seen.fits(Voice::Small, seen.carries));
        self.size = if self.size == Voice::Whole && soon { Voice::Small } else { Voice::Least };
        // It gets later still for as long as what's just been sent has to wait.
        let since = now + Duration::from_secs_f64(seen.late / seen.through.max(0.3) * 1e-3);
        self.drains = Some(Drains { least: seen.late, since });
        (self.full, self.well) = (0, now);
    }

    fn bigger(&mut self, seen: &Seen, now: Instant) {
        if self.raised.is_some_and(|at| now - at >= WORKED_AFTER) {
            self.raised = None;
            self.failed[self.size as usize] = 0;
        }
        if self.size == Voice::Whole {
            return;
        }
        let next = self.size.more();
        let fits = self.room.is_some_and(|room| seen.fits(next, room));
        let wait = if fits { FITS_AFTER } else { AGAIN_AFTER[self.failed[next as usize].min(AGAIN_AFTER.len() - 1)] };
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
            let through = seconds / (seconds + grows);
            let carries = self.went.rate() * through * (1.0 - lost);
            let seen = Seen { late: (answers - late).max(0.0), lost, through, carries, takes };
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
        let again = self
            .last
            .as_ref()
            .is_none_or(|(at, to)| now - *at >= SAY_EVERY || others.iter().any(|other| !to.contains(other)));
        if wanted == self.said && (wanted == Voice::Whole || !again) {
            return None;
        }
        (self.said, self.last) = (wanted, Some((now, others.to_vec())));
        serde_json::to_vec(&Ask { voice: wanted.bits(64) }).ok()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;
    use crate::call::line::{LOOK_EVERY, Stream};

    /// Everything here happens in steps of a packet.
    const STEP: Duration = Duration::from_millis(PACKET as u64);

    /// What's on its way: how many bits, and when it set out. It's of the voice
    /// with this number, or the server's question and answer.
    struct Packet {
        bits: f64,
        voice: Option<usize>,
        at: Instant,
    }

    /// One way of the line.
    struct Road {
        /// Bits a second that it carries, and how many may wait before it.
        room: f64,
        queue: f64,
        /// Of so many packets, the last one gets lost anyway.
        loses: u32,
        packets: u32,
        waiting: VecDeque<Packet>,
        left: f64,
        /// How long everything takes that doesn't have to wait.
        takes: Duration,
        gone: VecDeque<(Instant, Packet)>,
    }

    impl Road {
        fn new(room: f64) -> Self {
            let (waiting, gone, takes) = (VecDeque::new(), VecDeque::new(), Duration::from_millis(20));
            Self { room, queue: 8e5, loses: u32::MAX, packets: 0, waiting, left: 0.0, takes, gone }
        }

        /// Whether it gets lost.
        fn send(&mut self, packet: Packet) -> bool {
            self.packets += 1;
            let waits: f64 = self.waiting.iter().map(|packet| packet.bits).sum();
            let lost = self.packets % self.loses == 0 || waits + packet.bits > self.queue;
            if !lost {
                self.waiting.push_back(packet);
            }
            lost
        }

        /// What has come through by now, one step later.
        fn step(&mut self, now: Instant) -> Vec<Packet> {
            self.left += self.room * STEP.as_secs_f64();
            while let Some(packet) = self.waiting.pop_front_if(|packet| packet.bits <= self.left) {
                self.left -= packet.bits;
                self.gone.push_back((now + self.takes, packet));
            }
            if self.waiting.is_empty() {
                self.left = 0.0;
            }
            std::iter::from_fn(|| self.gone.pop_front_if(|(there, _)| *there <= now))
                .map(|(_, packet)| packet)
                .collect()
        }
    }

    /// A call as one of them has it. Everybody does what they're asked to at
    /// once.
    struct Call {
        voices: Voices,
        now: Instant,
        began: Instant,
        here: Road,
        there: Road,
        /// What has come of each of the others, and whether they're muted.
        others: Vec<(Stream, bool)>,
        /// One of the others has a slow line: their voice is late already.
        behind: Option<usize>,
        pictures: bool,
        /// Bytes a second of one's own pictures.
        films: u64,
        sent: Sent,
        answer: (u64, f64),
        path: &'static str,
        /// How late the last packet of a voice was here, and there, in
        /// milliseconds.
        late: [f64; 2],
    }

    impl Call {
        fn new(here: f64, there: f64) -> Self {
            Self::with(1, here, there)
        }

        fn with(others: usize, here: f64, there: f64) -> Self {
            let now = Instant::now();
            Self {
                voices: Voices::new(None, now),
                now,
                began: now,
                here: Road::new(here),
                there: Road::new(there),
                others: vec![(Stream { sound: true, ..Stream::default() }, false); others],
                behind: None,
                pictures: false,
                films: 0,
                sent: Sent::default(),
                answer: (0, 0.0),
                path: "",
                late: [0.0; 2],
            }
        }

        fn step(&mut self) {
            let step = self.now.duration_since(self.began).as_millis() / STEP.as_millis();
            let packet = |size, voice| Packet { bits: takes(size) * STEP.as_secs_f64(), voice, at: self.now };
            let counted = |packet: &Packet| (packet.bits / 8.0 - NOT_COUNTED) as u64;
            for (number, (stream, muted)) in self.others.iter_mut().enumerate() {
                // Every second packet of whoever is behind takes too long.
                let stuck = self.behind == Some(number) && step.is_multiple_of(2);
                if !*muted && !stuck && self.here.send(packet(self.voices.theirs(), Some(number))) {
                    stream.lost += 1;
                }
            }
            let own = packet(self.voices.mine(), Some(0));
            (self.sent.bytes, self.sent.packets) = (self.sent.bytes + counted(&own), self.sent.packets + 1);
            self.sent.lost += i64::from(self.there.send(own));
            self.sent.other_bytes += self.films / 50;
            if step.is_multiple_of(24) {
                self.there.send(Packet { bits: 800.0, voice: None, at: self.now });
            }

            self.now += STEP;
            let took = |packet: &Packet| (self.now - packet.at).as_secs_f64() * 1e3;
            for packet in self.there.step(self.now) {
                match packet.voice {
                    Some(_) => self.late[1] = took(&packet),
                    None => drop(self.here.send(packet)),
                }
            }
            for packet in self.here.step(self.now) {
                match packet.voice {
                    Some(number) => {
                        self.late[0] = took(&packet);
                        let stream = &mut self.others[number].0;
                        (stream.bytes, stream.packets) = (stream.bytes + counted(&packet), stream.packets + 1);
                    }
                    None => self.answer = (self.answer.0 + 1, took(&packet)),
                }
            }
        }

        /// Another way to the server, which hasn't said anything there yet.
        fn changes_to(&mut self, path: &'static str, takes: Duration) {
            (self.path, self.here.takes, self.there.takes, self.answer) = (path, takes, takes, (0, 0.0));
            for road in [&mut self.here, &mut self.there] {
                road.gone.retain(|(_, packet)| packet.voice.is_some());
            }
        }

        /// The sizes at each look from now on: theirs, and one's own.
        fn run(&mut self, seconds: u64) -> Vec<[Voice; 2]> {
            let looks = Duration::from_secs(seconds).as_millis() / LOOK_EVERY.as_millis();
            (0..looks)
                .map(|_| {
                    (0..LOOK_EVERY.as_millis() / STEP.as_millis()).for_each(|_| self.step());
                    let at = self.now.duration_since(self.began).as_secs_f64() * 1e3;
                    let streams = (1..).zip(self.others.iter().map(|(stream, _)| Stream { at, ..*stream })).collect();
                    let look = Look {
                        streams,
                        path: self.path.into(),
                        answer: self.answer,
                        videos: Vec::new(),
                        sent: self.sent,
                    };
                    self.voices.look(&look, self.pictures, self.now);
                    [self.voices.theirs(), self.voices.mine()]
                })
                .collect()
        }
    }

    use Voice::{Least, Small, Whole};

    fn share(sizes: &[[Voice; 2]], is: impl Fn(&[Voice; 2]) -> bool) -> f64 {
        sizes.iter().filter(|size| is(size)).count() as f64 / sizes.len() as f64
    }

    #[test]
    fn a_line_with_room_for_them_leaves_voices_whole() {
        for (others, room) in [(1, 230e3), (1, 50e6), (4, 1e6)] {
            let mut call = Call::with(others, room, room);
            assert_eq!(share(&call.run(600), |size| *size == [Whole; 2]), 1.0, "{others} {room}");
        }
    }

    #[test]
    fn a_slow_line_gets_voices_that_fit() {
        for (room, fits) in [(200e3, Small), (128e3, Small), (90e3, Least)] {
            let mut call = Call::new(room, room);
            call.run(30);
            let sizes = call.run(180);
            assert!(share(&sizes, |size| *size == [fits; 2]) > 0.8, "{room}: {sizes:?}");
            assert!(call.late.iter().all(|late| *late < 200.0), "{room}: {:?}", call.late);
        }
    }

    /// The server's answers go both ways, and the voices one.
    #[test]
    fn only_those_that_go_the_slow_way_get_smaller() {
        let mut call = Call::new(128e3, 5e6);
        let sizes = call.run(60);
        assert_eq!(share(&sizes, |size| size[1] == Whole), 1.0, "{sizes:?}");
        assert!(share(&sizes[20..], |size| size[0] == Small) > 0.9, "{sizes:?}");
        let mut call = Call::new(5e6, 128e3);
        let sizes = call.run(60);
        assert_eq!(share(&sizes, |size| size[0] == Whole), 1.0, "{sizes:?}");
        assert!(share(&sizes[20..], |size| size[1] == Small) > 0.9, "{sizes:?}");
    }

    #[test]
    fn voices_are_whole_again_once_theres_room() {
        let mut call = Call::new(128e3, 128e3);
        call.run(60);
        (call.here.room, call.there.room) = (5e6, 5e6);
        // It has been tried in vain once.
        call.run(180);
        assert_eq!(share(&call.run(600), |size| *size == [Whole; 2]), 1.0);
    }

    /// Each time they're late for a moment.
    #[test]
    fn what_was_too_much_isnt_tried_all_the_time() {
        let mut call = Call::new(128e3, 5e6);
        call.run(20);
        let sizes = call.run(1200);
        let tried = sizes.windows(2).filter(|pair| pair[0][0] < pair[1][0] && pair[1][0] == Whole).count();
        assert!((2..=5).contains(&tried), "{tried} times");
        assert!(share(&sizes, |size| size[0] == Whole) < 0.02);
    }

    #[test]
    fn pictures_give_way_before_voices() {
        let mut call = Call::new(128e3, 5e6);
        call.pictures = true;
        assert_eq!(share(&call.run(30), |size| size[0] == Whole), 1.0);
        call.pictures = false;
        assert_eq!(share(&call.run(2), |size| size[0] == Whole), 1.0, "they may still be in the way");
        assert!(call.run(10).last().is_some_and(|size| size[0] < Whole));
        // The own voice doesn't get smaller while there are own pictures.
        let mut call = Call::new(5e6, 128e3);
        call.films = 15_000;
        assert_eq!(share(&call.run(30), |size| *size == [Whole; 2]), 1.0);
        call.films = 0;
        assert!(call.run(10).last().is_some_and(|size| size[1] < Whole));
    }

    /// Smaller voices here wouldn't help them.
    #[test]
    fn somebody_elses_slow_line_doesnt_count() {
        for others in [1, 2] {
            let mut call = Call::with(others, 5e6, 5e6);
            call.behind = Some(0);
            assert_eq!(share(&call.run(120), |size| *size == [Whole; 2]), 1.0, "{others}");
        }
    }

    #[test]
    fn whoever_is_muted_isnt_late() {
        let mut call = Call::with(2, 5e6, 5e6);
        for muted in [[true, false], [true, true], [false, true], [false, false], [true, true], [false, false]] {
            (0..2).for_each(|number| call.others[number].1 = muted[number]);
            assert_eq!(share(&call.run(20), |size| *size == [Whole; 2]), 1.0, "{muted:?}");
        }
    }

    /// As far as anybody knows it would do so with the least ones, too.
    #[test]
    fn what_only_gets_lost_doesnt_get_the_least() {
        let mut call = Call::new(5e6, 5e6);
        (call.here.loses, call.there.loses) = (5, 5);
        let sizes = call.run(300);
        assert!(share(&sizes, |size| *size == [Small; 2]) > 0.8, "{sizes:?}");
        assert_eq!(share(&sizes, |size| size.contains(&Least)), 0.0, "{sizes:?}");
        // One in a while is what the copies in the next packets are for.
        let mut call = Call::new(5e6, 5e6);
        (call.here.loses, call.there.loses) = (20, 20);
        assert_eq!(share(&call.run(300), |size| *size == [Whole; 2]), 1.0);
    }

    /// As from the Wi-Fi to mobile data.
    #[test]
    fn another_way_to_the_server_may_take_longer() {
        let mut call = Call::new(5e6, 5e6);
        call.changes_to("one", Duration::from_millis(20));
        call.run(60);
        call.changes_to("another", Duration::from_millis(300));
        assert_eq!(share(&call.run(60), |size| *size == [Whole; 2]), 1.0);
        // It's looked after like the one before.
        (call.here.room, call.there.room) = (128e3, 128e3);
        assert!(call.run(15).last().is_some_and(|size| size.iter().all(|size| *size < Whole)));
    }

    #[test]
    fn the_next_call_knows_that_its_slow() {
        let mut call = Call::new(128e3, 128e3);
        call.run(60);
        let known = call.voices.known(call.now);
        let mut next = Call::new(128e3, 128e3);
        next.voices = Voices::new(Some(known), next.now);
        let sizes = next.run(30);
        assert_eq!(share(&sizes, |size| size.contains(&Whole)), 0.0, "{sizes:?}");
        assert!(next.late.iter().all(|late| *late < 200.0), "{:?}", next.late);
        // It may be another line by then.
        assert_eq!(Voices::new(Some(known), call.now + KNOWN_FOR).theirs(), Whole);
    }

    fn people(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    fn asking_for(size: Voice) -> Vec<u8> {
        Asks::default().say(size, &people(&["you"]), Instant::now()).unwrap()
    }

    #[test]
    fn a_voice_is_as_big_as_everybody_has_room_for() {
        let (mut asks, now) = (Asks::default(), Instant::now());
        let (bob, both) = (people(&["bob"]), people(&["bob", "kim"]));
        assert_eq!(asks.size(Whole, &bob, now), Whole);
        assert_eq!(asks.size(Small, &bob, now), Small, "there's no room on the way there");
        asks.heard("bob", &asking_for(Small), now);
        assert_eq!(asks.size(Whole, &bob, now), Small);
        assert_eq!(asks.size(Least, &bob, now), Least);
        asks.heard("bob", &asking_for(Least), now);
        assert_eq!(asks.size(Whole, &bob, now), Least);
        asks.heard("kim", &asking_for(Small), now);
        assert_eq!(asks.size(Whole, &both, now), Small, "in a group nobody sounds that dull");
        assert_eq!(asks.size(Least, &both, now), Least);
        assert_eq!(asks.size(Whole, &people(&["kim"]), now), Small, "bob has left");
        // They say it again while they need it.
        assert_eq!(asks.size(Whole, &both, now + HEARD_FOR), Whole);
    }

    /// Another version may know other sizes, or say something else altogether.
    #[test]
    fn whatever_is_said_is_understood() {
        let now = Instant::now();
        for (said, size) in [
            (r#"{"voice":64}"#, Whole),
            (r#"{"voice":100,"more":true}"#, Whole),
            (r#"{"voice":40}"#, Small),
            (r#"{"voice":24}"#, Small),
            (r#"{"voice":23}"#, Least),
            (r#"{"voice":0}"#, Least),
            (r#"{"voice":-1}"#, Whole),
            ("hello", Whole),
        ] {
            let mut asks = Asks::default();
            asks.heard("bob", said.as_bytes(), now);
            assert_eq!(asks.size(Whole, &people(&["bob"]), now), size, "{said}");
        }
    }

    #[test]
    fn its_said_once_and_again_while_its_needed() {
        let (mut asks, now) = (Asks::default(), Instant::now());
        let (nobody, bob, both) = (people(&[]), people(&["bob"]), people(&["bob", "kim"]));
        let after = |seconds| now + Duration::from_secs(seconds);
        assert!(asks.say(Whole, &bob, now).is_none(), "that goes without saying");
        assert!(asks.say(Small, &nobody, now).is_none());
        assert!(asks.say(Small, &bob, now).is_some());
        assert!(asks.say(Small, &bob, after(9)).is_none());
        assert!(asks.say(Small, &bob, after(10)).is_some());
        assert!(asks.say(Small, &both, after(11)).is_some(), "kim hasn't heard it");
        assert!(asks.say(Small, &bob, after(12)).is_none());
        assert!(asks.say(Least, &bob, after(13)).is_some());
        assert!(asks.say(Whole, &bob, after(14)).is_some());
        assert!(asks.say(Whole, &both, after(40)).is_none());
    }
}
