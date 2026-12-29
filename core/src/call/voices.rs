//! Voices small enough for a slow line.
//!
//! A voice goes out at 64 kbit/s, and as each packet carries the two before it
//! as well, it takes 210 kbit/s of the line. Where there's less, as on a mobile
//! plan that's used up or far from the next mast, it would come seconds late
//! and full of holes. At 32 kbit/s it takes 130 and at 20 only 100, and is hard
//! to tell from the whole one; at 12 it's under 80, and a little dull.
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

use super::line::{Look, Most};

/// How big a voice is sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Voice {
    Least,
    Small,
    Medium,
    #[default]
    Whole,
}

impl Voice {
    const ALL: [Self; 4] = [Self::Least, Self::Small, Self::Medium, Self::Whole];

    /// Bits a second for the sound itself, of a voice that has `whole` of them
    /// where there's room.
    pub fn bits(self, whole: u32) -> u32 {
        (f64::from(whole) * self.share()) as u32
    }

    fn share(self) -> f64 {
        match self {
            Self::Least => 3.0 / 16.0,
            Self::Small => 5.0 / 16.0,
            Self::Medium => 1.0 / 2.0,
            Self::Whole => 1.0,
        }
    }

    fn more(self) -> Self {
        Self::ALL.into_iter().find(|size| *size > self).unwrap_or_default()
    }

    fn less(self) -> Self {
        Self::ALL.into_iter().rfind(|size| *size < self).unwrap_or(Self::Least)
    }
}

/// What WebRTC is told about a sound of one's own, so that it gets as many bits
/// a second as it's to have.
///
/// When each packet carries the ones before it as well, WebRTC takes a new size
/// for what the line has room for, and takes off what's around the sound in
/// each packet. (Its AudioEncoderCopyRed hands on OnReceivedTargetAudioBitrate
/// as OnReceivedUplinkBandwidth.)
#[derive(Clone, Copy, Debug)]
pub struct Told {
    wanted: u32,
    told: u32,
    /// How much it takes off.
    less: u32,
}

/// The least that WebRTC lets a sound have, whatever it takes off.
const LEAST_BITS: u32 = 6_000;

/// What it takes off at first. On computers it only knows of the 20 bytes that
/// it puts around the sound itself, until the call goes another way. On phones
/// it also knows of the 28 that the network adds; there are more in some.
pub const AROUND: u32 = 20 * 8 * 50;
pub const AROUND_ON_PHONES: u32 = 48 * 8 * 50;

impl Told {
    /// A sound has what it's published with. After that, so much is taken off.
    pub fn new(bits: u32, around: u32) -> Self {
        Self { wanted: bits, told: bits, less: around }
    }

    /// It's to have so many from now on. Returns what to tell WebRTC, if that's
    /// news.
    pub fn want(&mut self, bits: u32) -> Option<u32> {
        (bits != self.wanted).then(|| {
            self.wanted = bits;
            self.tell()
        })
    }

    /// It has so many, by the statistics. Returns what to tell WebRTC, if that
    /// isn't right.
    pub fn has(&mut self, bits: u32) -> Option<u32> {
        if bits.abs_diff(self.wanted) <= 1 || bits == 0 {
            return None;
        }
        // Where it has the least, it may be a lot more that's taken off. And an
        // encoder that's been made anew has just what was told.
        self.less = if bits <= LEAST_BITS { self.less + 2 * LEAST_BITS } else { self.told.saturating_sub(bits) };
        Some(self.tell())
    }

    fn tell(&mut self) -> u32 {
        let tell = self.wanted + self.less;
        // The same once more would be no news to WebRTC.
        self.told = if tell == self.told { tell + 1 } else { tell };
        self.told
    }
}

/// What this end has sent so far.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sent {
    /// Packets of the own voice, and how many of them the server says it missed.
    pub packets: u64,
    pub lost: i64,
    /// Of everything else.
    pub other_bytes: u64,
    /// The bits a second that WebRTC thinks there's room for, 0 if that's
    /// unknown.
    pub room: f64,
}

/// How much of a voice is in one packet, in milliseconds.
const PACKET: f64 = 20.0;

/// Pictures take more of the line than this, in bits a second.
const A_PICTURE: f64 = 80_000.0;
/// With less room for one's own than the first, a whole voice would take as much
/// as they get, and with less than the second, a medium one would. There has to be
/// clearly more for a bigger one again: it takes some of that room itself, and
/// WebRTC changes its mind all the time.
const LITTLE_ROOM: [f64; 2] = [400_000.0, 600_000.0];
const HARDLY_ANY: [f64; 2] = [100_000.0, 200_000.0];
/// For so long after the last bit of them there may be more any moment: they stop
/// when they have to wait.
const FILMS_FOR: Duration = Duration::from_secs(10);

/// This much later than it could, in milliseconds, and the line is full; while
/// bigger voices are only being tried, a little is enough.
const LATE: f64 = 250.0;
const A_LITTLE_LATE: f64 = 100.0;
/// The same for the share that gets lost, where little may wait.
const LOST: f64 = 0.12;
/// By how much voices may differ from the server's last answer in that.
const MEANWHILE: f64 = 50.0;
/// For so many looks in a row, as many things take a moment longer at times.
const LOOKS: u32 = 2;

/// Voices begin with this on a line that nobody knows. Whole ones would fill a
/// slow one with seconds of sound before anybody notices.
pub const AT_FIRST: Voice = Voice::Small;
/// Nor does anybody know the line of somebody who's just come, until they've
/// said what they've room for, or for so long: older versions of Tether don't
/// say anything. And joining alone fills a slow line for a moment.
const NEW_FOR: Duration = Duration::from_secs(5);

/// How long all has to be well before a bigger size is tried, if it has been
/// too much for the line never, once or more often in a row.
const AFTER: [Duration; 4] =
    [Duration::from_secs(5), Duration::from_secs(40), Duration::from_secs(120), Duration::from_secs(300)];
/// It has to be too much for the line within this time, or it isn't.
const WORKED_AFTER: Duration = Duration::from_secs(20);
/// After a try in vain all has to be well for this long until the size from
/// before is back.
const BACK_AFTER: Duration = Duration::from_secs(1);

/// When all has been well for this long, looking now and then is enough.
const CALM_AFTER: Duration = Duration::from_secs(10);

/// Once there are no pictures any more, for how long what they've left on the
/// way may still be in the way.
const PICTURES_FOR: Duration = Duration::from_secs(3);

/// Without an answer for this long, nobody knows how one's own voice gets there.
const UNANSWERED: Duration = Duration::from_secs(3);

/// The least that an answer took is forgotten after once or twice this long:
/// they may take longer from some moment on, as in a train.
const STRETCH: Duration = Duration::from_secs(60);

/// How long what one call has learnt counts for the next. A good line will be
/// one tomorrow as well.
const KNOWN_FOR: Duration = Duration::from_secs(1800);

/// How late the server's answers are.
struct Answers {
    count: u64,
    last: Instant,
    /// The least they took in this stretch of time and in the one before.
    least: [f64; 2],
    stretch: Instant,
    /// In milliseconds.
    late: f64,
}

impl Answers {
    fn new(now: Instant) -> Self {
        Self { count: 0, last: now, least: [f64::INFINITY; 2], stretch: now, late: 0.0 }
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
        (self.count, self.last) = (count, now);
        true
    }
}

/// How somebody's voice, or the sound of what they share, comes in.
struct Heard {
    /// What has been counted of it, and when, by WebRTC's clock.
    at: f64,
    packets: u64,
    lost: i64,
    /// How much of it hasn't come yet, in milliseconds, at least and at most, and
    /// the same at the look before.
    late: [f64; 2],
    before: [f64; 2],
    /// Whether some came at the last look: nobody knows how late somebody is
    /// who's muted.
    coming: bool,
    lately: Losses,
}

/// The share that got lost lately.
#[derive(Default)]
struct Losses([(f64, f64); 8]);

impl Losses {
    /// Packets that came through since the last look, and that didn't.
    fn add(&mut self, came: f64, lost: f64) {
        self.0.rotate_right(1);
        self.0[0] = (came, lost);
    }

    /// Only if it's so again and again: one hiccup loses as much as a full
    /// line does.
    fn share(&self) -> f64 {
        let half = self.0.len() / 2;
        let often = [&self.0[..half], &self.0[half..]].iter().all(|looks| looks.iter().any(|(_, lost)| *lost > 0.0));
        let (came, lost) = self.0.iter().fold((0.0, 0.0), |all, look| (all.0 + look.0, all.1 + look.1));
        if often { lost / (came + lost).max(1.0) } else { 0.0 }
    }
}

/// How one way of the line does.
#[derive(Clone, Copy, Debug)]
struct Seen {
    /// In milliseconds, at least and at most.
    late: [f64; 2],
    /// The share that gets lost.
    lost: f64,
}

impl std::fmt::Display for Seen {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [least, most] = self.late;
        write!(formatter, "{least:.0} to {most:.0} ms late, {:.0} % lost", self.lost * 100.0)
    }
}

/// The voices that go one way.
struct Way {
    size: Voice,
    /// How often in a row it was too much.
    full: u32,
    /// Since when all has been well.
    well: Instant,
    /// When this size was tried, until it has worked out.
    tried: Option<Instant>,
    /// The one from before a try in vain, until it's back.
    back: Option<Voice>,
    /// How often in a row each size was too much.
    failed: [usize; Voice::ALL.len()],
    /// Whether it's a bad sign that nobody knows how late they are. On the way
    /// here nobody does each time that somebody talks again.
    wary: bool,
}

impl Way {
    /// `known`: what the last call has ended with.
    fn new(known: Option<Learnt>, now: Instant) -> Self {
        // Whole ones wait on a line that nobody knows as if they had been too
        // much: medium ones are nearly as good.
        let Learnt { size, failed } = known
            .unwrap_or(Learnt { size: AT_FIRST, failed: Voice::ALL.map(|size| usize::from(size == Voice::Whole)) });
        Self { size, full: 0, well: now, tried: None, back: None, failed, wary: false }
    }

    fn learnt(&self) -> Learnt {
        Learnt { size: self.size, failed: self.failed.map(|times| times.min(1)) }
    }

    /// Whether the size is another one from now on. When they aren't `alone`, it
    /// isn't theirs that's too much, unless they've just got bigger: `most` is
    /// what pictures leave them.
    fn look(&mut self, seen: &Seen, alone: bool, most: Voice, now: Instant) -> bool {
        let trying = self.tried.is_some();
        let late = seen.late[0] >= if trying { A_LITTLE_LATE } else { LATE };
        let too_much = (alone || trying) && (late || seen.lost >= LOST);
        let unsure = seen.late[1] >= A_LITTLE_LATE;
        if seen.late[0] >= A_LITTLE_LATE || seen.lost >= LOST || unsure && self.wary {
            self.well = now;
        }
        self.full = if too_much { self.full + 1 } else { 0 };
        let before = self.size;
        if self.full >= if trying { 1 } else { LOOKS } {
            // What waits comes through soonest with the least behind it. What
            // only gets lost may do so whatever the size.
            self.size = match alone {
                true if late => Voice::Least,
                true => self.size.min(Voice::Small),
                false => self.size.less(),
            };
            if self.size != before {
                self.failed[before as usize] += 1;
                self.back = self.tried.take().map(|_| before.less()).filter(|back| *back > self.size);
                self.full = 0;
            }
            return self.size != before;
        }
        if self.tried.is_some_and(|at| now - at >= WORKED_AFTER) {
            self.tried = None;
            self.failed[self.size as usize] = 0;
        }
        if self.size > most {
            (self.size, self.tried, self.back) = (most, None, None);
            return true;
        }
        let next = self.back.unwrap_or(self.size.more()).min(most);
        let after = match self.back {
            Some(_) => BACK_AFTER,
            None => AFTER[self.failed[next as usize].min(AFTER.len() - 1)],
        };
        if next != self.size && !unsure && now - self.well >= after {
            // What's back has worked already.
            self.tried = self.back.take().is_none().then_some(now);
            (self.size, self.well) = (next, now);
        }
        self.size != before
    }
}

/// What a call has learnt about one way of the line: how big the voices were in
/// the end, and which sizes were too much.
#[derive(Clone, Copy, Debug)]
struct Learnt {
    size: Voice,
    failed: [usize; Voice::ALL.len()],
}

/// What a call has learnt about the line.
#[derive(Clone, Copy, Debug)]
pub struct Known {
    at: Instant,
    here: Learnt,
    there: Learnt,
}

/// Looks after the voices, twice a second.
pub struct Voices {
    /// How often it's counted what comes, in milliseconds, if not at each look.
    pub counted_every: f64,
    path: String,
    looked: Instant,
    answers: Answers,
    heard: HashMap<u32, Heard>,
    sent: Sent,
    went: Losses,
    /// How much later the last answer was than the voices were just then: that
    /// was the way there. At least and at most.
    waited: [f64; 2],
    /// When the last pictures came.
    pictures: Option<Instant>,
    /// When some of one's own were last seen to go out, and any bit of them.
    films: Option<Instant>,
    filmed: Option<Instant>,
    /// The biggest own voice beside them.
    beside: Voice,
    here: Way,
    there: Way,
}

impl Voices {
    pub fn new(known: Option<Known>, now: Instant) -> Self {
        let known = |way: fn(&Known) -> Learnt| {
            known.filter(|known| way(known).size == Voice::Whole || now - known.at < KNOWN_FOR).map(|known| way(&known))
        };
        Self {
            counted_every: 0.0,
            path: String::new(),
            looked: now,
            answers: Answers::new(now),
            heard: HashMap::new(),
            sent: Sent::default(),
            went: Losses::default(),
            waited: [0.0; 2],
            pictures: None,
            films: None,
            filmed: None,
            beside: Voice::Whole,
            here: Way::new(known(|known| known.here), now),
            there: Way { wary: true, ..Way::new(known(|known| known.there), now) },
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
        Known { at: now, here: self.here.learnt(), there: self.there.learnt() }
    }

    /// Everything has come in time for a while: looking now and then is enough.
    pub fn calm(&self) -> bool {
        let mut lately = self.heard.values().map(|voice| &voice.lately).chain([&self.went]);
        lately.all(|lately| lately.0[0].1 == 0.0)
            && [&self.here, &self.there].iter().all(|way| self.looked - way.well >= CALM_AFTER)
    }

    /// `pictures`: how much is asked for of those that come. They give way before
    /// the voices do. Says what has changed, for the log.
    pub fn look(&mut self, look: &Look, pictures: Option<Most>, now: Instant) -> Vec<String> {
        let seconds = (now - self.looked).as_secs_f64();
        self.looked = now;
        if look.path != self.path {
            // Everything takes another time on another way.
            self.path.clone_from(&look.path);
            self.answers = Answers::new(now);
            self.heard.clear();
        }
        let answered = self.answers.look(look.answer, now);
        let most = answered.then_some(self.answers.late + MEANWHILE);
        let voices = self.come(look, seconds * 1e3, most);
        // Whoever is later than somebody else, or loses more, has a slow line at
        // the other end.
        let coming = self.heard.values().filter(|voice| voice.coming);
        let least = |of: fn(&Heard) -> f64| coming.clone().map(of).reduce(f64::min).unwrap_or(0.0);
        let late = [least(|voice| voice.late[0]), least(|voice| voice.late[1])];
        let before = [least(|voice| voice.before[0]), least(|voice| voice.before[1])];
        let lost = least(|voice| voice.lately.share());
        if answered {
            // It came at some moment since the last look.
            let here = [late[1].max(before[1]), late[0].min(before[0])];
            self.waited = here.map(|here| (self.answers.late - here).max(0.0));
        }

        let mut notes = Vec::new();
        if pictures.is_some() {
            self.pictures = Some(now);
        }
        let alone = self.pictures.is_none_or(|at| now - at >= PICTURES_FOR);
        if voices {
            let seen = Seen { late: [late[0], late[1] - MEANWHILE], lost };
            // Where the line has no room for bigger pictures, it's for them that
            // there's less of the voices, above all of many.
            let several = self.heard.values().filter(|voice| voice.coming).count() > 1;
            let most = match pictures {
                None | Some(Most::Whole) => Voice::Whole,
                Some(Most::Half) if !several => Voice::Whole,
                Some(Most::Half) => Voice::Medium,
                Some(Most::Quarter) if !several => Voice::Medium,
                Some(_) => Voice::Small,
            };
            if self.here.look(&seen, alone, most, now) {
                notes.push(format!("asking for voices: {:?}, as they're {seen}", self.here.size));
            }
        }

        // Pictures of one's own give way by themselves. Between two counts
        // nothing seems to go out.
        let films = self.go(look.sent, seconds);
        if films >= A_PICTURE {
            self.films = Some(now);
        }
        if films > 0.0 {
            self.filmed = Some(now);
        }
        let alone = self.films.is_none_or(|at| (now - at).as_secs_f64() * 1e3 > 1.5 * self.counted_every);
        let least = if now - self.answers.last < UNANSWERED { 0.0 } else { A_LITTLE_LATE };
        let seen = Seen { late: [self.waited[0], self.waited[1].max(least)], lost: self.went.share() };
        let filming = self.filmed.is_some_and(|at| now - at < FILMS_FOR);
        self.beside = if filming && look.sent.room > 0.0 { self.beside(look.sent.room) } else { Voice::Whole };
        if self.there.look(&seen, alone, self.beside, now) {
            notes.push(format!("the own voice: {:?}, as the answers are {seen}", self.there.size));
        }
        notes
    }

    /// How big the own voice may be beside pictures that WebRTC has so much room
    /// for.
    fn beside(&self, room: f64) -> Voice {
        if room < HARDLY_ANY[usize::from(self.beside < Voice::Medium)] {
            Voice::Small
        } else if room < LITTLE_ROOM[usize::from(self.beside < Voice::Whole)] {
            Voice::Medium
        } else {
            Voice::Whole
        }
    }

    /// Counts what the others' voices do, and says whether any come. The last
    /// look is `since` milliseconds ago, and if there's a new answer, voices can
    /// be so late at `most`: it came the same way.
    fn come(&mut self, look: &Look, since: f64, most: Option<f64>) -> bool {
        let mut some = false;
        self.heard.retain(|number, _| look.streams.contains_key(number));
        self.heard.values_mut().for_each(|voice| voice.lately.add(0.0, 0.0));
        for (number, stream) in look.streams.iter().filter(|(_, stream)| stream.sound) {
            // Counted anew, if there are fewer.
            let before = self.heard.get(number).filter(|voice| voice.packets <= stream.packets);
            if before.is_some_and(|voice| voice.at == stream.at) {
                continue;
            }
            // It may have begun as long before the last look as nobody has
            // counted. What was there already comes with more.
            let mut missing = since + self.counted_every - stream.packets as f64 * PACKET;
            let mut coming = stream.packets > 0 && missing >= 0.0;
            let mut since_then = (0.0, 0.0);
            if let Some(before) = before {
                let packets = (stream.packets - before.packets) as f64;
                let lost = (stream.lost - before.lost) as f64;
                since_then = (packets, lost.max(0.0));
                coming = packets > 0.0;
                some |= coming;
                missing = stream.at - before.at - (packets + lost) * PACKET;
            }
            let mut late = [0.0, missing.max(0.0)];
            if let Some(before) = before {
                // After a silence they may have been muted, or the line stood still.
                let least = if before.coming { before.late[0] + missing } else { 0.0 };
                late = [least, before.late[1] + missing].map(|late| late.max(0.0));
                if let Some(most) = most {
                    // Whatever the count says: somebody's computer had to catch
                    // its breath, or its clock is a bit slow. The answer came at
                    // some moment since the last count.
                    late[0] = late[0].min(most);
                    late[1] -= (late[1].min(before.late[1]) - most).max(0.0);
                }
            }
            let (at, packets, lost) = (stream.at, stream.packets, stream.lost);
            let before = before.map_or([0.0; 2], |before| before.late);
            let mut lately = self.heard.remove(number).map(|voice| voice.lately).unwrap_or_default();
            lately.0[0] = since_then;
            self.heard.insert(*number, Heard { at, packets, lost, late, before, coming, lately });
        }
        some
    }

    /// Counts what goes out, and says how many bits a second of it aren't the
    /// own voice.
    fn go(&mut self, sent: Sent, seconds: f64) -> f64 {
        let before = std::mem::replace(&mut self.sent, sent);
        let packets = sent.packets.saturating_sub(before.packets) as f64;
        let lost = (sent.lost - before.lost).max(0) as f64;
        self.went.add((packets - lost).max(0.0), lost);
        let seconds = seconds.max(self.counted_every / 1e3).max(0.1);
        sent.other_bytes.saturating_sub(before.other_bytes) as f64 * 8.0 / seconds
    }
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
/// What's new is said a few times. It can get lost while somebody is only just
/// coming: the way for it isn't open yet, nobody knows them yet, or everyone is
/// getting a new key.
const SAY_NEWS_EVERY: Duration = Duration::from_secs(2);
const NEWS_FOR: Duration = Duration::from_secs(8);

/// What everyone in the call asks the others for.
#[derive(Default)]
pub struct Asks {
    /// What there's room for on one's own way to them.
    pub mine: Voice,
    heard: HashMap<String, (Voice, Instant)>,
    /// Since when each of the others has been there.
    here: HashMap<String, Instant>,
    said: Voice,
    told: Vec<String>,
    /// When that was new, and when it was said last.
    first: Option<Instant>,
    last: Option<Instant>,
}

impl Asks {
    /// Someone has said what they've room for.
    pub fn heard(&mut self, from: &str, message: &[u8], now: Instant) {
        let Ok(Ask { voice }) = serde_json::from_slice(message) else { return };
        let size = Voice::ALL.into_iter().rev().find(|size| size.bits(64) <= voice).unwrap_or(Voice::Least);
        self.heard.insert(from.to_owned(), (size, now));
    }

    /// How big the own voice may be for all of them. Only between two does one
    /// slow line make a voice as small as it gets: more people would wonder why
    /// everyone sounds dull.
    pub fn size(&mut self, others: &[String], now: Instant) -> Voice {
        self.heard.retain(|who, (_, at)| others.contains(who) && now - *at < HEARD_FOR);
        self.here.retain(|who, _| others.contains(who));
        let theirs = others.iter().map(|who| {
            let came = *self.here.entry(who.clone()).or_insert(now);
            let said = self.heard.get(who).map(|(size, _)| *size);
            said.unwrap_or(if now - came < NEW_FOR { AT_FIRST } else { Voice::Whole })
        });
        let theirs = theirs.min().unwrap_or_default();
        self.mine.min(if others.len() > 1 { theirs.max(Voice::Small) } else { theirs })
    }

    /// What to say to everybody now, if anything, when voices of this size are
    /// wanted. Whoever has just come is told in any case.
    pub fn say(&mut self, wanted: Voice, others: &[String], now: Instant) -> Option<Vec<u8>> {
        self.told.retain(|who| others.contains(who));
        let news = wanted != self.said || self.told.len() < others.len();
        let since = |at: Option<Instant>| at.map_or(Duration::MAX, |at| now - at);
        let again = match wanted {
            _ if since(self.first) <= NEWS_FOR => SAY_NEWS_EVERY,
            Voice::Whole => Duration::MAX,
            _ => SAY_EVERY,
        };
        if others.is_empty() || !news && since(self.last) < again {
            return None;
        }
        if news {
            self.first = Some(now);
        }
        (self.said, self.told, self.last) = (wanted, others.to_vec(), Some(now));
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

    /// Bits a packet with a voice of this size takes of the line while somebody
    /// talks: what goes along with each, and the sound of three packets.
    fn packet(size: Voice) -> f64 {
        8.0 * (118.0 + 412.0 * size.share())
    }

    /// What's on its way: how many bits, and when it set out. It's of the voice
    /// with this number, or the server's question and answer.
    struct Packet {
        bits: f64,
        voice: Option<usize>,
        /// How many before it got lost. Nobody knows until it comes.
        lost: i64,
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
            let lost = self.packets.is_multiple_of(self.loses) || waits + packet.bits > self.queue;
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

    /// Somebody else in the call. They do what they're asked to at once.
    #[derive(Clone)]
    struct Other {
        came: Stream,
        /// How many got lost since the last one that's on its way.
        lost: i64,
        muted: bool,
        left: bool,
        /// Of so many packets, the last one never comes: their clock is slow, or
        /// their line.
        slow: u32,
        /// The same, but it gets lost on their way to the server.
        loses: u32,
    }

    /// A call as one of them has it.
    struct Call {
        voices: Voices,
        /// It counts what comes only once a second, leaves out whoever is muted,
        /// and asks the server something every two and a half.
        iphone: bool,
        now: Instant,
        steps: u32,
        here: Road,
        there: Road,
        others: Vec<Other>,
        /// Whether the server says their numbers before they come. Then WebRTC
        /// also has counters for whoever hasn't said anything yet.
        announced: bool,
        counted: HashMap<u32, Stream>,
        /// The most that's asked for of those that come.
        pictures: Option<Most>,
        /// Bytes a second of one's own pictures, and what WebRTC has room for.
        films: u64,
        room: f64,
        sent: Sent,
        counted_sent: Sent,
        lost: i64,
        answer: (u64, f64),
        path: &'static str,
        /// How late the last packet of a voice was here, and there, in
        /// milliseconds, and at how many looks that was too much.
        late: [f64; 2],
        bad: usize,
    }

    impl Call {
        fn new(here: f64, there: f64) -> Self {
            Self::with(1, here, there)
        }

        fn with(others: usize, here: f64, there: f64) -> Self {
            let now = Instant::now();
            let came = Stream { sound: true, ..Stream::default() };
            Self {
                // From the last call.
                voices: Voices::new(Some(known_at(now, Whole, Whole)), now),
                iphone: false,
                now,
                steps: 0,
                here: Road::new(here),
                there: Road::new(there),
                others: vec![
                    Other { came, lost: 0, muted: false, left: false, slow: u32::MAX, loses: u32::MAX };
                    others
                ],
                announced: true,
                counted: HashMap::new(),
                pictures: None,
                films: 0,
                room: 0.0,
                sent: Sent::default(),
                counted_sent: Sent::default(),
                lost: 0,
                // It has to answer before anybody can talk.
                answer: (1, 40.0),
                path: "",
                late: [0.0; 2],
                bad: 0,
            }
        }

        fn step(&mut self) {
            self.steps += 1;
            let send = |road: &mut Road, size, number, lost: &mut i64| {
                let packet = Packet { bits: packet(size), voice: Some(number), lost: *lost, at: self.now };
                *lost = if road.send(packet) { *lost + 1 } else { 0 };
            };
            for (number, other) in self.others.iter_mut().enumerate() {
                if other.muted || other.left || self.steps.is_multiple_of(other.slow) {
                    continue;
                }
                if self.steps.is_multiple_of(other.loses) {
                    other.lost += 1;
                } else {
                    send(&mut self.here, self.voices.theirs(), number, &mut other.lost);
                }
            }
            self.sent.packets += 1;
            send(&mut self.there, self.voices.mine(), 0, &mut self.lost);
            self.sent.other_bytes += self.films / 50;
            if self.steps.is_multiple_of(if self.iphone { 125 } else { 24 }) {
                self.there.send(Packet { bits: 800.0, voice: None, lost: 0, at: self.now });
            }

            self.now += STEP;
            let took = |packet: &Packet| (self.now - packet.at).as_secs_f64() * 1e3;
            for packet in self.there.step(self.now) {
                match packet.voice {
                    Some(_) => {
                        self.late[1] = took(&packet);
                        self.sent.lost += packet.lost;
                    }
                    None => drop(self.here.send(packet)),
                }
            }
            for packet in self.here.step(self.now) {
                match packet.voice {
                    Some(number) => {
                        self.late[0] = took(&packet);
                        self.others[number].came.packets += 1;
                        self.others[number].came.lost += packet.lost;
                    }
                    None => self.answer = (self.answer.0 + 1, took(&packet)),
                }
            }
            if self.iphone && self.steps.is_multiple_of(50) {
                self.count();
            }
        }

        fn count(&mut self) {
            let at = f64::from(self.steps) * PACKET;
            let there = |other: &Other| {
                !other.left && !(self.iphone && other.muted) && (self.announced || other.came.packets > 0)
            };
            let others = (1..).zip(&self.others).filter(|(_, other)| there(other));
            self.counted = others.map(|(number, other)| (number, Stream { at, ..other.came })).collect();
            self.counted_sent = self.sent;
            // Pictures come in many more packets.
            if self.pictures.is_some() {
                self.counted.insert(0, Stream { at, packets: 3 * u64::from(self.steps), ..Stream::default() });
            }
        }

        /// So many packets of whatever happens just now, between two looks.
        fn wait(&mut self, packets: u32) {
            (0..packets).for_each(|_| self.step());
        }

        /// Another way to the server, which has answered there once.
        fn changes_to(&mut self, path: &'static str, takes: Duration) {
            let answer = (1, 2.0 * takes.as_secs_f64() * 1e3);
            (self.path, self.here.takes, self.there.takes, self.answer) = (path, takes, takes, answer);
            for road in [&mut self.here, &mut self.there] {
                road.gone.retain(|(_, packet)| packet.voice.is_some());
            }
        }

        /// The sizes at each look from now on: theirs, and one's own.
        fn run(&mut self, seconds: u64) -> Vec<[Voice; 2]> {
            let looks = Duration::from_secs(seconds).as_millis() / LOOK_EVERY.as_millis();
            (0..looks).map(|_| self.look()).collect()
        }

        fn look(&mut self) -> [Voice; 2] {
            self.wait((LOOK_EVERY.as_millis() / STEP.as_millis()) as u32);
            if !self.iphone {
                self.count();
            }
            let look = Look {
                streams: self.counted.clone(),
                path: self.path.into(),
                answer: self.answer,
                videos: Vec::new(),
                sent: Sent { room: self.room, ..self.counted_sent },
            };
            self.voices.counted_every = if self.iphone { 1000.0 } else { 0.0 };
            let before = [self.voices.theirs(), self.voices.mine()];
            let notes = self.voices.look(&look, self.pictures, self.now);
            let sizes = [self.voices.theirs(), self.voices.mine()];
            let changed = before.iter().zip(&sizes).filter(|(before, size)| before != size).count();
            assert_eq!(notes.len(), changed, "from {before:?} to {sizes:?}: {notes:?}");
            for [least, most] in self.voices.heard.values().map(|voice| voice.late).chain([self.voices.waited]) {
                assert!((0.0..=most).contains(&least), "{least} to {most} ms late");
            }
            self.bad += usize::from(self.late.iter().any(|late| *late > 300.0));
            sizes
        }
    }

    use Voice::{Least, Medium, Small, Whole};

    /// Whatever is bigger was too much.
    fn learnt(size: Voice) -> Learnt {
        Learnt { size, failed: Voice::ALL.map(|other| usize::from(other > size)) }
    }

    fn known_at(at: Instant, here: Voice, there: Voice) -> Known {
        Known { at, here: learnt(here), there: learnt(there) }
    }

    fn seen(late: f64, lost: f64) -> Seen {
        Seen { late: [late; 2], lost }
    }

    fn share(sizes: &[[Voice; 2]], is: impl Fn(&[Voice; 2]) -> bool) -> f64 {
        sizes.iter().filter(|size| is(size)).count() as f64 / sizes.len() as f64
    }

    fn all_whole(sizes: &[[Voice; 2]]) -> bool {
        sizes.iter().all(|size| *size == [Whole; 2])
    }

    #[test]
    fn a_line_with_room_for_them_leaves_voices_whole() {
        for (others, room, iphone) in [(1, 230e3, false), (1, 230e3, true), (4, 1e6, false), (4, 1e6, true)] {
            let mut call = Call::with(others, room, room);
            call.iphone = iphone;
            // Their clocks are a bit slow.
            call.others.iter_mut().for_each(|other| other.slow = 1000);
            assert!(all_whole(&call.run(900)), "{others} {room} {iphone}");
        }
    }

    #[test]
    fn a_voice_begins_small_unless_the_line_is_known() {
        for iphone in [false, true] {
            let mut call = Call::new(5e6, 5e6);
            call.voices = Voices::new(None, call.now);
            call.iphone = iphone;
            let sizes = call.run(60);
            assert_eq!(sizes[..8], [[Small; 2]; 8], "{iphone}");
            assert_eq!(sizes[16..76], [[Medium; 2]; 60], "{iphone}: that's nearly as good as whole ones");
            assert_eq!(sizes[100], [Whole; 2], "{iphone}");
            // There's no room for a medium one.
            let mut call = Call::new(100e3, 100e3);
            call.voices = Voices::new(None, call.now);
            call.iphone = iphone;
            call.run(60);
            assert!(call.bad < if iphone { 35 } else { 12 }, "{iphone}: too late at {} looks", call.bad);
        }
        // A good line will be one tomorrow, a slow one may have been slow for an hour.
        let (now, later) = (Instant::now(), Instant::now() + 40 * KNOWN_FOR);
        let sizes = |here, there, now| {
            let voices = Voices::new(Some(known_at(later - 40 * KNOWN_FOR, here, there)), now);
            [voices.theirs(), voices.mine()]
        };
        let soon = now + Duration::from_secs(1200);
        assert_eq!(sizes(Small, Whole, now), [Small, Whole]);
        assert_eq!(sizes(Small, Whole, later), [Small, Whole]);
        assert_eq!(sizes(Medium, Whole, now), [Medium, Whole]);
        assert_eq!(sizes(Medium, Least, soon), [Medium, Least]);
        assert_eq!(sizes(Medium, Whole, later), [Small, Whole]);
        assert_eq!(sizes(Whole, Least, now), [Whole, Least]);
        assert_eq!(sizes(Whole, Least, later), [Whole, Small]);
    }

    /// They may only be late themselves, but who knows.
    #[test]
    fn a_voice_only_gets_bigger_while_the_server_answers() {
        let mut call = Call::new(5e6, 5e6);
        call.voices = Voices::new(None, call.now);
        call.run(2);
        call.here.room = 0.0;
        assert_eq!(share(&call.run(60), |size| size[1] == Small), 1.0);
        call.here.room = 5e6;
        call.run(20);
        assert_eq!(call.voices.mine(), Medium);
    }

    #[test]
    fn a_slow_line_gets_voices_that_fit() {
        for iphone in [false, true] {
            for (room, fits) in [(200e3, Medium), (150e3, Medium), (115e3, Small), (90e3, Least)] {
                let mut call = Call::new(room, room);
                call.voices = Voices::new(None, call.now);
                call.iphone = iphone;
                call.run(30);
                call.bad = 0;
                let sizes = call.run(180);
                assert!(share(&sizes, |size| *size == [fits; 2]) > 0.6, "{room} {iphone}: {sizes:?}");
                assert!(share(&sizes, |size| size.contains(&Whole)) < 0.1, "{room} {iphone}: {sizes:?}");
                assert!(call.bad < 60, "{room} {iphone}: too late at {} of {} looks", call.bad, sizes.len());
            }
        }
    }

    #[test]
    fn a_slow_line_is_noticed_at_once() {
        let mut call = Call::new(5e6, 5e6);
        call.run(20);
        (call.here.room, call.there.room) = (128e3, 128e3);
        assert!(call.run(3).last().is_some_and(|size| !size.contains(&Whole)));
        // From the beginning of a call as well, although nobody knows then how
        // late the others are.
        for room in [150e3, 128e3, 100e3] {
            let mut call = Call::new(5e6, room);
            assert!(call.run(2).last().is_some_and(|size| size[1] < Whole), "{room}");
        }
        // iPhones ask the server only now and then, but voices always come.
        let mut call = Call::new(5e6, 5e6);
        call.iphone = true;
        call.run(20);
        call.here.room = 128e3;
        assert!(call.run(2).last().is_some_and(|size| size[0] < Whole));
        // Also when they have a slow clock, and a little less comes all the time.
        for only in [[128e3, 5e6], [5e6, 128e3]] {
            let mut call = Call::new(5e6, 5e6);
            call.others[0].slow = 1000;
            call.run(900);
            [call.here.room, call.there.room] = only;
            let size = call.run(3).pop().unwrap();
            assert_eq!(size.map(|size| size == Whole), only.map(|room| room == 5e6), "{only:?}: {size:?}");
        }
    }

    /// Nobody knows exactly how late somebody was who began to talk.
    #[test]
    fn a_little_of_what_an_answer_takes_may_be_theirs() {
        for (longer, much) in [(280, false), (320, true)] {
            let mut call = Call::new(5e6, 5e6);
            call.others[0].muted = true;
            call.run(20);
            call.wait(10);
            call.others[0].muted = false;
            assert!(all_whole(&call.run(20)));
            call.there.takes += Duration::from_millis(longer);
            assert_eq!(call.run(5).last().is_some_and(|size| size[1] < Whole), much, "{longer}");
        }
        // Then nobody knows whether there's room for more either, on both ways.
        for (longer, size) in [(60, Whole), (280, Medium)] {
            let mut call = Call::new(5e6, 5e6);
            call.voices = Voices::new(Some(known_at(call.now, Medium, Medium)), call.now);
            call.others[0].muted = true;
            call.run(20);
            call.wait(10);
            call.others[0].muted = false;
            call.here.takes += Duration::from_millis(longer);
            assert_eq!(call.run(50).last(), Some(&[size; 2]), "{longer}");
        }
    }

    /// As when it has rung for a while, and nobody has looked closely.
    #[test]
    fn whoever_begins_may_be_late_already() {
        let lines = [(128e3, false), (100e3, false), (84e3, false), (128e3, true), (100e3, true)];
        for ((room, iphone), announced) in lines.into_iter().flat_map(|line| [(line, false), (line, true)]) {
            let mut blamed = 0;
            for (wait, calm) in (0..50).flat_map(|wait| [(wait, false), (wait, true)]) {
                let mut call = Call::new(room, 5e6);
                (call.iphone, call.announced) = (iphone, announced);
                call.others[0].muted = true;
                // The looks come at other moments than the counts and answers.
                call.wait(wait);
                call.run(if calm { 20 } else { 2 });
                assert_eq!(call.voices.calm(), calm);
                call.wait(if calm { 50 - wait } else { 0 });
                call.others[0].muted = false;
                call.wait(if calm { wait } else { 0 });
                let sizes = call.run(60);
                assert!(share(&sizes[12..], |size| size[0] == Whole) < 0.03, "{room} {iphone} {wait}: {sizes:?}");
                blamed += usize::from(sizes.iter().any(|size| size[1] < Whole));
            }
            // An iPhone may get a late answer just before it counts what comes.
            assert!(
                blamed <= if iphone { 3 } else { 0 },
                "{room} {iphone} {announced}: {blamed} times it was the own line's fault"
            );
        }
        // Or it's only the answers that are.
        for (iphone, wait) in [(false, 0), (false, 12), (true, 0), (true, 12), (true, 30)] {
            let mut call = Call::new(5e6, 128e3);
            call.iphone = iphone;
            call.others[0].muted = true;
            call.run(2);
            call.wait(wait);
            call.others[0].muted = false;
            let sizes = call.run(60);
            assert_eq!(share(&sizes, |size| size[0] == Whole), 1.0, "{iphone} {wait}: {sizes:?}");
        }
    }

    /// The server's answers go both ways, and the voices one.
    #[test]
    fn only_those_that_go_the_slow_way_get_smaller() {
        let mut call = Call::new(128e3, 5e6);
        let sizes = call.run(60);
        assert_eq!(share(&sizes, |size| size[1] == Whole), 1.0, "{sizes:?}");
        assert!(share(&sizes[8..], |size| size[0] == Whole) < 0.03, "{sizes:?}");
        let mut call = Call::new(5e6, 128e3);
        let sizes = call.run(60);
        assert_eq!(share(&sizes, |size| size[0] == Whole), 1.0, "{sizes:?}");
        assert!(share(&sizes[8..], |size| size[1] == Whole) < 0.03, "{sizes:?}");
    }

    /// As in a train: everything waits for a moment and then comes at once, the
    /// voices and the server's answers.
    #[test]
    fn the_way_there_isnt_to_blame_when_the_way_here_stands_still() {
        for (room, seconds) in [220e3, 300e3, 1e6].into_iter().flat_map(|room| [1, 2, 3].map(|seconds| (room, seconds)))
        {
            let mut call = Call::new(room, 5e6);
            call.run(20);
            call.here.room = 0.0;
            call.run(seconds);
            call.here.room = room;
            let sizes = call.run(60);
            assert_eq!(share(&sizes, |size| size[1] == Whole), 1.0, "{room}, {seconds} s: {sizes:?}");
        }
    }

    /// The voices may have caught up by the time that's looked at.
    #[test]
    fn an_answer_may_have_waited_with_the_voices() {
        let start = Instant::now();
        let mut voices = Voices::new(Some(known_at(start, Whole, Small)), start);
        let mut packets = 0;
        let mut look = |number: u32, came, took| {
            packets += came;
            let (at, now) = (f64::from(number) * 500.0, start + number * LOOK_EVERY);
            let streams = HashMap::from([(1, Stream { sound: true, at, packets, ..Stream::default() })]);
            voices.look(&Look { streams, answer: (number.into(), took), ..Look::default() }, None, now);
            voices.mine()
        };
        let sizes: Vec<_> = (1..=80).map(|number| look(number, 25, 40.0)).collect();
        assert_eq!(sizes[78..], [Small, Medium], "more is being tried");
        assert_eq!([look(81, 5, 40.0), look(82, 45, 440.0), look(83, 25, 40.0)], [Medium; 3]);
        // It was the way there if they were in time.
        assert_eq!([look(84, 25, 40.0), look(85, 25, 440.0)], [Medium, Least]);
    }

    #[test]
    fn voices_are_whole_again_once_theres_room() {
        let mut call = Call::new(128e3, 128e3);
        call.run(60);
        (call.here.room, call.there.room) = (5e6, 5e6);
        // It has been tried in vain once.
        call.run(180);
        assert!(all_whole(&call.run(600)));
    }

    #[test]
    fn a_line_may_stand_still_for_a_moment_once_a_size_has_worked() {
        let (now, well, late) = (Instant::now(), seen(0.0, 0.0), seen(200.0, 0.0));
        let sizes = |seen: &[(u64, Seen)]| {
            let mut way = Way::new(Some(learnt(Medium)), now);
            let size = |(seconds, seen): &(u64, Seen)| {
                way.look(seen, true, Whole, now + Duration::from_secs(*seconds));
                way.size
            };
            seen.iter().map(size).collect::<Vec<_>>()
        };
        assert_eq!(sizes(&[(39, well), (40, well), (50, late)]), [Medium, Whole, Least]);
        assert_eq!(sizes(&[(39, well), (40, well), (60, well), (61, late)]), [Medium, Whole, Whole, Whole]);
    }

    #[test]
    fn what_works_says_nothing_about_bigger_ones() {
        let (now, well) = (Instant::now(), seen(0.0, 0.0));
        let mut way = Way::new(Some(learnt(Least)), now);
        let sizes = [39, 40, 60, 79, 80].map(|seconds| {
            way.look(&well, true, Whole, now + Duration::from_secs(seconds));
            way.size
        });
        assert_eq!(sizes, [Least, Small, Small, Small, Medium]);
    }

    #[test]
    fn a_try_in_vain_doesnt_cost_much() {
        let (now, well, late) = (Instant::now(), seen(0.0, 0.0), seen(100.0, 0.0));
        let sizes = |size, seen: &[(u64, Seen)]| {
            let mut way = Way::new(Some(learnt(size)), now);
            let size = |(half_seconds, seen): &(u64, Seen)| {
                way.look(seen, true, Whole, now + Duration::from_millis(500 * half_seconds));
                way.size
            };
            seen.iter().map(size).collect::<Vec<_>>()
        };
        let looks = [(80, well), (81, late), (82, late), (83, well), (84, well), (85, well), (163, well)];
        assert_eq!(sizes(Medium, &looks), [Whole, Least, Least, Least, Medium, Medium, Medium]);
        assert_eq!(sizes(Small, &looks), [Medium, Least, Least, Least, Small, Small, Small]);
        assert_eq!(sizes(Least, &looks), [Small, Least, Least, Least, Least, Least, Least]);
        // Once more, after two minutes.
        assert_eq!(sizes(Least, &[(80, well), (81, late), (320, well), (321, well)]), [Small, Least, Least, Small]);
        // What was back may turn out to be too much as well.
        let (much, on) = (seen(250.0, 0.0), [(80, well), (81, late), (83, well)]);
        let looks: Vec<_> =
            on.into_iter().chain([(86, much), (87, much), (90, well), (97, well), (98, well)]).collect();
        assert_eq!(sizes(Medium, &looks), [Whole, Least, Medium, Medium, Least, Least, Small, Small]);
    }

    /// The looks at which voices that go this way were bigger than this again.
    fn tries(sizes: &[[Voice; 2]], way: usize, fits: Voice) -> Vec<usize> {
        (1..sizes.len()).filter(|look| sizes[look - 1][way] <= fits && sizes[*look][way] > fits).collect()
    }

    /// Each time they're late for a moment.
    #[test]
    fn what_was_too_much_isnt_tried_all_the_time() {
        let mut call = Call::new(115e3, 5e6);
        call.run(20);
        call.bad = 0;
        let sizes = call.run(1200);
        let tried = tries(&sizes, 0, Small);
        assert!((4..=6).contains(&tried.len()), "{tried:?}");
        assert!(share(&sizes, |size| size[0] > Small) < 0.01, "{sizes:?}");
        assert!(call.bad <= tried.len() + 1, "too late at {} looks", call.bad);
        // Once it has worked, that's forgotten.
        call.here.room = 5e6;
        call.run(400);
        call.here.room = 115e3;
        call.run(20);
        assert!(!tries(&call.run(60), 0, Small).is_empty());
    }

    /// Above all on an iPhone, which asks the server only now and then.
    #[test]
    fn what_only_just_doesnt_fit_takes_a_while_to_show() {
        for iphone in [false, true] {
            let mut call = Call::new(5e6, 205e3);
            call.iphone = iphone;
            call.run(20);
            let sizes = call.run(1200);
            let tried = tries(&sizes, 1, Medium);
            assert!((4..=6).contains(&tried.len()), "{iphone}: {tried:?}");
            assert!(share(&sizes, |size| size[1] == Medium) > 0.9, "{iphone}: {sizes:?}");
        }
    }

    /// As with a mobile plan that's used up: some networks throw away what's too
    /// much, rather than let it wait.
    #[test]
    fn a_size_that_only_gets_lost_is_too_much_as_well() {
        for iphone in [false, true] {
            let mut call = Call::new(150e3, 150e3);
            call.iphone = iphone;
            // Not three packets of a whole voice.
            (call.here.queue, call.there.queue) = (1e4, 1e4);
            call.run(20);
            let sizes = call.run(1200);
            for way in [0, 1] {
                let tried = tries(&sizes, way, Medium);
                assert!((4..=6).contains(&tried.len()), "{iphone} {way}: {tried:?}");
                assert!(share(&sizes, |size| size[way] == Whole) < 0.02, "{iphone} {way}: {sizes:?}");
            }
        }
    }

    #[test]
    fn looking_now_and_then_is_enough_while_all_is_well() {
        let mut call = Call::new(5e6, 5e6);
        call.run(9);
        assert!(!call.voices.calm(), "it may still turn out to be slow");
        call.run(2);
        assert!(call.voices.calm());
        for only in [[true, false], [false, true]] {
            if only[0] {
                call.here.room = 128e3
            } else {
                call.there.room = 128e3
            }
            call.run(2);
            assert!(!call.voices.calm(), "{only:?}: it gets late");
            (call.here.room, call.there.room) = (5e6, 5e6);
            call.run(400);
            assert!(call.voices.calm(), "{only:?}: all is well again");
        }
        for loses in [(5, u32::MAX), (u32::MAX, 5)] {
            (call.here.loses, call.there.loses) = loses;
            call.run(1);
            assert!(!call.voices.calm(), "{loses:?}: some gets lost");
            (call.here.loses, call.there.loses) = (u32::MAX, u32::MAX);
            call.run(400);
            assert!(call.voices.calm(), "{loses:?}: all is well again");
        }
    }

    #[test]
    fn pictures_give_way_before_voices() {
        let mut call = Call::new(128e3, 5e6);
        call.pictures = Some(Most::Whole);
        assert!(all_whole(&call.run(30)));
        call.pictures = None;
        assert_eq!(share(&call.run(2), |size| size[0] == Whole), 1.0, "they may still be in the way");
        assert!(call.run(10).last().is_some_and(|size| size[0] < Whole));
        for iphone in [false, true] {
            // The own voice doesn't get smaller while there are own pictures.
            let mut call = Call::new(5e6, 128e3);
            (call.iphone, call.films) = (iphone, 15_000);
            assert!(all_whole(&call.run(30)), "{iphone}");
            // Hardly any go out while nothing moves in them.
            call.films = 6_000;
            assert!(call.run(3).last().is_some_and(|size| size[1] < Whole), "{iphone}");
            // It does get bigger beside them once there's room.
            call.films = 15_000;
            assert!(share(&call.run(60), |size| size[1] < Whole) > 0.9, "{iphone}");
            call.there.room = 5e6;
            call.run(60);
            assert!(all_whole(&call.run(30)), "{iphone}");
        }
    }

    #[test]
    fn voices_get_bigger_beside_pictures() {
        for (others, iphone) in [(1, false), (1, true), (4, false), (4, true)] {
            let mut call = Call::with(others, 5e6, 5e6);
            call.voices = Voices::new(None, call.now);
            (call.iphone, call.pictures, call.films, call.room) = (iphone, Some(Most::Whole), 200_000, 500e3);
            call.run(50);
            assert!(all_whole(&call.run(30)), "{others} {iphone}");
        }
        // There's no room for a medium one: that's noticed before the pictures
        // have to give way, and the one from before is back at once.
        let mut call = Call::new(115e3, 5e6);
        call.voices = Voices::new(None, call.now);
        call.pictures = Some(Most::Whole);
        let sizes = call.run(60);
        assert_eq!(share(&sizes, |size| size[0] == Least), 0.0);
        let tried = sizes.iter().filter(|size| size[0] == Medium).count();
        assert!((1..12).contains(&tried), "for {tried} looks: {sizes:?}");
        assert_eq!(call.bad, 0);
        // The same goes for one's own, also when they're only counted at every
        // other look.
        for iphone in [false, true] {
            let mut call = Call::new(5e6, 115e3);
            call.voices = Voices::new(None, call.now);
            (call.iphone, call.films) = (iphone, 15_000);
            let sizes = call.run(60);
            assert!(sizes.iter().any(|size| size[1] == Medium), "{iphone}: {sizes:?}");
            assert_eq!(share(&sizes, |size| size[1] == Least), 0.0, "{iphone}: {sizes:?}");
        }
    }

    /// Pictures that begin just then may leave less room than that.
    #[test]
    fn after_a_try_in_vain_voices_get_as_big_as_pictures_let_them() {
        let (now, well, late) = (Instant::now(), seen(0.0, 0.0), seen(300.0, 0.0));
        let mut way = Way::new(Some(learnt(Medium)), now);
        let sizes = [(40, well, Whole), (41, late, Whole), (42, well, Small), (43, well, Small), (44, well, Small)]
            .map(|(seconds, seen, most)| {
                way.look(&seen, true, most, now + Duration::from_secs(seconds));
                way.size
            });
        assert_eq!(sizes, [Whole, Least, Small, Small, Small]);
    }

    #[test]
    fn what_pictures_dont_leave_room_for_isnt_tried_any_more() {
        let (now, well, late) = (Instant::now(), seen(0.0, 0.0), seen(150.0, 0.0));
        let mut way = Way::new(Some(learnt(Medium)), now);
        let sizes = [(40, well, Whole), (41, well, Medium), (42, late, Medium)].map(|(seconds, seen, most)| {
            way.look(&seen, false, most, now + Duration::from_secs(seconds));
            way.size
        });
        assert_eq!(sizes, [Whole, Medium, Medium], "it's the pictures that are too much");
    }

    /// Of many voices above all: they'd take most of it.
    #[test]
    fn voices_leave_room_for_pictures() {
        for (most, alone, several) in
            [(Most::Half, Whole, Medium), (Most::Quarter, Medium, Small), (Most::Few, Small, Small)]
        {
            for (others, size) in [(1, alone), (4, several)] {
                let mut call = Call::with(others, 5e6, 5e6);
                call.pictures = Some(most);
                assert_eq!(share(&call.run(60)[1..], |sizes| *sizes == [size, Whole]), 1.0, "{most:?} {others}");
                call.pictures = Some(Most::Whole);
                call.run(20);
                assert!(all_whole(&call.run(10)), "{most:?} {others}: there's room again");
            }
            // Whoever comes and says nothing takes nothing of it.
            let mut call = Call::with(2, 5e6, 5e6);
            call.pictures = Some(most);
            (call.others[1].left, call.others[1].muted) = (true, true);
            call.run(10);
            call.others[1].left = false;
            assert_eq!(share(&call.run(10), |sizes| *sizes == [alone, Whole]), 1.0, "{most:?}");
            // Nor does whoever is muted after a while.
            let mut call = Call::with(4, 5e6, 5e6);
            call.pictures = Some(most);
            call.run(10);
            call.others[1..].iter_mut().for_each(|other| other.muted = true);
            call.run(15);
            assert_eq!(share(&call.run(10), |sizes| *sizes == [alone, Whole]), 1.0, "{most:?}");
        }
        // One's own beside one's own.
        for iphone in [false, true] {
            let mut call = Call::new(5e6, 5e6);
            (call.iphone, call.films, call.room) = (iphone, 40_000, 390e3);
            let sizes = call.run(60);
            assert_eq!(share(&sizes[1..], |size| *size == [Whole, Medium]), 1.0, "{iphone}: {sizes:?}");
            call.films = 0;
            call.run(10);
            assert!(all_whole(&call.run(10)), "{iphone}: there are none any more");
            for room in [0.0, 410e3] {
                (call.films, call.room) = (40_000, room);
                assert!(all_whole(&call.run(10)), "{iphone} {room}");
            }
        }
    }

    /// However little of them goes out: a whole voice would take the rest as well.
    #[test]
    fn ones_own_voice_leaves_room_for_ones_own_pictures() {
        for iphone in [false, true] {
            let mut call = Call::new(5e6, 5e6);
            (call.iphone, call.films) = (iphone, 1_000);
            let sizes = [390e3, 110e3, 90e3, 190e3, 210e3, 590e3, 610e3, 410e3, 390e3].map(|room| {
                call.room = room;
                call.run(10);
                let sizes = call.run(10);
                assert_eq!(share(&sizes, |size| *size == [Whole, sizes[0][1]]), 1.0, "{iphone} {room}: {sizes:?}");
                sizes[0][1]
            });
            assert_eq!(sizes, [Medium, Medium, Small, Small, Medium, Medium, Whole, Whole, Medium], "{iphone}");
            // They may only have to wait.
            call.films = 0;
            assert_eq!(share(&call.run(8), |size| size[1] == Medium), 1.0, "{iphone}");
            call.run(10);
            assert!(all_whole(&call.run(10)), "{iphone}: there are none any more");
        }
    }

    /// Smaller voices here wouldn't help them.
    #[test]
    fn somebody_elses_slow_line_doesnt_count() {
        for (others, iphone) in [(1, false), (2, false), (2, true)] {
            let mut call = Call::with(others, 5e6, 5e6);
            call.iphone = iphone;
            call.others[0].slow = 2;
            assert!(all_whole(&call.run(120)), "{others} {iphone}");
            if others > 1 {
                (call.others[0].slow, call.others[0].loses) = (u32::MAX, 2);
                assert!(all_whole(&call.run(120)), "{others} {iphone}: it gets lost");
            }
        }
    }

    #[test]
    fn whoever_is_muted_isnt_late() {
        for (others, iphone) in [(1, false), (2, false), (1, true), (2, true)] {
            let mut call = Call::with(others, 5e6, 5e6);
            call.iphone = iphone;
            for round in 0..25 {
                // At any moment between two looks.
                call.wait(round);
                call.others[0].muted = true;
                assert!(all_whole(&call.run(3)), "{others} {iphone} {round}");
                call.wait(24 - round);
                call.others[0].muted = false;
                assert!(all_whole(&call.run(10)), "{others} {iphone} {round}");
            }
        }
    }

    /// Nor is somebody who has just been heard of, at any moment between two looks.
    #[test]
    fn whoever_begins_isnt_late() {
        for (iphone, begins) in [false, true].into_iter().flat_map(|iphone| (0..50).map(move |begins| (iphone, begins)))
        {
            let mut call = Call::new(5e6, 5e6);
            (call.iphone, call.announced) = (iphone, false);
            call.others[0].muted = true;
            call.wait(50 + begins);
            call.others[0].muted = false;
            assert!(all_whole(&call.run(10)), "{iphone} {begins}");
        }
    }

    /// Nobody knows how late somebody is who's muted, or has left.
    #[test]
    fn whoever_is_silent_doesnt_say_that_all_is_well() {
        for (left, loses) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut call = Call::with(2, 5e6, 5e6);
            call.run(20);
            (call.others[0].muted, call.others[0].left) = (!left, left);
            call.run(20);
            (call.here.room, call.here.loses) = if loses { (5e6, 4) } else { (128e3, u32::MAX) };
            assert!(call.run(5).last().is_some_and(|size| size[0] < Whole), "{left} {loses}");
        }
    }

    /// A bigger one would come late as soon as somebody says something again.
    #[test]
    fn voices_dont_get_bigger_while_nobody_talks() {
        for iphone in [false, true] {
            let mut call = Call::new(115e3, 5e6);
            call.iphone = iphone;
            assert_eq!(call.run(30).last(), Some(&[Small, Whole]), "{iphone}");
            call.others[0].muted = true;
            assert_eq!(share(&call.run(600), |size| size[0] == Small), 1.0, "{iphone}");
        }
    }

    #[test]
    fn somebody_elses_slow_line_doesnt_hide_ones_own() {
        for (here, iphone) in [(true, false), (false, false), (true, true), (false, true)] {
            let mut call = Call::with(2, 5e6, 5e6);
            call.iphone = iphone;
            call.others[0].slow = 2;
            call.run(20);
            if here {
                call.here.room = 200e3
            } else {
                call.there.room = 128e3
            }
            call.run(10);
            let way = usize::from(!here);
            assert!(share(&call.run(60), |size| size[way] == Whole) < 0.05, "{here} {iphone}");
        }
    }

    /// Something else had to be done first, or another microphone was taken.
    #[test]
    fn a_computer_may_catch_its_breath() {
        let mut call = Call::new(5e6, 5e6);
        for _ in 0..10 {
            call.run(20);
            call.others[0].muted = true;
            call.wait(20);
            call.others[0].muted = false;
            assert!(all_whole(&call.run(20)));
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
        for iphone in [false, true] {
            let mut call = Call::new(5e6, 5e6);
            call.iphone = iphone;
            call.run(30);
            (call.here.loses, call.there.loses) = (5, 5);
            assert_eq!(call.run(5).last(), Some(&[Small; 2]), "{iphone}: that's noticed soon");
        }
        // One in a while is what the copies in the next packets are for.
        let mut call = Call::new(5e6, 5e6);
        (call.here.loses, call.there.loses) = (20, 20);
        assert!(all_whole(&call.run(300)));
        // And one hiccup is over at once.
        let mut call = Call::new(5e6, 5e6);
        call.run(30);
        (call.here.loses, call.there.loses) = (1, 1);
        call.wait(30);
        (call.here.loses, call.there.loses) = (u32::MAX, u32::MAX);
        assert!(all_whole(&call.run(30)));
    }

    /// Each time somebody talks again, nobody knows for a moment how late they
    /// are.
    #[test]
    fn whoever_mutes_now_and_then_gets_whole_as_well() {
        for iphone in [false, true] {
            let mut call = Call::new(5e6, 5e6);
            call.voices = Voices::new(None, call.now);
            call.iphone = iphone;
            let sizes: Vec<_> = (0..20)
                .flat_map(|time| {
                    call.others[0].muted = false;
                    let sizes = call.run(8 + time % 5);
                    call.others[0].muted = true;
                    call.run(6 + time % 7);
                    sizes
                })
                .collect();
            let whole = share(&sizes[sizes.len() / 2..], |size| size[0] == Whole);
            assert!(whole > 0.95, "{whole}, {iphone}");
        }
    }

    /// As on a busy Wi-Fi: the copies in the next packets make up for it.
    #[test]
    fn a_voice_gets_whole_although_a_little_gets_lost() {
        let mut call = Call::new(5e6, 5e6);
        call.voices = Voices::new(None, call.now);
        (call.here.loses, call.there.loses) = (16, 16);
        call.run(60);
        assert!(all_whole(&call.run(60)));
    }

    /// As from the Wi-Fi to mobile data.
    #[test]
    fn another_way_to_the_server_may_take_longer() {
        for iphone in [false, true] {
            let mut call = Call::new(5e6, 5e6);
            call.iphone = iphone;
            call.changes_to("one", Duration::from_millis(20));
            call.run(60);
            call.changes_to("another", Duration::from_millis(400));
            assert!(all_whole(&call.run(60)), "{iphone}");
            // It's looked after like the one before.
            (call.here.room, call.there.room) = (128e3, 128e3);
            assert!(call.run(15).last().is_some_and(|size| !size.contains(&Whole)), "{iphone}");
        }
    }

    /// As in a train.
    #[test]
    fn the_same_way_may_take_longer_from_now_on() {
        let mut call = Call::new(5e6, 5e6);
        call.run(100);
        (call.here.takes, call.there.takes) = (Duration::from_millis(400), Duration::from_millis(400));
        call.run(240);
        assert!(all_whole(&call.run(600)));
    }

    /// As when they've joined again.
    #[test]
    fn a_voice_may_be_counted_anew() {
        let mut call = Call::new(5e6, 5e6);
        call.run(30);
        call.others[0].came.packets = 0;
        assert!(all_whole(&call.run(30)));
        call.here.room = 128e3;
        assert!(call.run(5).last().is_some_and(|size| size[0] < Whole));
        // One's own, and one's own pictures.
        let mut call = Call::new(5e6, 5e6);
        call.films = 15_000;
        call.run(30);
        call.sent = Sent::default();
        assert!(all_whole(&call.run(30)));
    }

    #[test]
    fn the_next_call_knows_that_its_slow() {
        // However often bigger ones have been too much.
        for seconds in [50, 700] {
            let mut call = Call::new(115e3, 115e3);
            call.run(seconds);
            let known = call.voices.known(call.now);
            let mut next = Call::new(115e3, 115e3);
            next.voices = Voices::new(Some(known), next.now);
            let sizes = next.run(60);
            assert_eq!(share(&sizes[..70], |size| *size == [Small; 2]), 1.0, "{seconds}: {sizes:?}");
            assert!(sizes[70..].iter().any(|size| size.contains(&Medium)), "{seconds}: it may be faster by now");
            assert_eq!(next.bad, 0);
        }
        // And for each way.
        let mut call = Call::new(115e3, 5e6);
        call.run(55);
        let next = Voices::new(Some(call.voices.known(call.now)), call.now);
        assert_eq!([next.theirs(), next.mine()], [Small, Whole]);
    }

    /// Nobody has answered, or it was over as soon as somebody did. So the next
    /// one does as well as the first on a line that nobody knows.
    #[test]
    fn a_call_in_which_nothing_was_learnt_doesnt_hold_the_next_one_up() {
        // After how many looks theirs are medium and whole, and one's own.
        let after = |known| {
            let mut next = Call::new(5e6, 5e6);
            next.voices = Voices::new(known, next.now);
            let sizes = next.run(100);
            let first = |way: usize, size| sizes.iter().position(|sizes| sizes[way] >= size).unwrap();
            [first(0, Medium), first(0, Whole), first(1, Medium), first(1, Whole)]
        };
        let unknown = after(None);
        for (rings, talk) in [(3, 0), (30, 0), (60, 0), (0, 3), (30, 3)] {
            let mut call = Call::new(5e6, 5e6);
            call.voices = Voices::new(None, call.now);
            call.others[0].left = true;
            call.run(rings);
            call.others[0].left = false;
            call.run(talk);
            let after = after(Some(call.voices.known(call.now)));
            assert!(
                after.iter().zip(unknown).all(|(after, unknown)| *after <= unknown),
                "it rang for {rings} s, then {talk} s: {after:?}, and {unknown:?} on a line that nobody knows"
            );
        }
    }

    /// Nothing gets bigger while nobody knows how late it is. On the way here
    /// that's so whenever somebody goes on talking. On the way there it means
    /// that answers were late, so from then on all has to be well for a while.
    #[test]
    fn doubts_count_for_longer_on_the_way_there() {
        let now = Instant::now();
        let nothing_failed = Learnt { size: Small, failed: Default::default() };
        let voices = Voices::new(Some(Known { at: now, here: nothing_failed, there: nothing_failed }), now);
        let doubts = Seen { late: [0.0, A_LITTLE_LATE], lost: 0.0 };
        for (mut way, after) in [(voices.here, Duration::ZERO), (voices.there, AFTER[0])] {
            let until = now + 2 * AFTER[0];
            assert!(!way.look(&doubts, true, Whole, until));
            let just_before = until + after.saturating_sub(Duration::from_millis(1));
            assert_eq!(way.look(&seen(0.0, 0.0), true, Whole, just_before), after.is_zero());
            assert_eq!(way.look(&seen(0.0, 0.0), true, Whole, until + after), !after.is_zero());
        }
    }

    #[test]
    fn the_least_isnt_made_bigger_by_a_loss() {
        let (now, seen) = (Instant::now(), seen(0.0, 0.2));
        let mut way = Way::new(Some(learnt(Least)), now);
        assert!(!(1..10).any(|look| way.look(&seen, true, Whole, now + look * LOOK_EVERY)));
    }

    #[test]
    fn what_an_answer_takes_is_measured_against_the_last_minutes() {
        let now = Instant::now();
        let mut answers = Answers::new(now);
        let mut late = |count, took, seconds| {
            assert!(answers.look((count, took), now + Duration::from_secs(seconds)));
            answers.late
        };
        assert_eq!(late(1, 40.0, 1), 0.0);
        assert_eq!(late(2, 900.0, 50), 860.0);
        assert_eq!(late(3, 900.0, 61), 860.0);
        assert_eq!(late(4, 900.0, 122), 0.0);
        assert!(!answers.look((4, 40.0), now + Duration::from_secs(123)));
    }

    /// What an encoder has after each of these: a size that's wanted, or a look.
    fn encoder(takes_off: impl Fn(usize) -> u32, steps: &[Option<u32>]) -> Vec<u32> {
        encoder_of(Told::new(64_000, AROUND), takes_off, steps)
    }

    fn encoder_of(mut told: Told, takes_off: impl Fn(usize) -> u32, steps: &[Option<u32>]) -> Vec<u32> {
        let (mut knows, mut has) = (told.told, told.told);
        let step = |(number, wanted): (usize, &Option<u32>)| {
            let tell = match wanted {
                Some(bits) => told.want(*bits),
                None => told.has(has),
            };
            if let Some(tell) = tell.filter(|tell| *tell != knows) {
                knows = tell;
                has = tell.saturating_sub(takes_off(number)).max(LEAST_BITS);
            }
            has
        };
        steps.iter().enumerate().map(step).collect()
    }

    #[test]
    fn an_encoder_gets_what_its_to_have() {
        let (small, whole) = (Some(20_000), Some(64_000));
        assert_eq!(
            encoder(|_| 8_000, &[None, whole, small, None, None, whole]),
            [64_000, 64_000, 20_000, 20_000, 20_000, 64_000]
        );
        // It may take off nothing at all, or a lot more, and that's known then.
        assert_eq!(encoder(|_| 0, &[small, None, None, whole]), [28_000, 20_000, 20_000, 64_000]);
        assert_eq!(
            encoder(|_| 24_000, &[small, None, None, None, whole]),
            [LEAST_BITS, 16_000, 20_000, 20_000, 64_000]
        );
        // Another network in the middle of the call.
        let takes_off = |step| if step < 2 { 8_000 } else { 31_200 };
        assert_eq!(
            encoder(takes_off, &[small, None, Some(12_000), None, None, None, None, small]),
            [20_000, 20_000, LEAST_BITS, LEAST_BITS, 12_800, 12_000, 12_000, 20_000]
        );
    }

    /// What it's to be told then is what it was published with: no news.
    #[test]
    fn an_encoder_gets_less_although_its_told_the_same_number() {
        let steps = [Some(12_000), None, None, Some(20_000)];
        assert_eq!(encoder_of(Told::new(20_000, AROUND), |_| 8_000, &steps), [12_001, 12_001, 12_001, 20_000]);
    }

    /// It takes a phone up to a second to look again.
    #[test]
    fn a_phones_encoder_soon_has_what_its_to_have() {
        let after =
            |around| encoder_of(Told::new(20_000, AROUND_ON_PHONES), move |_| around, &[Some(12_000), None, None]);
        assert_eq!(after(48 * 400), [12_000; 3], "UDP");
        assert_eq!(after(60 * 400), [7_200, 12_000, 12_000], "TCP");
        assert_eq!(after(68 * 400), [LEAST_BITS, 16_000, 12_000], "UDP with the longer addresses");
    }

    #[test]
    fn an_encoder_thats_made_anew_has_just_what_was_told() {
        let mut told = Told::new(64_000, AROUND);
        assert_eq!(told.want(20_000), Some(28_000));
        assert_eq!(told.has(28_000), Some(20_000));
        assert_eq!(told.has(12_000), Some(28_000));
        assert_eq!(told.has(20_000), None);
        assert_eq!(told.has(0), None, "nobody knows");
        assert_eq!(told.has(64_000), Some(20_000), "that was before");
    }

    /// As on a network that has more around each packet than most.
    #[test]
    fn an_encoder_may_have_less_from_the_beginning() {
        let mut told = Told::new(64_000, AROUND);
        assert_eq!(told.want(64_000), None);
        assert_eq!(told.has(44_800), Some(83_200));
        assert_eq!(told.has(64_000), None);
        assert_eq!(told.want(20_000), Some(39_200));
        assert_eq!(told.want(20_000), None);
    }

    fn people(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    fn asking_for(size: Voice) -> Vec<u8> {
        Asks::default().say(size, &people(&["you"]), Instant::now()).unwrap()
    }

    fn sized(asks: &mut Asks, mine: Voice, others: &[String], now: Instant) -> Voice {
        asks.mine = mine;
        asks.size(others, now)
    }

    #[test]
    fn a_voice_is_as_big_as_everybody_has_room_for() {
        let (mut asks, before) = (Asks::default(), Instant::now());
        let (bob, both, now) = (people(&["bob"]), people(&["bob", "kim"]), before + NEW_FOR);
        sized(&mut asks, Whole, &both, before);
        assert_eq!(sized(&mut asks, Whole, &both, now), Whole);
        assert_eq!(sized(&mut asks, Small, &bob, now), Small, "there's no room on the way there");
        asks.heard("bob", &asking_for(Small), now);
        assert_eq!(sized(&mut asks, Whole, &bob, now), Small);
        assert_eq!(sized(&mut asks, Least, &bob, now), Least);
        asks.heard("bob", &asking_for(Least), now);
        assert_eq!(sized(&mut asks, Whole, &bob, now), Least);
        asks.heard("kim", &asking_for(Small), now);
        assert_eq!(sized(&mut asks, Whole, &both, now), Small, "in a group nobody sounds that dull");
        assert_eq!(sized(&mut asks, Least, &both, now), Least);
        // They say it again while they need it.
        assert_eq!(sized(&mut asks, Whole, &both, now + HEARD_FOR), Whole);
    }

    /// They have to take in a lot while they join.
    #[test]
    fn whoever_has_just_come_gets_small_voices_until_they_say_something() {
        let (mut asks, now) = (Asks::default(), Instant::now());
        let after = |millis| now + Duration::from_millis(millis);
        let (bob, both) = (people(&["bob"]), people(&["bob", "kim"]));
        assert_eq!(sized(&mut asks, Whole, &bob, now), Small);
        assert_eq!(sized(&mut asks, Least, &bob, after(500)), Least, "no bigger than there's room for here");
        assert_eq!(sized(&mut asks, Whole, &bob, after(4_900)), Small);
        assert_eq!(sized(&mut asks, Whole, &bob, after(5_000)), Whole, "an older version says nothing");
        assert_eq!(sized(&mut asks, Whole, &both, after(60_000)), Small);
        asks.heard("kim", &asking_for(Whole), after(60_500));
        assert_eq!(sized(&mut asks, Whole, &both, after(60_500)), Whole);
        // Whoever comes back may have another line.
        assert_eq!(sized(&mut asks, Whole, &bob, after(70_000)), Whole);
        assert_eq!(sized(&mut asks, Whole, &both, after(71_000)), Small);
        assert_eq!(sized(&mut asks, Whole, &[], after(72_000)), Whole);
        assert_eq!(sized(&mut asks, Whole, &bob, after(73_000)), Small);
    }

    /// Another version may know other sizes, or say something else altogether.
    #[test]
    fn whatever_is_said_is_understood() {
        let (before, bob) = (Instant::now(), people(&["bob"]));
        for (said, size) in [
            (r#"{"voice":64}"#, Whole),
            (r#"{"voice":100,"more":true}"#, Whole),
            (r#"{"voice":32}"#, Medium),
            (r#"{"voice":31}"#, Small),
            (r#"{"voice":20}"#, Small),
            (r#"{"voice":19}"#, Least),
            (r#"{"voice":0}"#, Least),
            (r#"{"voice":-1}"#, Whole),
            ("hello", Whole),
        ] {
            let (mut asks, now) = (Asks::default(), before + NEW_FOR);
            asks.size(&bob, before);
            asks.heard("bob", said.as_bytes(), now);
            assert_eq!(sized(&mut asks, Whole, &bob, now), size, "{said}");
        }
    }

    /// Other versions have to understand it.
    #[test]
    fn its_said_in_words_that_stay_the_same() {
        assert_eq!(TOPIC, "tether.voice");
        let said = Voice::ALL.map(|size| String::from_utf8(asking_for(size)).unwrap());
        assert_eq!(said, [r#"{"voice":12}"#, r#"{"voice":20}"#, r#"{"voice":32}"#, r#"{"voice":64}"#]);
    }

    #[test]
    fn a_word_or_two_may_get_lost() {
        let (mut here, mut there, begin) = (Asks::default(), Asks::default(), Instant::now());
        let (me, you) = (people(&["me"]), people(&["you"]));
        let mut said = 0;
        for look in 0..600 {
            let now = begin + look * LOOK_EVERY;
            if let Some(word) = here.say(Small, &you, now) {
                if said % 3 == 0 {
                    there.heard("me", &word, now);
                }
                said += 1;
            }
            assert_eq!(sized(&mut there, Whole, &me, now), Small, "after {said} words");
        }
        // But whoever says nothing any more doesn't need it.
        assert_eq!(sized(&mut there, Whole, &me, begin + Duration::from_secs(360)), Whole);
    }

    #[test]
    fn its_said_again_while_its_new_and_while_its_needed() {
        let (mut asks, now) = (Asks::default(), Instant::now());
        let (nobody, bob, both) = (people(&[]), people(&["bob"]), people(&["bob", "kim"]));
        // When it's said, looking twice a second.
        let mut said = |wanted, others: &[String], from: u64, to: u64| -> Vec<f64> {
            let looks = (from * 2..to * 2).map(|look| look as f64 / 2.0);
            looks.filter(|at| asks.say(wanted, others, now + Duration::from_secs_f64(*at)).is_some()).collect()
        };
        assert!(said(Small, &nobody, 0, 5).is_empty());
        assert_eq!(said(Small, &bob, 5, 40), [5.0, 7.0, 9.0, 11.0, 13.0, 23.0, 33.0]);
        // It's new for kim, and for whoever comes back.
        assert_eq!(said(Small, &both, 40, 60), [40.0, 42.0, 44.0, 46.0, 48.0, 58.0]);
        assert!(said(Small, &people(&["kim", "bob"]), 60, 61).is_empty(), "they come in any order");
        assert_eq!(said(Small, &bob, 61, 70), [68.0]);
        assert_eq!(said(Small, &both, 70, 72), [70.0]);
        assert_eq!(said(Least, &both, 72, 73), [72.0]);
        // Whole ones are what everybody sends who hears nothing.
        assert_eq!(said(Whole, &both, 73, 200), [73.0, 75.0, 77.0, 79.0, 81.0]);
        assert!(said(Whole, &bob, 200, 201).is_empty());
        assert_eq!(said(Whole, &both, 201, 202), [201.0]);
    }
}
