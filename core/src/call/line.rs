//! Notices when more pictures come than the connection can take, so that
//! smaller ones are asked for and the voices get through.
//!
//! LiveKit's server (1.13) means to do this by itself, but goes by what
//! changes: a line that's slow from the start is sent everything, and loses
//! half of it.
//!
//! A full line shows in two ways: what comes over it waits longer and longer
//! before it, or, where little may wait, a good part gets lost. An upload that
//! fills the other direction makes the server's answers late as well, but not
//! its reports, which only come one way, nor the voices. The answers and the
//! voices tell within a second or so, the reports only every three.

use std::{
    collections::{HashMap, VecDeque},
    time::{Duration, Instant},
};

/// The most that's asked for of every video.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Most {
    Nothing,
    /// A quarter of the size, and only every other picture.
    Few,
    Quarter,
    Half,
    #[default]
    Whole,
}

impl Most {
    fn less(self) -> Self {
        match self {
            Self::Whole => Self::Half,
            Self::Half => Self::Quarter,
            Self::Quarter => Self::Few,
            Self::Few | Self::Nothing => Self::Nothing,
        }
    }

    fn more(self) -> Self {
        match self {
            Self::Nothing => Self::Few,
            Self::Few => Self::Quarter,
            Self::Quarter => Self::Half,
            Self::Half | Self::Whole => Self::Whole,
        }
    }
}

/// What has come of one track so far.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stream {
    pub sound: bool,
    pub bytes: u64,
    pub packets: u64,
    pub lost: i64,
    /// How many reports the server has sent with it, and how long the last one
    /// was on its way, in milliseconds. The clocks differ, so only changes
    /// mean anything.
    pub report: Option<(u64, f64)>,
    /// How much of a sound has been played, and for how long each bit of it
    /// would have had to wait to be in time, in milliseconds and all together.
    pub held: (u64, f64),
}

/// A video that's shown, and the biggest size there's a use for.
#[derive(Clone, Copy, Debug)]
pub struct Video {
    pub screen: bool,
    pub wanted: Most,
    /// The shorter side of its pictures now, and of the whole size, if that's
    /// known.
    pub size: i32,
    pub whole: i32,
}

/// What's known of the connection at one moment.
#[derive(Clone, Debug, Default)]
pub struct Look {
    /// By their number (SSRC).
    pub streams: HashMap<u32, Stream>,
    /// Which way to the server is in use, in whatever words: another one takes
    /// another time.
    pub path: String,
    /// How often the server has answered on it whether it's still there, and
    /// how long the last answer took, in milliseconds.
    pub answer: (u64, f64),
    pub videos: Vec<Video>,
}

/// This often to look.
pub const LOOK_EVERY: Duration = Duration::from_millis(500);

/// Looks in a row that count for how much comes and gets lost.
const LOOKS: usize = 3;

/// The server's reports come this often, and so do its answers. If none have
/// for some time, that says something as well.
const REPORT_EVERY: Duration = Duration::from_millis(3_400);
const ANSWER_EVERY: Duration = Duration::from_millis(600);
const NO_ANSWER: Duration = Duration::from_millis(2_900);

/// The least that something takes is forgotten after once or twice this long:
/// clocks drift apart, and connections change.
const STRETCH: Duration = Duration::from_secs(300);

/// How much later than it usually is something may come, in milliseconds. More
/// than this, and it waits before a full line; less will do if some gets lost,
/// too, or if more has just been asked for.
const LATE: f64 = 200.0;
const LATE_ANSWER: f64 = 150.0;
const A_LITTLE_LATE: f64 = 80.0;

/// When both the voices and the answers come this much later than a moment
/// ago, the line is filling up.
const MUCH_LATER: f64 = 150.0;
const MOMENT: Duration = Duration::from_secs(4);
const UP_FOR: Duration = Duration::from_millis(900);

/// The share that may get lost: by itself, and if it's late as well.
const MUCH_LOST: f64 = 0.1;
const SOME_LOST: f64 = 0.03;

/// If what's waiting takes longer than this many seconds to come through,
/// there are no pictures until it has: voices that late are in the way of
/// talking.
const PATIENCE: f64 = 1.5;
const NO_PICTURES_FOR: Duration = Duration::from_secs(8);
/// Until then more of them may come.
const STOPS_WITHIN: Duration = Duration::from_millis(500);

/// After how many seconds to ask for more again, when that has failed never,
/// once, twice … in a row. A bigger picture has to start whole, for everyone.
const AGAIN_AFTER: [u64; 4] = [20, 60, 120, 300];
/// The same if there should be room, as when a game gives way to a page.
const SOON_AFTER: [u64; 4] = [5, 15, 40, 120];

/// More has worked out when it has gone well for this long. At first, little
/// is enough to go back.
const WORKED_AFTER: Duration = Duration::from_secs(30);
const TRYING_FOR: Duration = Duration::from_secs(6);
/// Bigger pictures can take this long to come: the server holds them back for
/// a while when the line was full.
const HELD_BACK_FOR: Duration = Duration::from_secs(60);

/// If no more comes than what went well before, somebody else may be using the
/// line, for a moment mostly. How much more it has to be, for how long to wait
/// then, and how long it takes until it shows that something doesn't go well.
const MORE: f64 = 1.1;
/// Much less than before comes when the line itself has got slower.
const MUCH_LESS: f64 = 0.6;
/// If waiting was no use, wait for twice as long the next time.
const PATIENT_FOR: Duration = Duration::from_secs(3);
const MOST_PATIENT: u32 = 3;
const PATIENT_UNTIL: Duration = Duration::from_secs(300);
/// When others keep the line busy for a moment again and again, as films do,
/// that says nothing about what we ask for.
const REMEMBERED_FOR: Duration = Duration::from_secs(60);
const A_LITTLE_LONGER: Duration = Duration::from_millis(500);
const MOST_PATIENCE: Duration = Duration::from_secs(6);
const NOT_US_FOR: Duration = Duration::from_secs(3);
const SHOWS_WITHIN: Duration = Duration::from_secs(4);

/// By then less has made things better, if it does.
const BETTER_WITHIN: Duration = Duration::from_secs(10);

/// How long to put up with what asking for less doesn't help against.
const PUT_UP_FOR: Duration = Duration::from_secs(300);

/// How long what one call has learnt counts for the next.
const KNOWN_FOR: Duration = Duration::from_secs(1800);

/// What was measured lately and when, the newest first.
#[derive(Default)]
struct Trail(VecDeque<(Instant, f64)>);

impl Trail {
    fn add(&mut self, value: f64, now: Instant) {
        self.0.push_front((now, value));
        self.0.truncate(16);
    }

    fn last(&self) -> Option<f64> {
        self.0.front().map(|(_, value)| *value)
    }

    /// The least of what was measured in the moment before the last `newest`.
    fn least_before(&self, newest: usize) -> Option<f64> {
        let (last, _) = self.0.front()?;
        let before = self.0.iter().skip(newest).take_while(|(at, _)| *last - *at <= MOMENT);
        before.map(|(_, value)| *value).min_by(f64::total_cmp)
    }

    /// It's less than the time before.
    fn falls(&self) -> bool {
        self.0.len() > 1 && self.0[0].1 < self.0[1].1
    }

    /// It was as much two seconds ago, or more.
    fn stays(&self) -> bool {
        self.0.front().is_some_and(|(last, now)| {
            let before = self.0.iter().find(|(at, _)| *last - *at >= Duration::from_secs(2));
            before.is_some_and(|(_, before)| *now > before * 0.85)
        })
    }
}

/// How much later than it could something comes.
struct Delay {
    count: u64,
    at: Instant,
    /// When it last came no later than a moment before.
    on_time: Instant,
    /// The least it took, in this stretch of time and in the one before.
    least: [f64; 2],
    stretch: Instant,
    late: Trail,
    /// How late it is now and then while all is well.
    usually: f64,
}

impl Delay {
    fn new(now: Instant) -> Self {
        Self {
            count: 0,
            at: now,
            on_time: now,
            least: [f64::INFINITY; 2],
            stretch: now,
            late: Trail::default(),
            usually: 0.0,
        }
    }

    fn come(&mut self, (count, took): (u64, f64), now: Instant) {
        if count == self.count {
            return;
        }
        if now - self.stretch >= STRETCH {
            self.least = [f64::INFINITY, self.least[0]];
            self.stretch = now;
        }
        self.least[0] = self.least[0].min(took);
        self.late.add(took - self.least[0].min(self.least[1]), now);
        if self.late.least_before(1).is_none_or(|usual| self.now() - usual < MUCH_LATER) {
            self.on_time = now;
        }
        // Forgotten within half a minute.
        self.usually *= 0.9f64.powf((now - self.at).as_secs_f64() / 3.0);
        (self.count, self.at) = (count, now);
    }

    /// Only what comes from now on counts.
    fn forget(&mut self, now: Instant) {
        (self.late, self.at, self.on_time) = (Trail::default(), now, now);
    }

    /// The same for how long it takes at least.
    fn begin_anew(&mut self, now: Instant) {
        *self = Self { count: self.count, ..Self::new(now) };
    }

    fn well(&mut self, now: Instant) {
        if self.at == now {
            // A line that fills up slowly isn't what's usual.
            self.usually = self.usually.max(self.now()).min(LATE_ANSWER);
        }
    }

    fn now(&self) -> f64 {
        self.late.last().unwrap_or(0.0)
    }

    /// How late the next answer already is.
    fn overdue(&self, now: Instant) -> f64 {
        (now - self.at).saturating_sub(ANSWER_EVERY).as_secs_f64() * 1e3
    }

    /// It has gone up a lot, and stays up, or nothing comes at all. After a
    /// break everything comes at once, and what was sent last is on time.
    fn is_up(&self, now: Instant) -> bool {
        now - self.on_time >= UP_FOR
    }
}

/// What has come since the look before.
#[derive(Clone, Copy, Default)]
struct Bit {
    seconds: f64,
    sound: u64,
    video: u64,
    packets: u64,
    lost: u64,
}

impl Bit {
    /// Bits a second that came.
    fn rate(&self) -> f64 {
        8.0 * (self.sound + self.video) as f64 / self.seconds.max(0.1)
    }
}

/// How the line does.
#[derive(Clone, Copy, Debug, Default)]
pub struct State {
    /// Bits a second that come.
    pub sound: f64,
    pub video: f64,
    /// The share that gets lost, and whether that's so all the time: one
    /// hiccup loses as much as a full line does.
    pub lost: f64,
    much_lost: bool,
    some_lost: bool,
    /// How much later than it could everything comes, in milliseconds.
    pub late: f64,
    /// That's more than usual, more than it was a moment ago …
    very_late: bool,
    a_little_late: bool,
    stays_late: bool,
    filling: bool,
    /// Hardly anything gets lost, or has to wait.
    fine: bool,
    /// How many bits a second it carries, if it's full.
    room: f64,
    /// The least and the most that came in each half of the last second. What
    /// had to wait comes in a flash.
    steady: [f64; 2],
    /// Reports and answers should have come long ago, but only the rest does.
    unheard: bool,
}

impl State {
    fn comes(&self) -> f64 {
        self.sound + self.video
    }
}

impl std::fmt::Display for State {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (comes, lost, late) = (self.comes() * 1e-6, self.lost * 100.0, self.late);
        write!(formatter, "{comes:.1} Mbit/s, {lost:.0} % lost, {late:.0} ms late")
    }
}

/// Reads the counters.
struct Gauge {
    looked: Instant,
    path: String,
    streams: HashMap<u32, Stream>,
    bits: VecDeque<Bit>,
    reports: HashMap<u32, Delay>,
    answers: Delay,
    /// How long each voice has to be held back.
    voices: HashMap<u32, Trail>,
}

impl Gauge {
    fn new(now: Instant) -> Self {
        Self {
            looked: now,
            path: String::new(),
            streams: HashMap::new(),
            bits: VecDeque::new(),
            reports: HashMap::new(),
            answers: Delay::new(now),
            voices: HashMap::new(),
        }
    }

    /// Only what comes from now on counts.
    fn forget(&mut self, now: Instant) {
        self.bits.clear();
        self.voices.clear();
        self.answers.forget(now);
        self.reports.values_mut().for_each(|report| report.forget(now));
    }

    fn well(&mut self, now: Instant) {
        self.answers.well(now);
        self.reports.values_mut().for_each(|report| report.well(now));
    }

    /// Nothing if the line is down: what gets lost and is late then says
    /// nothing about how much it takes.
    fn look(&mut self, look: &Look, now: Instant) -> Option<State> {
        let mut bit = Bit { seconds: (now - self.looked).as_secs_f64(), ..Bit::default() };
        self.looked = now;
        for (number, stream) in &look.streams {
            let before = self.streams.get(number).copied().unwrap_or_default();
            let bytes = stream.bytes.saturating_sub(before.bytes);
            *if stream.sound { &mut bit.sound } else { &mut bit.video } += bytes;
            bit.packets += stream.packets.saturating_sub(before.packets);
            bit.lost += u64::try_from(stream.lost - before.lost).unwrap_or(0);
            if let Some(report) = stream.report {
                self.reports.entry(*number).or_insert_with(|| Delay::new(now)).come(report, now);
            }
            if stream.sound {
                let voice = self.voices.entry(*number).or_default();
                let played = stream.held.0.saturating_sub(before.held.0);
                if played > 0 {
                    voice.add((stream.held.1 - before.held.1) / played as f64, now);
                } else if stream.packets > before.packets
                    && let Some((at, held)) = voice.0.front().copied()
                    && now - at < Duration::from_secs(1)
                {
                    // It has run dry: what should be heard by now isn't there.
                    voice.add(held + (now - at).as_secs_f64() * 1e3, now);
                }
            }
        }
        self.reports.retain(|number, _| look.streams.contains_key(number));
        self.voices.retain(|number, _| look.streams.contains_key(number));
        self.streams.clone_from(&look.streams);
        if look.path != self.path {
            self.path.clone_from(&look.path);
            self.answers.begin_anew(now);
            self.reports.values_mut().for_each(|report| report.begin_anew(now));
        }
        self.answers.come(look.answer, now);

        let usual = self.rate(|bit| bit.sound + bit.video) / 8.0 * bit.seconds;
        self.bits.push_back(bit);
        while self.bits.len() > LOOKS {
            self.bits.pop_front();
        }
        let unanswered = now - self.answers.at > NO_ANSWER;
        if ((bit.sound + bit.video) as f64) < usual * 0.1 || (bit.packets == 0 && unanswered) {
            return None;
        }

        let all = |of: fn(&Bit) -> u64| self.bits.iter().map(of).sum::<u64>() as f64;
        let (packets, lost) = (all(|bit| bit.packets), all(|bit| bit.lost));
        let lost = lost / (packets + lost).max(1.0);
        let always = |share: f64| {
            let more = |bit: &Bit| bit.lost as f64 > share * (bit.packets + bit.lost) as f64;
            self.bits.len() == LOOKS && self.bits.iter().all(more)
        };
        // They all come together. A track that has just begun knows least.
        let last = self.reports.values().map(|report| report.at).max().unwrap_or(now);
        let newest = self.reports.values().filter(|report| last - report.at < Duration::from_secs(1));
        let report = newest.max_by(|a, b| a.now().total_cmp(&b.now()));
        let late = report.map_or(0.0, Delay::now);
        let usually = report.map_or(0.0, |report| report.usually);
        // All the voices: one alone may have a slow line at the other end. While
        // nothing comes of one, it's no less late.
        let lately = |held: &&Trail| held.0.front().is_some_and(|(at, _)| now - *at < Duration::from_secs(2));
        let voices = self.voices.values().filter(lately);
        let later = voices.filter_map(|held| Some(held.last()? - held.least_before(1)?));
        let later = later.min_by(f64::total_cmp).unwrap_or(0.0);
        let filling = later >= MUCH_LATER && self.answers.is_up(now);
        // It grows until less is sent.
        let late = if filling { late.max(later * 2.5) } else { late };
        // It hasn't been full for long then.
        let room = if filling { bit.rate() } else { self.rate(|bit| bit.sound + bit.video) };
        Some(State {
            sound: self.rate(|bit| bit.sound),
            video: self.rate(|bit| bit.video),
            lost,
            much_lost: always(MUCH_LOST),
            some_lost: lost >= SOME_LOST && always(SOME_LOST / 3.0),
            late,
            very_late: late >= LATE + usually && self.answers.now() >= LATE_ANSWER + self.answers.usually,
            a_little_late: late >= A_LITTLE_LATE + usually,
            stays_late: report.is_some_and(|report| report.late.stays()) || self.answers.late.stays(),
            filling,
            fine: lost < SOME_LOST && late < A_LITTLE_LATE,
            room,
            steady: {
                let [now, before] = [bit.rate(), self.bits.iter().rev().nth(1).map_or(0.0, Bit::rate)];
                [now.min(before), now.max(before)]
            },
            unheard: unanswered && now - last > REPORT_EVERY,
        })
    }

    /// Bits a second.
    fn rate(&self, of: fn(&Bit) -> u64) -> f64 {
        let seconds: f64 = self.bits.iter().map(|bit| bit.seconds).sum();
        8.0 * self.bits.iter().map(of).sum::<u64>() as f64 / seconds.max(0.1)
    }
}

/// When less was asked for the last time, and how it was before that.
struct Lowered {
    at: Instant,
    /// What was asked for before the first of the steps in a row, and how much
    /// had gone well.
    from: Most,
    went_well: f64,
    before: State,
}

/// More was asked for.
#[derive(Clone, Copy)]
struct Raised {
    /// When, or since when it's there.
    at: Instant,
    /// Whether more has come since than when the line was full. It may not, as
    /// with a page that stands still.
    came: bool,
}

/// No pictures until what's waiting has come through.
struct Stopped {
    since: Instant,
    /// When that should be so, and when it's been long enough anyway.
    until: Instant,
    at_most: Instant,
    /// How late the answers were before it all.
    late: f64,
    /// What to ask for then.
    next: Most,
}

impl Stopped {
    fn is_over(&self, answers: &Delay, now: Instant) -> bool {
        let through = answers.late.last().is_some_and(|late| late - self.late < LATE_ANSWER);
        // An answer waits behind what was there when it was asked for.
        let waited = Duration::from_secs_f64(answers.now() * 1e-3);
        let too_soon_to_tell = answers.at < self.since + STOPS_WITHIN + waited;
        let still_coming = too_soon_to_tell || answers.late.falls() || answers.overdue(now) >= LATE_ANSWER;
        through || now >= self.at_most || (now >= self.until && !still_coming)
    }
}

/// The line is full, or seems to be.
#[derive(Clone, Copy)]
struct Trouble {
    since: Instant,
    /// How late the answers were before that, and how much came.
    late: f64,
    came: f64,
}

/// What a call has learnt about the connection. It's mostly the same one in the
/// next call, or after the connection was lost.
#[derive(Clone, Copy, Debug)]
pub struct Known {
    at: Instant,
    works: Most,
    failed: [usize; 5],
    room: Option<f64>,
    went_well: f64,
}

/// Looks after the connection, twice a second.
pub struct Line {
    gauge: Gauge,
    most: Most,
    stopped: Option<Stopped>,
    /// What comes until then says nothing.
    settling: Option<Instant>,
    lowered: Option<Lowered>,
    /// Since when all has been well.
    well: Instant,
    /// Until it has worked out.
    raised: Option<Raised>,
    /// Since when the pictures have been smaller than what's asked for.
    missing: Option<Instant>,
    /// The most that the line has shown it can take.
    works: Most,
    /// How often in a row it hasn't, for each size.
    failed: [usize; 5],
    /// How much came when the line was full.
    room: Option<f64>,
    /// The most that has come without trouble, and what came just now.
    went_well: f64,
    lately: VecDeque<(Instant, f64)>,
    trouble: Option<Trouble>,
    /// How often it has turned out to be more than a moment, and when last.
    waited: Option<(u32, Instant)>,
    /// Since when the line has been busy, and when it was before and for how
    /// long, until that passed by itself.
    busy: Option<Instant>,
    passed: VecDeque<(Instant, Duration)>,
    /// What asking for less doesn't help against, and until when to put up
    /// with it: the share that's lost, and how late it is.
    put_up_with: Option<(f64, f64, Instant)>,
}

impl Line {
    pub fn new(known: Option<Known>, now: Instant) -> Self {
        let known = known.filter(|known| now - known.at < KNOWN_FOR);
        Self {
            gauge: Gauge::new(now),
            most: known.map_or(Most::Whole, |known| known.works),
            stopped: None,
            settling: None,
            lowered: None,
            well: now,
            raised: None,
            missing: None,
            works: known.map_or(Most::Whole, |known| known.works),
            failed: known.map_or([0; 5], |known| known.failed),
            room: known.and_then(|known| known.room),
            went_well: known.map_or(0.0, |known| known.went_well),
            lately: VecDeque::new(),
            trouble: None,
            waited: None,
            busy: None,
            passed: VecDeque::new(),
            put_up_with: None,
        }
    }

    pub fn most(&self) -> Most {
        self.most
    }

    pub fn known(&self, now: Instant) -> Known {
        let Self { works, failed, room, went_well, .. } = *self;
        Known { at: now, works, failed, room, went_well }
    }

    /// What to ask for from now on, if that's something else, and why.
    pub fn look(&mut self, look: &Look, now: Instant) -> Option<(Most, State)> {
        let before = self.most;
        let Some(mut state) = self.gauge.look(look, now) else {
            // What comes right after that says nothing, either.
            self.settling = Some(now + Duration::from_secs(2));
            return None;
        };
        if let Some(stopped) = &self.stopped {
            if stopped.is_over(&self.gauge.answers, now) {
                self.most = stopped.next;
                self.stopped = None;
                self.well = now;
                self.settle(Duration::from_secs(1), now);
            }
        } else if let Some(until) = self.settling {
            if now >= until {
                self.settling = None;
                self.gauge.forget(now);
            }
        } else {
            let missing = if wanted(&look.videos) == Most::Nothing {
                // Nobody looks.
                true
            } else if are_there(&look.videos, self.most) {
                self.missing = None;
                false
            } else {
                now - *self.missing.get_or_insert(now) < HELD_BACK_FOR
            };
            if missing {
                // What comes says nothing about what's to come.
                self.raised.iter_mut().for_each(|raised| raised.at = now);
                self.well = now;
            }
            if self.is_full(&mut state, now) {
                self.well = now;
                self.full(state, &look.videos, now);
            } else if self.trouble.is_none() {
                self.gauge.well(now);
                self.not_full(&state, &look.videos, now);
            }
        }
        (self.most != before).then_some((self.most, state))
    }

    fn settle(&mut self, time: Duration, now: Instant) {
        self.settling = Some(now + time);
        if let Some(lowered) = &mut self.lowered {
            lowered.at = now + time;
        }
    }

    /// How long the line is busy at times, and then a little: with what
    /// somebody else does, as our pictures were small enough.
    fn patience(&mut self, state: &State, now: Instant) -> Duration {
        let answers = &self.gauge.answers;
        if answers.now().max(answers.overdue(now)) >= A_LITTLE_LATE || state.lost >= SOME_LOST {
            self.busy.get_or_insert(now);
        } else if let Some(since) = self.busy.take() {
            self.passed.push_back((now, now - since));
        }
        while self.passed.pop_front_if(|(at, _)| now - *at >= REMEMBERED_FOR).is_some() {}
        self.passed.iter().map(|(_, long)| *long + A_LITTLE_LONGER).max().unwrap_or_default().min(MOST_PATIENCE)
    }

    /// Whether more comes than there's room for.
    fn is_full(&mut self, state: &mut State, now: Instant) -> bool {
        let patience = self.patience(state, now);
        let busy_for = self.busy.map_or(Duration::ZERO, |since| now - since);
        self.put_up_with.take_if(|(_, _, until)| now >= *until);
        let (lost, late) = self.put_up_with.map_or((0.0, 0.0), |(lost, late, _)| (lost, late));
        let trying = self.raised.is_some_and(|raised| now - raised.at < TRYING_FOR);
        let loses = state.lost > lost && (state.much_lost || (state.some_lost && state.a_little_late));
        let waits = state.late > late
            && if self.lowered.is_some() {
                // It may be getting better.
                state.filling || (state.very_late && state.stays_late)
            } else {
                state.filling || state.very_late || (trying && state.a_little_late)
            };
        // Both can get lost, too, where some of everything does.
        let is = loses || waits || (state.unheard && state.lost < SOME_LOST);
        // The answers show soonest whether it goes on.
        let answers = &self.gauge.answers;
        let later = |trouble: Trouble| (answers.now() - trouble.late).max(answers.overdue(now));
        if !is && !self.trouble.is_some_and(|trouble| later(trouble) >= MUCH_LATER) {
            self.trouble = None;
            self.lately.push_back((now, state.comes()));
            if !state.fine {
                self.lately.clear();
            }
            while let Some((_, came)) = self.lately.pop_front_if(|(at, _)| now - *at >= SHOWS_WITHIN) {
                self.went_well = self.went_well.max(came);
            }
            return false;
        }
        let lately = self.lately.drain(..).map(|(_, came)| came);
        let trouble = *self.trouble.get_or_insert_with(|| Trouble {
            since: now,
            late: answers.late.least_before(0).unwrap_or(0.0),
            came: lately.fold(0.0, f64::max),
        });
        state.late = state.late.max(later(trouble));
        let [least, most] = state.steady;
        if most < trouble.came * MUCH_LESS {
            return true;
        }
        if trying || self.lowered.is_some() || least > self.went_well * MORE {
            return busy_for >= patience;
        }
        self.waited.take_if(|(_, last)| now - *last >= PATIENT_UNTIL);
        let waited = self.waited.map_or(0, |(waited, _)| waited);
        let long = now - trouble.since >= (PATIENT_FOR * (1 << waited)).max(patience);
        if long {
            self.waited = Some(((waited + 1).min(MOST_PATIENT), now));
        }
        long
    }

    /// More comes than there's room for.
    fn full(&mut self, state: State, videos: &[Video], now: Instant) {
        if let Some(Lowered { from, went_well, before, .. }) = &self.lowered
            && state.comes() < 0.7 * before.room
        {
            // Much less comes now. If it's no better, that isn't what fills it.
            let better = |now: f64, before: f64, harmless: f64| now < harmless || now < before * 0.7;
            let fewer_lost = better(state.lost, before.lost, SOME_LOST);
            if !fewer_lost || !better(state.late, before.late, LATE) {
                self.put_up_with = Some((state.lost * 1.5, state.late * 1.5, now + PUT_UP_FOR));
                self.went_well = *went_well;
                if !fewer_lost || before.lost < SOME_LOST {
                    self.most = *from;
                    self.works = *from;
                }
                self.lowered = None;
                self.settle(NOT_US_FOR, now);
                return;
            }
        }
        let asked = self.most.min(wanted(videos));
        if asked == Most::Nothing || (asked == Most::Few && !state.much_lost && state.late < 2.0 * LATE) {
            return;
        }
        // Nothing comes at all, so it isn't that.
        if state.room == 0.0 {
            return;
        }
        let tried = self.raised.take().is_some();
        if tried {
            self.failed[self.most as usize] += 1;
        }

        // What went well until just now, or the next size that fits, going by
        // what they usually take, or by more if it's more now.
        let room = state.room;
        let sent = state.video / (1.0 - state.lost).max(0.05);
        let more = (sent / takes(videos, asked).max(1.0)).max(1.0);
        let mut next = asked.less();
        while !tried && next > Most::Few && state.sound + takes(videos, next) * more > room * 0.85 {
            next = next.less();
        }
        let before = self.lowered.as_ref().map(|lowered| (lowered.from, lowered.went_well));
        let (from, went_well) = before.unwrap_or((self.most, self.went_well));
        self.lowered = Some(Lowered { at: now, from, went_well, before: state });
        self.room = Some(room);
        self.went_well = self.went_well.min(room);
        let late = self.trouble.take().map_or(0.0, |trouble| trouble.late);
        self.busy = None;
        // Without any pictures nobody would know why.
        self.works = next.max(Most::Few);
        self.gauge.forget(now);

        // What's waiting has to come through first.
        let through = |comes: f64| state.late * 1e-3 * room / (room - comes).max(room * 0.1);
        let time = through(state.sound + takes(videos, next) * more);
        if next > Most::Nothing && (state.unheard || time > PATIENCE) {
            let at_most = now + NO_PICTURES_FOR;
            let until = now + Duration::from_secs_f64(through(state.sound) + 0.3);
            let until = if state.unheard { at_most } else { until };
            self.stopped = Some(Stopped { since: now, until, at_most, late, next });
            self.most = Most::Nothing;
        } else {
            self.most = next;
            // How much waits isn't known where it gets lost instead.
            let least = if state.lost >= SOME_LOST { 2.0 } else { 0.5 };
            self.settle(Duration::from_secs_f64((time + 0.5).clamp(least, 3.5)), now);
        }
    }

    /// There may be room for more.
    fn not_full(&mut self, state: &State, videos: &[Video], now: Instant) {
        self.lowered.take_if(|lowered| now.saturating_duration_since(lowered.at) >= BETTER_WITHIN);
        if let Some(room) = &mut self.room
            && state.comes() > *room
        {
            *room = state.comes();
            self.raised.iter_mut().for_each(|raised| raised.came = true);
        }
        if self.raised.is_some_and(|raised| raised.came && now - raised.at >= WORKED_AFTER) {
            self.raised = None;
            self.failed[..=self.most as usize].fill(0);
            self.works = self.most;
        }
        if self.most >= wanted(videos) {
            self.well = now;
            return;
        }
        let more = match takes(videos, self.most) {
            0.0 => 1.0,
            usually => state.video / usually,
        };
        let next = state.sound + takes(videos, self.most.more()) * more;
        let waits = if self.room.is_none_or(|room| next < room * 0.7) { SOON_AFTER } else { AGAIN_AFTER };
        let failed = self.failed[self.most.more() as usize];
        if state.fine && now - self.well >= Duration::from_secs(waits[failed.min(waits.len() - 1)]) {
            self.most = self.most.more();
            self.raised = Some(Raised { at: now, came: self.room.is_none() });
            self.lowered = None;
            self.well = now;
        }
    }
}

fn wanted(videos: &[Video]) -> Most {
    videos.iter().map(|video| video.wanted).max().unwrap_or(Most::Nothing)
}

/// Whether the pictures are as big as they should be if `most` is asked for.
fn are_there(videos: &[Video], most: Most) -> bool {
    let missing = |video: &Video| {
        let part = match most.min(video.wanted) {
            Most::Whole => 1,
            Most::Half => 2,
            _ => 4,
        };
        video.size < video.whole / part * 9 / 10
    };
    most == Most::Nothing || !videos.iter().any(missing)
}

/// Bits a second that these usually take, if at most `most` is asked for. The
/// smaller sizes take a third less where somebody else gets a bigger one.
fn takes(videos: &[Video], most: Most) -> f64 {
    let takes = |video: &Video| {
        let whole = if video.screen { 5.7e6 } else { 1.8e6 };
        match most.min(video.wanted) {
            Most::Whole => whole,
            Most::Half => whole * 0.4,
            Most::Quarter => whole * 0.16,
            Most::Few => whole * 0.1,
            Most::Nothing => 0.0,
        }
    };
    videos.iter().map(takes).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(most: Most) -> Video {
        let size = [0, 270, 270, 540, 1080][most as usize];
        Video { screen: true, wanted: Most::Whole, size, whole: 1080 }
    }

    /// A connection with a voice and a shared game on it.
    struct Net {
        line: Line,
        now: Instant,
        most: Most,
        path: &'static str,
        /// What comes: the server may hold back bigger pictures until then.
        comes: Most,
        held_back: Option<Instant>,
        /// Bits a second that it carries, and how many may wait before it.
        room: f64,
        queue: f64,
        waiting: f64,
        /// The share that gets lost anyway.
        noise: f64,
        /// Whether anybody looks.
        shown: bool,
        /// Whether everybody is muted.
        muted: bool,
        /// The share of what a game takes that this takes.
        moves: f64,
        /// How long the server's answers wait before an upload, and everything
        /// before what somebody else gets, in milliseconds.
        upload: f64,
        others: f64,
        looks: u64,
        /// How long everything has waited lately, and what that makes of the
        /// voice.
        waited: VecDeque<f64>,
        held: (u64, f64),
        /// Bytes and packets that have come, and packets that got lost.
        voice: [f64; 3],
        video: [f64; 3],
        report: (u64, f64),
        answer: (u64, f64),
    }

    impl Net {
        fn new(room: f64, queue: f64) -> Self {
            let now = Instant::now();
            Self {
                line: Line::new(None, now),
                now,
                most: Most::Whole,
                path: "",
                comes: Most::Whole,
                held_back: None,
                room,
                queue,
                waiting: 0.0,
                noise: 0.0,
                shown: true,
                muted: false,
                moves: 1.0,
                upload: 0.0,
                others: 0.0,
                looks: 0,
                waited: VecDeque::new(),
                held: (0, 0.0),
                voice: [0.0; 3],
                video: [0.0; 3],
                report: (0, 0.0),
                answer: (0, 0.0),
            }
        }

        /// What's asked for at each look from now on.
        fn run(&mut self, seconds: u64) -> Vec<Most> {
            (0..seconds * 2).map(|_| self.step()).collect()
        }

        fn step(&mut self) -> Most {
            let seconds = LOOK_EVERY.as_secs_f64();
            if self.most < self.comes || self.held_back.is_none_or(|until| self.now >= until) {
                self.comes = self.most;
            }
            let videos = if self.shown { vec![screen(self.comes)] } else { vec![] };
            let voice = if self.muted { 0.0 } else { 0.2e6 * seconds };
            let video = takes(&videos, self.comes) * self.moves * seconds;
            let sent = (voice + video).max(1e-9);
            let too_much = (self.waiting + sent - (self.room * seconds + self.queue)).max(0.0);
            let lost = (too_much / sent + self.noise).min(1.0);
            let comes = (self.waiting + sent * (1.0 - lost)).min(self.room * seconds);
            self.waiting += sent * (1.0 - lost) - comes;
            for (counts, bits, size) in [(&mut self.voice, voice, 480.0), (&mut self.video, video, 1100.0)] {
                counts[0] += comes * bits / sent / 8.0;
                counts[1] += comes * bits / sent / 8.0 / size;
                counts[2] += lost * bits / 8.0 / size;
            }

            self.now += LOOK_EVERY;
            self.looks += 1;
            if self.room > 0.0 {
                let wait = self.waiting / self.room * 1e3 + self.others;
                if self.looks.is_multiple_of(6) {
                    self.report = (self.report.0 + 1, 5000.0 + wait);
                }
                self.answer = (self.answer.0 + 1, 20.0 + wait + self.upload);
                // In time for what's later than the quickest lately.
                self.waited.push_front(wait);
                self.waited.truncate(4);
                let quickest = self.waited.iter().copied().fold(f64::INFINITY, f64::min);
                let played = 24_000;
                self.held.0 += played;
                self.held.1 += (wait - quickest).max(40.0) * played as f64;
            }
            let stream = |[bytes, packets, lost]: [f64; 3], sound| Stream {
                sound,
                bytes: bytes as u64,
                packets: packets as u64,
                lost: lost as i64,
                report: (self.report.0 > 0).then_some(self.report),
                held: if sound { self.held } else { (0, 0.0) },
            };
            let streams = HashMap::from([(1, stream(self.voice, true)), (2, stream(self.video, false))]);
            let look = Look { streams, path: self.path.into(), answer: self.answer, videos };
            if let Some((most, _)) = self.line.look(&look, self.now) {
                self.most = most;
            }
            self.most
        }
    }

    fn share(asked: &[Most], most: Most) -> f64 {
        asked.iter().filter(|asked| **asked == most).count() as f64 / asked.len() as f64
    }

    #[test]
    fn a_connection_with_room_for_everything_is_left_alone() {
        assert_eq!(share(&Net::new(50e6, 5e6).run(600), Most::Whole), 1.0);
    }

    /// Whether what's too much has to wait or gets lost.
    #[test]
    fn a_slow_connection_soon_gets_what_fits() {
        for (room, fits) in [(4e6, Most::Half), (1.6e6, Most::Quarter), (0.95e6, Most::Few), (0.3e6, Most::Nothing)] {
            for queue in [0.1e6, 2e6] {
                let mut net = Net::new(room, queue);
                let asked = net.run(15);
                assert!(share(&asked[20..], Most::Whole) == 0.0, "{room} {queue}: {asked:?}");
                let asked = net.run(600);
                assert!(share(&asked, fits) > 0.85, "{room} {queue}: {asked:?}");
            }
        }
    }

    /// As from the Wi-Fi to mobile data. The numbers go on from before, or
    /// from whatever they were on that one.
    #[test]
    fn another_way_to_the_server_may_take_longer() {
        for answers in [0, 40, 1_000] {
            let mut net = Net::new(50e6, 5e6);
            net.path = "one";
            net.run(60);
            (net.path, net.others, net.answer.0) = ("another", 250.0, answers);
            assert_eq!(share(&net.run(60), Most::Whole), 1.0, "{answers}");
            // It's looked after like the one before.
            net.room = 1.6e6;
            assert_eq!(net.run(30).last(), Some(&Most::Quarter), "{answers}");
            net.room = 50e6;
            assert_eq!(net.run(180).last(), Some(&Most::Whole), "{answers}");
        }
    }

    #[test]
    fn everything_is_asked_for_again_when_theres_room() {
        let mut net = Net::new(50e6, 2e6);
        net.run(60);
        net.room = 1.6e6;
        assert_eq!(net.run(30).last(), Some(&Most::Quarter));
        net.room = 50e6;
        assert_eq!(net.run(180).last(), Some(&Most::Whole));
    }

    #[test]
    fn the_next_call_knows_that_its_slow() {
        let mut net = Net::new(1.6e6, 2e6);
        net.run(60);
        let known = net.line.known(net.now);
        let mut next = Net::new(1.6e6, 2e6);
        next.line = Line::new(Some(known), next.now);
        next.most = next.line.most();
        assert_eq!(share(&next.run(15), Most::Quarter), 1.0);
        // By tomorrow it may be another one.
        let later = net.now + Duration::from_secs(80_000);
        assert_eq!(Line::new(Some(known), later).most(), Most::Whole);
    }

    #[test]
    fn a_page_doesnt_show_that_theres_room_for_a_game() {
        let mut net = Net::new(1.6e6, 2e6);
        net.run(30);
        net.moves = 0.05;
        assert_eq!(net.run(180).last(), Some(&Most::Whole));
        assert_eq!(net.line.known(net.now).works, Most::Quarter);
        (net.moves, net.room) = (1.0, 50e6);
        net.run(60);
        assert_eq!(net.line.known(net.now).works, Most::Whole);
    }

    #[test]
    fn a_full_upload_is_no_reason() {
        let mut net = Net::new(50e6, 5e6);
        net.run(30);
        net.upload = 1500.0;
        assert_eq!(share(&net.run(120), Most::Whole), 1.0);
    }

    /// Everybody is muted, and the page that's shared stands still.
    #[test]
    fn a_line_isnt_too_slow_for_nothing() {
        for (quiet, late) in [(1, 300.0), (2, 400.0), (5, 1500.0), (30, 400.0)] {
            let mut net = Net::new(50e6, 5e6);
            net.run(30);
            (net.moves, net.muted) = (0.0, true);
            net.run(quiet);
            net.others = late;
            assert_eq!(share(&net.run(60), Most::Whole), 1.0, "{quiet} {late}");
        }
    }

    #[test]
    fn it_shows_at_once_that_a_game_is_too_much() {
        let mut net = Net::new(1.6e6, 2e6);
        net.moves = 0.05;
        assert_eq!(share(&net.run(30), Most::Whole), 1.0);
        net.moves = 1.0;
        assert_ne!(net.run(2).last(), Some(&Most::Whole));
    }

    #[test]
    fn a_bigger_picture_is_judged_once_its_there() {
        let mut net = Net::new(1.6e6, 2e6);
        net.run(12);
        assert_eq!(net.most, Most::Quarter);
        net.held_back = Some(net.now + Duration::from_secs(45));
        let asked = net.run(45);
        assert!(share(&asked, Most::Half) > 0.5 && share(&asked, Most::Whole) == 0.0, "{asked:?}");
        assert!(net.run(3).last() < Some(&Most::Half));
    }

    #[test]
    fn nothing_works_out_while_nobody_looks() {
        let mut net = Net::new(1.6e6, 2e6);
        net.run(12);
        assert_eq!(net.most, Most::Quarter);
        assert!((0..200).any(|_| net.step() == Most::Half));
        // For a few seconds there's room for it.
        net.room = 50e6;
        net.run(5);
        net.shown = false;
        assert_eq!(share(&net.run(600), Most::Half), 1.0);
        assert_eq!(net.line.known(net.now).works, Most::Quarter);
        (net.shown, net.room) = (true, 1.6e6);
        assert!(net.run(5).last() < Some(&Most::Half));
    }

    #[test]
    fn what_somebody_else_does_for_a_moment_is_no_reason() {
        let mut net = Net::new(20e6, 5e6);
        net.run(30);
        for _ in 0..20 {
            net.others = 400.0;
            assert_eq!(share(&net.run(2), Most::Whole), 1.0);
            net.others = 0.0;
            assert_eq!(share(&net.run(6), Most::Whole), 1.0);
        }
    }

    #[test]
    fn a_break_is_no_reason() {
        let mut net = Net::new(50e6, 5e6);
        for _ in 0..5 {
            net.run(40);
            net.room = 0.0;
            net.run(5);
            net.room = 50e6;
        }
        assert_eq!(share(&net.run(30), Most::Whole), 1.0);
    }

    #[test]
    fn smaller_pictures_that_dont_help_get_big_again() {
        let mut net = Net::new(50e6, 5e6);
        net.noise = 0.2;
        net.run(30);
        assert!(share(&net.run(300), Most::Whole) > 0.95);
    }
}
