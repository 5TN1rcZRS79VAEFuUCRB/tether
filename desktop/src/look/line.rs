//! One line, and everybody is on it, one after the other. It sags between the
//! pictures and trembles when somebody talks, and when somebody is pulled at,
//! it takes the neighbours along. This is how it moves, and how it's drawn;
//! the widgets with the pictures (`rope.rs`, and the stage of a call) say
//! where everybody belongs.

use std::{
    collections::HashMap,
    f64::consts::{PI, TAU},
    time::{Duration, Instant},
};

use gtk::{cairo, gdk, graphene, prelude::*};

use super::{
    Hue, Spot,
    colour::{part_at, way},
    knot::hitch,
    moving::{Ink, Moving, Still, along, scale_of},
    was::{self, Look, Was, over},
};

pub type Point = (f64, f64);

/// Where nothing moves, whoever is louder than this has a steady shine, that
/// stays between two words.
const TALKS: f64 = 0.15;
const SHINE: f64 = 0.6;
const PAUSE: Duration = Duration::from_millis(600);

/// On the way to another place they're pulled there like this, and so much of
/// what would stop them right there slows them down: they hardly go past it.
const PULL: f64 = 190.0;
const BRAKE: f64 = 0.86;

/// The knots are painted in so many steps from one colour to the other.
const STEPS: f64 = 16.0;

/// Where somebody belongs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seat {
    /// The middle.
    pub at: Point,
    pub width: f64,
    /// None: it's round.
    pub height: Option<f64>,
    /// The sides where the line comes in and where it goes on, as directions.
    pub into: Point,
    pub out: Point,
}

impl Seat {
    pub fn round(at: Point, width: f64) -> Self {
        Self { at, width, height: None, into: (-1.0, 0.0), out: (1.0, 0.0) }
    }

    /// The line comes from above and goes on below.
    pub fn upright(self) -> Self {
        Self { into: (0.0, -1.0), out: (0.0, 1.0), ..self }
    }

    fn high(&self) -> f64 {
        self.height.unwrap_or(self.width)
    }
}

/// Who's on the line.
#[derive(Debug, Clone, PartialEq)]
pub struct Tied {
    pub id: String,
    pub hue: Option<Hue>,
    /// Not there yet, or somebody still to come: with dots.
    pub away: bool,
}

impl Tied {
    /// How far the line gets to them.
    fn reaches(&self) -> f64 {
        if self.away { 0.0 } else { 1.0 }
    }
}

/// Somebody, and where they are at the moment.
struct Knot {
    who: Tied,
    /// The colours they had, or whoever they were, and how much is left of
    /// those.
    was: Option<(Hue, Gliding)>,
    seat: Seat,
    at: Point,
    speed: Point,
    /// How wide and high they are while they get as large as they'll be.
    size: Option<Point>,
    /// How loud they are, from 0 to 1, and what that's going towards.
    loud: f64,
    louder: f64,
    /// Where nothing moves: when they last said something.
    heard: Option<Instant>,
    /// From 0, when they've just come, to 1.
    grown: f64,
    /// How far the line has got to them and around them, from 0, while it's
    /// only dots, to 1.
    reached: f64,
    /// The pointer is over it, from 0 to 1.
    raised: f64,
    over: bool,
    held: Option<Point>,
    /// On the way to another place than they had.
    moves: bool,
    /// So not all sway alike.
    seed: f64,
    /// Not a person but where the line comes from or goes on to.
    end: bool,
    new: bool,
}

/// A piece of the line between two of them.
#[derive(Default)]
struct Link {
    /// How far its middle is from the straight way.
    off: Point,
    speed: Point,
    /// How long it is without being pulled.
    rest: f64,
    middle: Option<Point>,
    /// It goes around, from one row to the next, and how much it does yet.
    turn: bool,
    turned: Gliding,
    /// Where it's tied to the two while that's not where it belongs.
    sides: Option<[Side; 2]>,
    /// It was there before, as a part of another one.
    whole: bool,
    was: Option<Was>,
    between: (String, String),
}

/// What gets to where it should be without a jerk.
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct Gliding {
    pub(super) at: f64,
    pub(super) speed: f64,
}

impl Gliding {
    pub(super) fn from(at: f64) -> Self {
        Self { at, speed: 0.0 }
    }

    /// Whether it isn't there yet.
    pub(super) fn go_on(&mut self, to: f64, quick: f64, passed: f64) -> bool {
        self.speed += ((to - self.at) * quick * quick - self.speed * 2.0 * quick) * passed;
        self.at += self.speed * passed;
        (to - self.at).abs() > 0.01 || self.speed.abs() > 0.1
    }
}

/// Where a piece is tied to somebody, as a direction from their middle, on the
/// way to where it should be.
#[derive(Debug, Clone, Copy)]
struct Side {
    now: Gliding,
    to: f64,
}

/// From one direction to the other, the short way around.
fn turn(from: f64, to: f64) -> f64 {
    let way = (to - from).rem_euclid(TAU);
    if way > PI { way - TAU } else { way }
}

impl Side {
    /// It goes round them the short way, or `by` there: where the line comes
    /// from, or it would be over their face.
    fn new(from: f64, to: f64, by: Option<f64>) -> Self {
        let short = turn(from, to);
        let passes = |by: f64| ((by - from) * short.signum()).rem_euclid(TAU) <= short.abs();
        let long = short.abs() > PI / 3.0 && by.is_some_and(|by| !passes(by));
        Self { now: Gliding::from(from), to: from + if long { short - TAU.copysign(short) } else { short } }
    }

    /// Whether it isn't there yet.
    fn go_on(&mut self, to: f64, passed: f64) -> bool {
        self.to += turn(self.to, to);
        self.now.go_on(self.to, 15.0, passed)
    }
}

/// How a piece hung when who's on the line changed.
struct Hung {
    sides: (f64, f64),
    turned: f64,
    points: Vec<Point>,
    looks: Vec<Look>,
}

/// A piece whose other end was let go of: it's drawn back.
struct Loose {
    /// Who has it, and at which side.
    who: String,
    side: f64,
    /// From them on.
    points: Vec<Point>,
    looks: Vec<Look>,
    /// How much of it is left.
    left: f64,
}

impl Link {
    /// How far its middle can be from the straight way.
    fn most(&self, from: Point, to: Point) -> f64 {
        40.0 + 0.75 * self.rest.max(length((to.0 - from.0, to.1 - from.1)))
    }
}

/// How everybody is at a moment, for the widget that shows them.
pub struct Place {
    pub at: Point,
    pub width: f64,
    pub height: f64,
    /// 1 when it's as large as it should be.
    pub scale: f64,
    pub loud: f64,
}

pub struct Line {
    knots: Vec<Knot>,
    links: Vec<Link>,
    loose: Vec<Loose>,
    /// How thick it is, and how much longer than the straight way.
    pub thick: f64,
    pub slack: f64,
    /// It doesn't swing further down than to its lower edge.
    floor: bool,
    /// It's getting thicker or thinner.
    swells: bool,
    /// Behind it, for the gaps in the knots.
    ground: gdk::RGBA,
    /// The knots in everybody's colours, as far from one to the other as they
    /// are, for a line that's this thick, on a screen of that scale.
    painted: (f64, f64, HashMap<(Hue, u8), Option<Still>>),
    time: f64,
    size: Point,
}

const START: &str = "\u{1}";
const END: &str = "\u{2}";

pub(super) fn length((x, y): Point) -> f64 {
    x.hypot(y)
}

pub(super) fn mix(a: f64, b: f64, part: f64) -> f64 {
    a + (b - a) * part
}

pub(super) fn point((x, y): Point) -> graphene::Point {
    graphene::Point::new(x as f32, y as f32)
}

impl Line {
    pub fn new(thick: f64, slack: f64, ground: gdk::RGBA) -> Self {
        Self {
            knots: Vec::new(),
            loose: Vec::new(),
            links: Vec::new(),
            thick,
            slack,
            floor: false,
            swells: false,
            ground,
            painted: Default::default(),
            time: 0.0,
            size: (0.0, 0.0),
        }
    }

    /// What's below its lower edge would be cut off.
    pub fn with_floor(self) -> Self {
        Self { floor: true, ..self }
    }

    /// So thick from now on, or, if it doesn't stay, for this moment.
    pub fn set_thick(&mut self, thick: f64, stays: bool) {
        (self.thick, self.swells) = (thick, !stays);
    }

    fn find(&self, id: &str) -> Option<&Knot> {
        self.knots.iter().find(|knot| knot.who.id == id)
    }

    fn find_mut(&mut self, id: &str) -> Option<&mut Knot> {
        self.knots.iter_mut().find(|knot| knot.who.id == id)
    }

    /// It's the same person who has another name from now on: whoever was
    /// waited for is there.
    pub fn rename(&mut self, from: &str, to: &str) {
        let knots = self.knots.iter_mut().map(|knot| &mut knot.who.id);
        let links = self.links.iter_mut().flat_map(|link| [&mut link.between.0, &mut link.between.1]);
        let loose = self.loose.iter_mut().map(|loose| &mut loose.who);
        for id in knots.chain(links).chain(loose).filter(|id| *id == from) {
            to.clone_into(id);
        }
    }

    /// Everybody who should be on it, in their order, where they belong, and
    /// where the line comes from and goes on to. With `calm` they're there at
    /// once.
    pub fn set(
        &mut self,
        size: Point,
        people: &[(Tied, Seat)],
        start: Option<(Point, Option<Hue>)>,
        end: Option<(Point, Option<Hue>)>,
        calm: bool,
    ) {
        self.size = size;
        let first = !self.knots.iter().any(|knot| !knot.end);
        let order: Vec<String> = self.knots.iter().map(|knot| knot.who.id.clone()).collect();
        let hung: Vec<Hung> =
            if first || calm { Vec::new() } else { (0..self.links.len()).map(|at| self.hung(at)).collect() };
        let mut before = std::mem::take(&mut self.knots);
        let mut take = |who: &Tied, seat: &Seat, at: usize| {
            let known = before.iter().position(|knot| knot.who.id == who.id).map(|at| before.swap_remove(at));
            match known {
                Some(mut knot) => {
                    if let Some(hue) = knot.who.hue.filter(|hue| who.hue.is_some_and(|now| now != *hue)) {
                        knot.was = Some((hue, Gliding::from(1.0)));
                    }
                    knot.who = who.clone();
                    knot.moves |= knot.seat.at != seat.at;
                    knot.seat = *seat;
                    knot
                }
                None => Knot {
                    who: who.clone(),
                    was: None,
                    seat: *seat,
                    at: seat.at,
                    speed: (0.0, 0.0),
                    size: None,
                    loud: 0.0,
                    louder: 0.0,
                    heard: None,
                    // One after the other, the first time.
                    grown: if first { -0.16 * at as f64 } else { 0.0 },
                    reached: who.reaches(),
                    raised: 0.0,
                    over: false,
                    held: None,
                    moves: false,
                    seed: at as f64 * 3.7 + 1.0,
                    end: false,
                    new: true,
                },
            }
        };
        let end_of_line = |id: &str, (at, hue): (Point, Option<Hue>)| Knot {
            who: Tied { id: id.into(), hue, away: false },
            was: None,
            seat: Seat::round(at, 0.0),
            at,
            speed: (0.0, 0.0),
            size: None,
            loud: 0.0,
            louder: 0.0,
            heard: None,
            grown: 1.0,
            reached: 1.0,
            raised: 0.0,
            over: false,
            held: None,
            moves: false,
            seed: 0.0,
            end: true,
            new: false,
        };
        let mut knots: Vec<Knot> = start.map(|start| end_of_line(START, start)).into_iter().collect();
        knots.extend(people.iter().enumerate().map(|(at, (who, seat))| take(who, seat, at)));
        knots.extend(end.map(|end| end_of_line(END, end)));
        self.knots = knots;
        let mut old = std::mem::take(&mut self.links);
        self.links = (1..self.knots.len())
            .map(|at| {
                let (a, b) = (&self.knots[at - 1], &self.knots[at]);
                let between = (a.who.id.clone(), b.who.id.clone());
                let turn = !a.end && !b.end && a.seat.out.0 * b.seat.into.0 + a.seat.out.1 * b.seat.into.1 > 0.0;
                let known = old.iter().position(|link| link.between == between).map(|at| old.swap_remove(at));
                let turned = Gliding::from(f64::from(u8::from(turn)));
                let link = known.unwrap_or_else(|| Link { between, turned, ..Link::default() });
                Link { turn, ..link }
            })
            .collect();
        for at in 0..self.links.len() {
            let (from, to) = self.tips(at, true);
            let straight = length((to.0 - from.0, to.1 - from.1));
            self.links[at].rest = straight * if self.links[at].turn { 1.25 } else { self.slack };
        }
        if calm {
            self.calm();
        } else if !hung.is_empty() {
            self.take_over(&order, &hung);
        }
        for knot in &mut self.knots {
            knot.new = false;
        }
    }

    fn hung(&self, at: usize) -> Hung {
        let link = &self.links[at];
        // As most of it is seen.
        let looks = match &link.was {
            Some(was) if was.left() > 0.5 => was.looks.clone(),
            _ => vec![Look {
                from: 0.0,
                to: 1.0,
                colours: self.colours(at, false),
                away: self.knots[at].who.away || self.knots[at + 1].who.away,
            }],
        };
        Hung { sides: self.sides(at, false), turned: link.turned.at, points: self.path(at), looks }
    }

    /// Nothing of the line comes or goes at once: whoever comes between two
    /// is tied into it where it hangs, where somebody goes from between two
    /// it's one piece from then on, and at its ends it's drawn back.
    fn take_over(&mut self, order: &[String], hung: &[Hung]) {
        let now: Vec<Option<usize>> =
            order.iter().map(|id| self.knots.iter().position(|knot| knot.who.id == *id)).collect();
        let stay: Vec<(usize, usize)> = now.iter().enumerate().filter_map(|(at, now)| Some((at, (*now)?))).collect();
        for pair in stay.windows(2) {
            let ((from, a), (to, b)) = (pair[0], pair[1]);
            // In another order, or somebody else is between them now.
            if a >= b || self.knots[a + 1..b].iter().any(|knot| !knot.new) {
                continue;
            }
            let (pieces, count) = (&hung[from..to], b - a);
            let sides = (pieces[0].sides.0, pieces[pieces.len() - 1].sides.1);
            if pieces.len() == 1 && count == 1 {
                if self.links[a].sides.is_none() {
                    self.links[a].sides = Some(self.set_out(a, sides));
                }
                let before = self.links[a].was.take();
                self.links[a].was = Was::bent(&self.points(a, was::PARTS), &pieces[0].points, before);
                continue;
            }
            let path: Vec<Point> = pieces.iter().flat_map(|piece| piece.points.iter().copied()).collect();
            let looks: Vec<_> = pieces.iter().map(|piece| (&piece.points[..], &piece.looks[..])).collect();
            let looks = was::joined(&looks);
            let on = |part: f64| part_of(&path, part);
            for (step, knot) in (1..).zip(&mut self.knots[a + 1..b]) {
                knot.at = on(f64::from(step) / count as f64);
            }
            let turned = if count == 1 { pieces.iter().map(|piece| piece.turned).fold(0.0, f64::max) } else { 0.0 };
            for at in a..b {
                let link = &mut self.links[at];
                (link.whole, link.turned, link.was) = (true, Gliding::from(turned), None);
                (link.off, link.speed) = ((0.0, 0.0), (0.0, 0.0));
                let (one, two) = self.sides(at, false);
                let ends = (if at == a { sides.0 } else { one }, if at + 1 == b { sides.1 } else { two });
                self.links[at].sides = Some(self.set_out(at, ends));
                // Its middle is where the line was there, if it can be.
                let (begins, ends) = ((at - a) as f64 / count as f64, (at + 1 - a) as f64 / count as f64);
                let (is, was) = (self.points(at, 2)[1], on((begins + ends) / 2.0));
                let part = mix(1.0, 0.75, turned);
                self.links[at].off = ((was.0 - is.0) / part, (was.1 - is.1) / part);
                self.keep_in(at);
                // All the rest of it comes from there, too.
                let looks = looks.iter().filter_map(|look| look.within(begins, ends)).collect();
                let was = Was::new(&self.points(at, was::PARTS), |part| on(mix(begins, ends, part)), looks);
                self.links[at].was = Some(was);
            }
        }
        // What was tied to somebody who's gone, or was still to come, at the
        // ends.
        let first = stay.first().filter(|(at, _)| *at > 0).map(|(at, _)| (*at, at - 1, true));
        let last = stay.last().filter(|(at, _)| *at < hung.len()).map(|(at, _)| (*at, *at, false));
        for (who, piece, back) in first.into_iter().chain(last) {
            let Hung { sides, points, looks, .. } = &hung[piece];
            if points.len() < 2 {
                continue;
            }
            let (mut points, mut looks) = (points.clone(), looks.clone());
            if back {
                points.reverse();
                looks.iter_mut().for_each(Look::turn);
            }
            let side = if back { sides.1 } else { sides.0 };
            self.loose.push(Loose { who: order[who].clone(), side, points, looks, left: 1.0 });
        }
    }

    /// From where a piece was tied to the two to where it should be.
    fn set_out(&self, at: usize, (one, two): (f64, f64)) -> [Side; 2] {
        let (a, b, to) = (self.knots[at].seat.at, self.knots[at + 1].seat.at, self.belong(at, false));
        // Around somebody, past the one that's next to them.
        let by = |from: Point, to: Point| self.links[at].turn.then(|| (to.1 - from.1).atan2(to.0 - from.0));
        [Side::new(one, to.0, by(a, b)), Side::new(two, to.1, by(b, a))]
    }

    /// Nothing moves, or not any more.
    pub fn calm(&mut self) {
        for knot in &mut self.knots {
            (knot.loud, knot.louder) = (0.0, 0.0);
        }
        self.settle();
    }

    /// Everything is where it belongs, at once.
    pub fn settle(&mut self) {
        self.knots.iter_mut().for_each(|knot| knot.grown = 1.0);
        self.settle_places();
    }

    /// The same, but whoever has only just come still grows there.
    pub fn settle_places(&mut self) {
        for knot in &mut self.knots {
            knot.at = knot.seat.at;
            knot.speed = (0.0, 0.0);
            knot.size = None;
            knot.reached = knot.who.reaches();
            knot.raised = 0.0;
            knot.held = None;
            knot.moves = false;
            knot.was = None;
        }
        for link in &mut self.links {
            (link.sides, link.turned) = (None, Gliding::from(f64::from(u8::from(link.turn))));
            link.was = None;
        }
        for at in 0..self.links.len() {
            let (from, to) = self.tips(at, false);
            let link = &mut self.links[at];
            link.off = hang(link, from, to);
            link.speed = (0.0, 0.0);
            link.middle = None;
        }
        self.loose.clear();
    }

    /// Where they come to rest.
    pub fn seat(&self, id: &str) -> Option<Seat> {
        self.find(id).map(|knot| knot.seat)
    }

    pub fn place(&self, id: &str) -> Option<Place> {
        self.find(id).map(|knot| Place {
            at: knot.at,
            width: knot.seat.width,
            height: knot.seat.high(),
            scale: knot.scale(),
            loud: if knot.heard.is_some() { SHINE } else { knot.loud },
        })
    }

    /// How wide and high somebody is at the moment, on their way to what
    /// they'll be: the line ends at their edge.
    pub fn set_size(&mut self, id: &str, size: Point) {
        if let Some(knot) = self.find_mut(id) {
            knot.size = Some(size);
        }
    }

    pub fn set_loud(&mut self, id: &str, loud: f64) {
        if let Some(knot) = self.find_mut(id) {
            knot.louder = loud.clamp(0.0, 1.0);
            knot.heard = None;
        }
    }

    /// The same where nothing moves. Returns whether it looks different now.
    pub fn set_talking(&mut self, id: &str, loud: f64, now: Instant) -> bool {
        let Some(knot) = self.find_mut(id) else { return false };
        let before = knot.heard;
        if loud > TALKS {
            knot.heard = Some(now);
        } else if before.is_some_and(|heard| now.duration_since(heard) > PAUSE) {
            knot.heard = None;
        }
        before.is_some() != knot.heard.is_some()
    }

    /// Who's under the pointer. Returns whether it's somebody else than before.
    pub fn set_over(&mut self, id: Option<&str>) -> bool {
        let mut other = false;
        for knot in &mut self.knots {
            let over = Some(knot.who.id.as_str()) == id;
            other |= std::mem::replace(&mut knot.over, over) != over;
        }
        other
    }

    /// What colours somebody had, or whoever they were, and how much is left of
    /// those.
    pub fn was(&self, id: &str) -> Option<(Hue, f64)> {
        self.find(id).and_then(Knot::was)
    }

    /// Hold somebody there, or let go.
    pub fn hold(&mut self, id: &str, at: Option<Point>) {
        if let Some(knot) = self.find_mut(id) {
            knot.held = at;
        }
    }

    /// Somebody gets where they belong in another way: the line goes along.
    pub fn carry(&mut self, id: &str, at: Point) {
        if let Some(knot) = self.find_mut(id) {
            (knot.at, knot.speed) = (at, (0.0, 0.0));
        }
    }

    /// Give the line a push where somebody is.
    pub fn pluck(&mut self, id: &str, power: f64) {
        if let Some(knot) = self.find_mut(id) {
            knot.speed.1 += power * 0.6;
        }
        for link in self.links.iter_mut().filter(|link| link.between.0 == id || link.between.1 == id) {
            link.speed.1 += power;
        }
    }

    /// The pointer went from there to there: what it crossed trembles.
    pub fn crossed(&mut self, from: Point, to: Point) -> bool {
        let side = |a: Point, b: Point, c: Point| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
        let mut any = false;
        for at in 0..self.links.len() {
            let points = self.points(at, 12);
            let hit = points.windows(2).any(|pair| {
                side(from, to, pair[0]) * side(from, to, pair[1]) < 0.0
                    && side(pair[0], pair[1], from) * side(pair[0], pair[1], to) < 0.0
            });
            if hit {
                let link = &mut self.links[at];
                link.speed.0 += ((to.0 - from.0) * 14.0).clamp(-420.0, 420.0);
                link.speed.1 += ((to.1 - from.1) * 14.0).clamp(-420.0, 420.0);
                any = true;
            }
        }
        any
    }

    /// `passed` seconds later; `sway` from 0 to 1 is how much they move by
    /// themselves. Returns whether anything still moves.
    pub fn step(&mut self, passed: f64, sway: f64) -> bool {
        let passed = passed.clamp(0.0, 0.03);
        self.time += passed;
        let time = self.time;
        let mut busy = sway > 0.0;
        // How far each piece is pulled, and where to. While it goes round
        // somebody it's longer than it will be, and pulls at nobody, nor while
        // they get somewhere else.
        let pulls: Vec<(f64, Point)> = (0..self.links.len())
            .map(|at| {
                let (from, to) = self.tips(at, false);
                let way = (to.0 - from.0, to.1 - from.1);
                let far = length(way).max(1.0);
                let gives = self.links[at].sides.is_some() || self.knots[at..=at + 1].iter().any(|knot| knot.moves);
                let pull = if gives { 0.0 } else { (far - self.links[at].rest).max(0.0) };
                (pull, (way.0 / far, way.1 / far))
            })
            .collect();
        for at in 0..self.knots.len() {
            let mut force = (0.0, 0.0);
            // The link before this one ends here, the one after begins here.
            for (link, sign) in [(at.checked_sub(1), -1.0), (Some(at), 1.0)] {
                if let Some((pull, way)) = link.and_then(|link| pulls.get(link)) {
                    force = (force.0 + sign * way.0 * pull * 170.0, force.1 + sign * way.1 * pull * 170.0);
                }
            }
            let knot = &mut self.knots[at];
            if knot.end {
                continue;
            }
            let (mut to, mut stiff, mut damp) = (knot.seat.at, 70.0, 10.0);
            if let Some(held) = knot.held {
                (to, stiff, damp) = (held, 420.0, 34.0);
            } else {
                if knot.moves {
                    (stiff, damp) = (PULL, 2.0 * PULL.sqrt() * BRAKE);
                }
                to.0 += sway * (time * 0.55 + knot.seed).sin() * 3.0;
                to.1 += sway * (time * 0.8 + knot.seed * 1.7).sin() * 4.0 - knot.loud * 3.0;
            }
            force.0 += (to.0 - knot.at.0) * stiff - knot.speed.0 * damp;
            force.1 += (to.1 - knot.at.1) * stiff - knot.speed.1 * damp;
            knot.speed = (knot.speed.0 + force.0 * passed, knot.speed.1 + force.1 * passed);
            knot.at = (knot.at.0 + knot.speed.0 * passed, knot.at.1 + knot.speed.1 * passed);
            // It's there with the voice, and goes a little after it.
            let quick = if knot.louder > knot.loud { 40.0 } else { 9.0 };
            knot.loud += (knot.louder - knot.loud) * (passed * quick).min(1.0);
            knot.grown = (knot.grown + passed * 3.4).min(1.0);
            let (reaches, more) = (knot.who.reaches(), passed * 2.6);
            knot.reached += (reaches - knot.reached).clamp(-more, more);
            let raised = if knot.over { 1.0 } else { 0.0 };
            knot.raised += (raised - knot.raised) * (passed * 18.0).min(1.0);
            if !knot.was.as_mut().is_some_and(|(_, left)| was::goes_on(left, passed)) {
                knot.was = None;
            }
            let far = (knot.at.0 - to.0).abs() + (knot.at.1 - to.1).abs();
            knot.moves &= knot.held.is_none() && (far > 1.0 || knot.speed.0.abs() + knot.speed.1.abs() > 10.0);
            busy |= knot.held.is_some()
                || knot.was.is_some()
                || knot.grown < 1.0
                || knot.reached != reaches
                || knot.loud > 0.02
                || (raised - knot.raised).abs() > 0.02
                || far > 0.15
                || knot.speed.0.abs() + knot.speed.1.abs() > 0.6;
        }
        self.loose.retain_mut(|loose| {
            loose.left -= passed * 4.5;
            loose.left > 0.0
        });
        busy |= !self.loose.is_empty();
        for (at, (pull, _)) in pulls.iter().enumerate() {
            let wanted = self.belong(at, false);
            let link = &mut self.links[at];
            let (turned, quick) = if link.turn { (1.0, 11.0) } else { (0.0, 26.0) };
            busy |= link.turned.go_on(turned, quick, passed);
            if let Some([one, two]) = &mut link.sides {
                let (one, two) = (one.go_on(wanted.0, passed), two.go_on(wanted.1, passed));
                if one || two { busy = true } else { link.sides = None }
            }
            let (from, to) = self.tips(at, false);
            let link = &mut self.links[at];
            let wanted = hang(link, from, to);
            let middle = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
            // It's slow to follow when its ends move, but not flung about while
            // it goes round somebody.
            let slow = if link.sides.is_some() { 0.1 } else { 0.5 };
            if let Some(before) = link.middle {
                link.off.0 -= (middle.0 - before.0).clamp(-30.0, 30.0) * slow;
                link.off.1 -= (middle.1 - before.1).clamp(-30.0, 30.0) * slow;
            }
            link.middle = Some(middle);
            // The more it's pulled the quicker it swings, but not quicker than
            // frames come: that would never end.
            let stiff = (90.0 + pull * 9.0).min(1.0 / (passed * passed).max(1e-6));
            link.speed.0 += ((wanted.0 - link.off.0) * stiff - link.speed.0 * 4.6) * passed;
            link.speed.1 += ((wanted.1 - link.off.1) * stiff - link.speed.1 * 4.6) * passed;
            link.off = (link.off.0 + link.speed.0 * passed, link.off.1 + link.speed.1 * passed);
            if !link.was.as_mut().is_some_and(|was| was.go_on(passed)) {
                link.was = None;
            }
            self.keep_in(at);
            let link = &self.links[at];
            busy |= link.was.is_some() || link.speed.0.abs() + link.speed.1.abs() > 1.0;
        }
        busy
    }

    /// A piece isn't further out than it's long, nor below the lower edge.
    fn keep_in(&mut self, at: usize) {
        let (from, to) = self.tips(at, false);
        let lowest = (self.size.1 - self.thick - (from.1 + to.1) / 2.0).max(0.0);
        let link = &mut self.links[at];
        let (out, most) = (length(link.off), link.most(from, to));
        if out > most {
            let way = (link.off.0 / out, link.off.1 / out);
            link.off = (way.0 * most, way.1 * most);
            let on = (link.speed.0 * way.0 + link.speed.1 * way.1).max(0.0);
            link.speed = (link.speed.0 - way.0 * on, link.speed.1 - way.1 * on);
        }
        if self.floor && !link.turn && link.off.1 > lowest {
            (link.off.1, link.speed.1) = (lowest, link.speed.1.min(0.0));
        }
    }

    /// Whether anything goes so fast that it looks better the more often it's
    /// drawn.
    pub fn is_quick(&self) -> bool {
        let fast = |(x, y): Point, most: f64| x.abs() + y.abs() > most;
        let comes = |knot: &Knot| knot.grown < 1.0 || knot.was.is_some() || knot.reached != knot.who.reaches();
        self.knots.iter().any(|knot| knot.held.is_some() || comes(knot) || fast(knot.speed, 20.0))
            || self.links.iter().any(|link| fast(link.speed, 40.0) || link.sides.is_some() || link.was.is_some())
            || !self.loose.is_empty()
    }

    /// While there isn't all of somebody's ring: how much there is, and from
    /// which side it goes round them, as a direction from their middle.
    pub fn closing(&self, id: &str) -> Option<(f64, f64)> {
        let at = self.knots.iter().position(|knot| knot.who.id == id)?;
        let ring = self.knots[at].halves().1;
        let reached = |other: usize| self.knots[other].reached >= 1.0;
        let before = at.checked_sub(1).filter(|before| reached(*before)).map(|link| self.sides(link, false).1);
        let after = || (at + 1 < self.knots.len()).then(|| self.sides(at, false).0);
        (ring < 1.0).then(|| (ring, before.or_else(after).unwrap_or_default()))
    }

    /// Where a piece should be tied to the two, as directions from their
    /// middles; at `home`, where those belong.
    fn belong(&self, at: usize, home: bool) -> (f64, f64) {
        let (a, b, turn) = (&self.knots[at], &self.knots[at + 1], self.links[at].turn);
        let middle = |knot: &Knot| if home { knot.seat.at } else { knot.at };
        let (from, to) = (middle(a), middle(b));
        let way = (to.0 - from.0, to.1 - from.1);
        // On something round, at the point that's nearest.
        let side = |knot: &Knot, side: Point, way: Point| {
            let (x, y) = if knot.seat.height.is_none() && !turn { way } else { side };
            y.atan2(x)
        };
        (side(a, a.seat.out, way), side(b, b.seat.into, (-way.0, -way.1)))
    }

    /// And where it is.
    fn sides(&self, at: usize, home: bool) -> (f64, f64) {
        match self.links[at].sides {
            Some([one, two]) if !home => (one.now.at, two.now.at),
            _ => self.belong(at, home),
        }
    }

    /// Where a piece begins and ends, at the edges of what it's tied to; at
    /// `home`, where those belong.
    fn tips(&self, at: usize, home: bool) -> (Point, Point) {
        let (one, two) = self.sides(at, home);
        (self.knots[at].edge(one, home), self.knots[at + 1].edge(two, home))
    }

    /// The two points a piece bends towards.
    fn bends(&self, at: usize, from: Point, to: Point) -> (Point, Point) {
        let link = &self.links[at];
        let (a, b) = (&self.knots[at].seat, &self.knots[at + 1].seat);
        let around = || {
            let far = length((to.0 - from.0, to.1 - from.1));
            let room = match a.out.0 {
                out if out > 0.0 => self.size.0 - from.0.max(to.0),
                out if out < 0.0 => from.0.min(to.0),
                _ => f64::MAX,
            };
            let round = (far * 0.7).min((room - 12.0) * 1.33).clamp(16.0, 190.0);
            let within = |x: f64| x.clamp(6.0 - round * 0.3, (self.size.0 - 6.0 + round * 0.3).max(6.0));
            // Around the one that's wider, too.
            let outer = match a.out.0 {
                out if out > 0.0 => (from.0.max(to.0) + round, from.0.max(to.0) + round),
                out if out < 0.0 => (from.0.min(to.0) - round, from.0.min(to.0) - round),
                _ => (from.0, to.0),
            };
            (
                (within(outer.0 + link.off.0), from.1 + a.out.1 * round + link.off.1),
                (within(outer.1 + link.off.0), to.1 + b.into.1 * round + link.off.1),
            )
        };
        let turned = link.turned.at.clamp(0.0, 1.0);
        if turned > 0.995 {
            return around();
        }
        let bend = |part: f64| {
            (mix(from.0, to.0, part) + link.off.0 * 4.0 / 3.0, mix(from.1, to.1, part) + link.off.1 * 4.0 / 3.0)
        };
        let straight = (bend(1.0 / 3.0), bend(2.0 / 3.0));
        if turned < 0.005 {
            return straight;
        }
        let between = |one: Point, two: Point| (mix(one.0, two.0, turned), mix(one.1, two.1, turned));
        let around = around();
        (between(straight.0, around.0), between(straight.1, around.1))
    }

    /// A piece as it's drawn, all of it.
    fn path(&self, at: usize) -> Vec<Point> {
        let (from, to) = self.tips(at, false);
        if self.links[at].was.is_some() || self.knots[at].loud.max(self.knots[at + 1].loud) > 0.02 {
            let far = length((to.0 - from.0, to.1 - from.1));
            return self.points(at, (far / 3.0).clamp(was::PARTS as f64, 170.0) as usize);
        }
        let (one, two) = self.bends(at, from, to);
        along([from, one, two, to])
    }

    /// Points along a piece, with the waves of whoever talks at its ends.
    fn points(&self, at: usize, count: usize) -> Vec<Point> {
        let (from, to) = self.tips(at, false);
        let (one, two) = self.bends(at, from, to);
        let far = length((to.0 - from.0, to.1 - from.1));
        let (a, b) = (&self.knots[at], &self.knots[at + 1]);
        let high = (far / 150.0).clamp(0.25, 1.0);
        let time = self.time;
        let wave = |knot: &Knot, part: f64| {
            let along = part * far;
            let fade = (part * 7.0).min(1.0) * (1.0 - part).max(0.0).powf(0.8);
            let slow = (along * 0.085 - time * 23.0 + knot.seed).sin() * 6.0;
            let fast = (along * 0.16 - time * 37.0 + knot.seed * 2.0).sin() * 3.0;
            knot.loud * fade * (slow + fast) * high
        };
        (0..=count)
            .map(|step| {
                let u = step as f64 / count as f64;
                let v = 1.0 - u;
                let on = |p: f64, q: f64, r: f64, s: f64| {
                    v * v * v * p + 3.0 * v * v * u * q + 3.0 * v * u * u * r + u * u * u * s
                };
                let towards = |p: f64, q: f64, r: f64, s: f64| {
                    3.0 * v * v * (q - p) + 6.0 * v * u * (r - q) + 3.0 * u * u * (s - r)
                };
                let (off_x, off_y) = self.links[at].was.as_ref().map_or((0.0, 0.0), |was| was.off(u));
                let (x, y) = (on(from.0, one.0, two.0, to.0) + off_x, on(from.1, one.1, two.1, to.1) + off_y);
                if a.loud < 0.02 && b.loud < 0.02 {
                    return (x, y);
                }
                let way = (towards(from.0, one.0, two.0, to.0), towards(from.1, one.1, two.1, to.1));
                let far = length(way).max(0.001);
                let beside = wave(a, u) + wave(b, v);
                (x - way.1 / far * beside, y + way.0 / far * beside)
            })
            .collect()
    }

    /// The middle of the piece between those two, how fast it swings, and how
    /// far it's there yet.
    pub fn between(&self, one: &str, other: &str) -> Option<(Point, f64, f64)> {
        let at = self.links.iter().position(|link| {
            let (a, b) = (link.between.0.as_str(), link.between.1.as_str());
            (a, b) == (one, other) || (b, a) == (one, other)
        })?;
        let grown = self.knots[at].grown.min(self.knots[at + 1].grown).clamp(0.0, 1.0);
        Some((self.points(at, 2)[1], self.links[at].speed.0, grown))
    }

    /// Who's next to whom, in order.
    pub fn pairs(&self) -> Vec<(String, String)> {
        self.links.iter().map(|link| link.between.clone()).filter(|(a, b)| a != START && b != END).collect()
    }

    /// What a piece goes through: from what the ring of one of the two is like
    /// where it's tied to that, to what the other's is like there. Or what it
    /// went through before one of them had other colours.
    fn colours(&self, at: usize, before: bool) -> Vec<gdk::RGBA> {
        let (a, b) = (&self.knots[at], &self.knots[at + 1]);
        let hue = |knot: &Knot| knot.was.filter(|_| before).map(|(hue, _)| hue).or(knot.who.hue);
        // Not another colour each time they sway.
        let (one, two) = self.sides(at, self.links[at].sides.is_none());
        let (leaves, comes) = (a.part(one), b.part(two));
        match (hue(a), hue(b)) {
            (Some(one), Some(other)) => way(Spot(one, leaves), Spot(other, comes), true),
            (Some(hue), None) => vec![hue.at(leaves)],
            (None, Some(hue)) => vec![hue.at(comes)],
            (None, None) => vec![gdk::RGBA::WHITE],
        }
    }

    /// The pieces of the line, with whatever else moves, and round what they're
    /// tied to, the knots.
    pub fn draw(&mut self, widget: &impl IsA<gtk::Widget>, snapshot: &gtk::Snapshot, moving: Moving) {
        self.draw_line(widget, snapshot, moving);
        self.draw_knots(widget, snapshot, None);
    }

    pub fn draw_line(&self, widget: &impl IsA<gtk::Widget>, snapshot: &gtk::Snapshot, mut moving: Moving) {
        for loose in &self.loose {
            self.draw_loose(&mut moving, loose);
        }
        for at in 0..self.links.len() {
            self.draw_piece(&mut moving, at);
        }
        moving.show(widget, snapshot);
    }

    /// But for whoever isn't to be seen there at the moment.
    pub fn draw_knots(&mut self, widget: &impl IsA<gtk::Widget>, snapshot: &gtk::Snapshot, hidden: Option<&str>) {
        let (mut thick, scale) = (self.thick, scale_of(widget));
        // Not painted anew for each moment of getting there.
        if self.swells && self.painted.1 == scale {
            thick = self.painted.0;
        }
        if (self.painted.0, self.painted.1) != (thick, scale) {
            self.painted = (thick, scale, HashMap::new());
        }
        let swollen = self.thick / thick;
        for (link, who) in (0..self.links.len()).flat_map(|link| [(link, link), (link, link + 1)]) {
            if hidden.is_some_and(|hidden| hidden == self.knots[who].who.id) {
                continue;
            }
            let Some((Spot(hue, part), at, angle, size)) = self.tied(link, who) else { continue };
            let (ground, step) = (self.ground, (part * STEPS).round());
            let was = self.knots[who].was();
            let (now, before) = over(was.map_or(0.0, |(_, left)| left));
            for (hue, seen) in [(hue, now)].into_iter().chain(was.map(|(hue, _)| (hue, before))) {
                let knot = self.painted.2.entry((hue, step as u8)).or_insert_with(|| {
                    let painted = paint_knot(thick, hue.at(step / STEPS), ground, scale);
                    painted.inspect_err(|error| tracing::debug!("can't paint a knot: {error}")).ok()
                });
                let Some(knot) = knot.as_ref().filter(|_| seen > 0.0) else { continue };
                if seen < 1.0 {
                    snapshot.push_opacity(seen);
                }
                knot.show(snapshot, at, angle, size * swollen);
                if seen < 1.0 {
                    snapshot.pop();
                }
            }
        }
    }

    /// The first part of these, until there, in the colours it had: so much is
    /// seen of what was a line, and of what was only dots.
    fn draw_looks(&self, moving: &mut Moving, points: &[Point], looks: &[Look], until: f64, (line, dots): (f64, f64)) {
        for look in looks.iter().filter(|look| look.from < until) {
            let all = was::part(points, look.from, look.to);
            let ink = Ink::evenly(all[0], all[all.len() - 1], &look.colours);
            let points = if look.to <= until { all } else { was::part(points, look.from, until) };
            if look.away {
                moving.dashes(&points, (0.0, self.thick * 2.6), self.thick, ink.with_alpha(0.5 * dots as f32));
            } else {
                moving.line(points, self.thick, ink.with_alpha(line as f32));
            }
        }
    }

    /// Less and less of it, towards whoever has it.
    fn draw_loose(&self, moving: &mut Moving, loose: &Loose) {
        let Some(knot) = self.find(&loose.who) else { return };
        let (tip, count) = (knot.edge(loose.side, false), loose.points.len() as f64 - 1.0);
        let off = (tip.0 - loose.points[0].0, tip.1 - loose.points[0].1);
        let along = |(at, point): (usize, &Point)| {
            let part = 1.0 - at as f64 / count;
            (point.0 + off.0 * part, point.1 + off.1 * part)
        };
        let points: Vec<Point> = loose.points.iter().enumerate().map(along).collect();
        self.draw_looks(moving, &points, &loose.looks, loose.left * loose.left, (1.0, loose.left));
    }

    fn draw_piece(&self, moving: &mut Moving, at: usize) {
        let (a, b) = (&self.knots[at], &self.knots[at + 1]);
        // It comes from one of them and grows towards the other, who's new.
        let (there, back) = match () {
            () if self.links[at].whole => (1.0, false),
            () if b.end => (a.grown, false),
            () if b.grown < 1.0 => (b.grown + 0.1, false),
            () => (a.grown + 0.1, true),
        };
        let there = there.clamp(0.0, 1.0);
        if there == 0.0 {
            return;
        }
        let (from, to) = self.tips(at, false);
        let mut points = self.path(at);
        if back {
            points.reverse();
        }
        let points = up_to(points, there);
        // To whoever is waited for it's dots, and once they're there the line
        // goes to them.
        let (to_a, to_b) = (a.halves().0, b.halves().0);
        let far = to_a.min(to_b);
        let line = (far > 0.0).then(|| {
            let mut points = points.clone();
            if far < 1.0 && (to_a < to_b) != back {
                points.reverse();
            }
            up_to(points, far)
        });
        // Over what it's like now there's what it was like while one of them
        // had other colours, and over both what it was like with others on it.
        let was = self.links[at].was.as_ref();
        let left = was.map_or(0.0, Was::left);
        let other = a.was().into_iter().chain(b.was()).map(|(_, left)| left).fold(0.0, f64::max);
        let ((under, above), (now, before)) = (over(left), over(other));
        for (earlier, solid, dots) in [(false, now, 1.0 - other), (true, before, other)] {
            let ink = |seen: f64| Ink::evenly(from, to, &self.colours(at, earlier)).with_alpha(seen as f32);
            let (solid, dots) = (solid * under, 0.5 * dots * (1.0 - left));
            if far < 1.0 && dots > 0.0 {
                moving.dashes(&points, (0.0, self.thick * 2.6), self.thick, ink(dots));
            }
            if let Some(line) = line.as_ref().filter(|_| solid > 0.0) {
                moving.line(line.clone(), self.thick, ink(solid));
            }
        }
        if let Some(was) = was {
            self.draw_looks(moving, &points, &was.looks, 1.0, (above, left));
        }
    }

    /// Where a piece meets somebody, it's tied to the ring round them: in the
    /// colour of that, where, which way it's turned, and how large it is.
    fn tied(&self, link: usize, who: usize) -> Option<(Spot, Point, f64, f64)> {
        let knot = &self.knots[who];
        let there = ((knot.grown - 0.75) * 4.0).min(knot.halves().1 * 4.0).min(1.0);
        if knot.end || there <= 0.0 {
            return None;
        }
        let sides = self.sides(link, false);
        let angle = if link == who { sides.0 } else { sides.1 };
        let (at, half) = (knot.edge(angle, false), self.thick / 2.0);
        // The next one passes in front of it.
        if link == who && self.knots[link + 1].covers(at) {
            return None;
        }
        let middle = (at.0 - angle.cos() * half, at.1 - angle.sin() * half);
        let home = self.sides(link, self.links[link].sides.is_none());
        let part = knot.part(if link == who { home.0 } else { home.1 });
        Some((Spot(knot.who.hue?, part), middle, angle, there))
    }
}

/// The knot, with gaps around all its parts.
fn paint_knot(thick: f64, colour: gdk::RGBA, ground: gdk::RGBA, scale: f64) -> Result<Still, cairo::Error> {
    let hitch = hitch(thick, thick);
    let (wide, high) = (thick + 1.2, f64::from(hitch.half));
    let area = (thick * 1.05 + f64::from(hitch.gap), high);
    let area = graphene::Rect::new(-area.0 as f32, -area.1 as f32, area.0 as f32 * 2.0, area.1 as f32 * 2.0);
    Still::new(&area, scale, |cairo| {
        cairo.set_source_color(&ground);
        cairo.rectangle(-wide / 2.0, -high, wide, high * 2.0);
        cairo.fill()?;
        super::stroke(hitch.gap * 2.0).to_cairo(cairo);
        for piece in &hitch.pieces {
            piece.to_cairo(cairo);
            cairo.set_source_color(&ground);
            cairo.stroke_preserve()?;
            cairo.set_source_color(&colour);
            cairo.fill()?;
        }
        Ok(())
    })
}

impl Knot {
    fn was(&self) -> Option<(Hue, f64)> {
        self.was.map(|(hue, left)| (hue, left.at.clamp(0.0, 1.0)))
    }

    /// How much there is of the line to them, and of the ring round them that
    /// comes after that.
    fn halves(&self) -> (f64, f64) {
        let gone = self.reached * (2.0 - self.reached) * 2.0;
        (gone.min(1.0), (gone - 1.0).max(0.0))
    }

    fn scale(&self) -> f64 {
        let grown = self.grown.clamp(0.0, 1.0);
        let round = self.seat.height.is_none();
        let (loud, raised) = if round { (0.03, 0.04) } else { (0.006, 0.008) };
        (1.0 - (1.0 - grown).powi(3)) * (1.0 + self.loud * loud + self.raised * raised)
    }

    /// How far from their first colour to their second the ring round them is
    /// on that side.
    fn part(&self, side: f64) -> f64 {
        let (at, (x, y)) = (self.seat.at, self.edge(side, true));
        part_at((x - at.0, y - at.1), (self.seat.width, self.seat.high()))
    }

    /// Where their edge is in that direction; at `home`, where they belong.
    fn edge(&self, side: f64, home: bool) -> Point {
        let whole = (self.seat.width, self.seat.high());
        let ((x, y), (wide, high)) = if home { (self.seat.at, whole) } else { (self.at, self.size.unwrap_or(whole)) };
        let grown = if home || self.end { 1.0 } else { self.scale() };
        let (wide, high) = (wide / 2.0 * grown, high / 2.0 * grown);
        let (sin, cos) = side.sin_cos();
        // As far as it goes in a ring, or in a tile.
        let far = match self.seat.height {
            _ if wide <= 0.0 || high <= 0.0 => 0.0,
            None => (cos / wide).hypot(sin / high).recip(),
            Some(_) => (cos / wide).abs().max((sin / high).abs()).recip(),
        };
        (x + cos * far, y + sin * far)
    }

    fn covers(&self, (x, y): Point) -> bool {
        let far = |(x, y): Point| length((x - self.at.0, y - self.at.1));
        far((x, y)) < far(self.edge((y - self.at.1).atan2(x - self.at.0), false))
    }
}

/// Where that part of the way is.
fn part_of(path: &[Point], part: f64) -> Point {
    let far = |pair: &[Point]| length((pair[1].0 - pair[0].0, pair[1].1 - pair[0].1));
    let mut left = path.windows(2).map(far).sum::<f64>() * part;
    for pair in path.windows(2) {
        let far = far(pair);
        if left <= far && far > 0.0 {
            return (mix(pair[0].0, pair[1].0, left / far), mix(pair[0].1, pair[1].1, left / far));
        }
        left -= far;
    }
    path.last().copied().unwrap_or_default()
}

/// Only that part of it, from its beginning.
fn up_to(mut points: Vec<Point>, part: f64) -> Vec<Point> {
    let until = part * (points.len() - 1) as f64;
    if let [one, two, ..] = points[until as usize..] {
        points.truncate(until as usize + 1);
        points.push((mix(one.0, two.0, until.fract()), mix(one.1, two.1, until.fract())));
    }
    points
}

/// How far the middle of a piece hangs beside the straight way.
fn hang(link: &Link, from: Point, to: Point) -> Point {
    let way = (to.0 - from.0, to.1 - from.1);
    let far = length(way).max(1.0);
    let sag = (0.375 * far * (link.rest - far)).max(0.0).sqrt();
    if link.turn { (0.0, (sag * 0.2).min(10.0)) } else { (sag * 0.3 * way.1.abs() / far, sag * way.0.abs() / far) }
}

/// Seats on a line that goes to and fro: the first row to the right, the
/// next one back.
#[derive(Debug, Clone, Copy)]
pub struct Rows {
    /// How many in a row.
    pub per: usize,
    /// Room that stays free at the sides, on top and at the bottom.
    pub side: f64,
    pub top: f64,
    pub bottom: f64,
    /// How far they're off the row, so it doesn't look like a table.
    pub uneven: f64,
    /// The most room for each.
    pub cell: f64,
    pub row: f64,
}

impl Default for Rows {
    fn default() -> Self {
        Self { per: 4, side: 0.0, top: 0.0, bottom: 0.0, uneven: 0.0, cell: f64::MAX, row: f64::MAX }
    }
}

impl Rows {
    /// The room for each, and all the seats, `width` still to be said.
    pub fn seats(&self, count: usize, (width, height): Point) -> (Point, Vec<Seat>) {
        let per = self.per.max(1);
        let rows = count.div_ceil(per).max(1);
        let wide = ((width - 2.0 * self.side) / per as f64).min(self.cell);
        let left = (width - wide * per as f64) / 2.0;
        let room = (height - self.top - self.bottom) / rows as f64;
        let high = room.min(self.row);
        let top = self.top + (room - high) * rows as f64 / 2.0;
        let seats = (0..count)
            .map(|at| {
                let (row, column) = (at / per, at % per);
                let back = row % 2 == 1;
                let column = if back { per - 1 - column } else { column };
                let off = [-1.0, 0.8, -0.35, 1.0][at % 4] * self.uneven;
                let place = (left + wide * (column as f64 + 0.5), top + high * (row as f64 + 0.5) + off);
                let seat = Seat::round(place, 0.0);
                if per == 1 {
                    seat.upright()
                } else if back {
                    Seat { into: (1.0, 0.0), out: (-1.0, 0.0), ..seat }
                } else {
                    seat
                }
            })
            .collect();
        ((wide, high), seats)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on_a_line(count: usize) -> Line {
        let mut line = Line::new(5.0, 1.1, gdk::RGBA::BLACK);
        let (_, seats) = Rows { per: 3, ..Rows::default() }.seats(count, (900.0, 500.0));
        let people: Vec<_> = seats
            .into_iter()
            .enumerate()
            .map(|(at, seat)| (Tied { id: at.to_string(), hue: None, away: false }, Seat { width: 100.0, ..seat }))
            .collect();
        line.set((900.0, 500.0), &people, None, None, false);
        line
    }

    fn run(line: &mut Line, seconds: f64) -> bool {
        let mut busy = true;
        for _ in 0..(seconds * 60.0) as usize {
            busy = line.step(1.0 / 60.0, 0.0);
        }
        busy
    }

    #[test]
    fn comes_to_rest_where_everybody_belongs() {
        let mut line = on_a_line(5);
        assert!(!run(&mut line, 8.0), "it never stops");
        for (at, home) in [("0", (150.0, 125.0)), ("2", (750.0, 125.0)), ("3", (750.0, 375.0)), ("4", (450.0, 375.0))] {
            let place = line.place(at).expect("on the line");
            assert!((place.at.0 - home.0).abs() < 0.5 && (place.at.1 - home.1).abs() < 0.5, "{at}: {:?}", place.at);
            assert_eq!(place.scale, 1.0);
        }
        // It hangs down between two next to each other.
        let ((_, y), ..) = line.between("0", "1").expect("tied");
        assert!(y > 135.0, "{y}");
        assert!(line.between("0", "2").is_none());
    }

    #[test]
    fn whoever_is_pulled_at_takes_the_next_along_and_comes_back() {
        let mut line = on_a_line(3);
        run(&mut line, 8.0);
        line.hold("2", Some((880.0, 480.0)));
        run(&mut line, 3.0);
        let pulled = line.place("2").expect("on the line").at;
        assert!(pulled.1 > 380.0, "{pulled:?}");
        let next = line.place("1").expect("on the line").at;
        assert!(next.0 > 455.0 && next.1 > 255.0, "{next:?}");
        line.hold("2", None);
        assert!(!run(&mut line, 8.0));
        let back = line.place("2").expect("on the line").at;
        assert!((back.0 - 750.0).abs() < 0.5 && (back.1 - 250.0).abs() < 0.5, "{back:?}");
    }

    #[test]
    fn whoever_gets_another_place_goes_no_further_than_that() {
        let size = (900.0, 500.0);
        let set = |line: &mut Line, high: f64, width: f64| {
            let tied = |id: &str| Tied { id: id.into(), hue: None, away: false };
            let seat = |at: usize| Seat::round((150.0 + 120.0 * at as f64, high), width);
            let people: Vec<_> =
                ["a", "b", "you"].into_iter().enumerate().map(|(at, id)| (tied(id), seat(at))).collect();
            line.set(size, &people, None, None, false);
        };
        let mut line = Line::new(5.0, 1.1, gdk::RGBA::BLACK).with_floor();
        set(&mut line, 100.0, 90.0);
        run(&mut line, 8.0);
        // From the top to the lower edge, as when somebody shares their screen.
        set(&mut line, 460.0, 40.0);
        let (mut lowest, mut dips) = (0.0_f64, 0.0_f64);
        for step in 0..120 {
            run(&mut line, 1.0 / 60.0);
            let high = ["a", "b", "you"].map(|id| line.place(id).expect("on the line").at.1);
            lowest = high.into_iter().fold(lowest, f64::max);
            dips = all_of(&line).into_iter().map(|(_, y)| y).fold(dips, f64::max);
            assert!(step < 24 || high.into_iter().all(|y| (y - 460.0).abs() < 8.0), "not there yet: {high:?}");
        }
        assert!(lowest < 463.0, "they go down to {lowest}");
        assert!(dips > 470.0 && dips < 498.0, "the line swings down to {dips}");
        // Whoever was pulled at still swings.
        line.hold("b", Some((270.0, 380.0)));
        run(&mut line, 1.0);
        line.hold("b", None);
        let swings = (0..60).map(|_| {
            run(&mut line, 1.0 / 60.0);
            line.place("b").expect("on the line").at.1
        });
        assert!(swings.fold(0.0, f64::max) > 465.0);
        // Only where there's an edge: elsewhere it's drawn below, too.
        let mut free = Line::new(5.0, 1.1, gdk::RGBA::BLACK);
        set(&mut free, 490.0, 40.0);
        run(&mut free, 8.0);
        let lowest = all_of(&free).into_iter().map(|(_, y)| y).fold(0.0, f64::max);
        assert!(lowest > 500.0, "it hangs down to {lowest}");
    }

    /// Those of six seats, in that order, on a line that's been there.
    fn seated(line: &mut Line, who: &[&str]) {
        let (_, seats) = Rows { per: 3, ..Rows::default() }.seats(who.len(), (900.0, 500.0));
        let tied = |id: &&str| Tied { id: (*id).into(), hue: None, away: false };
        let people: Vec<_> =
            who.iter().map(tied).zip(seats.into_iter().map(|seat| Seat { width: 100.0, ..seat })).collect();
        line.set((900.0, 500.0), &people, None, None, false);
    }

    /// All of the line as it's drawn, from the first to the last.
    fn all_of(line: &Line) -> Vec<Point> {
        (0..line.links.len()).flat_map(|at| line.path(at)).collect()
    }

    /// How far the points of one are from the other at most.
    fn off(one: &[Point], other: &[Point]) -> f64 {
        let from_piece = |point: Point, pair: &[Point]| {
            let way = (pair[1].0 - pair[0].0, pair[1].1 - pair[0].1);
            let from = (point.0 - pair[0].0, point.1 - pair[0].1);
            let on = (from.0 * way.0 + from.1 * way.1) / (way.0 * way.0 + way.1 * way.1).max(1e-9);
            let on = on.clamp(0.0, 1.0);
            length((from.0 - way.0 * on, from.1 - way.1 * on))
        };
        let from_other = |point: &Point| other.windows(2).map(|pair| from_piece(*point, pair)).fold(f64::MAX, f64::min);
        one.iter().map(from_other).fold(0.0, f64::max)
    }

    #[test]
    fn whoever_comes_between_two_is_tied_in_where_the_line_hangs() {
        let mut line = Line::new(5.0, 1.1, gdk::RGBA::BLACK);
        // Side by side, and from one row to the next.
        for (before, after) in [
            (&["a", "you"][..], &["a", "b", "you"][..]),
            (&["a", "you"], &["a", "b", "c", "you"]),
            (&["a", "b", "c", "you"], &["a", "b", "c", "d", "you"]),
        ] {
            seated(&mut line, before);
            run(&mut line, 8.0);
            let was = all_of(&line);
            seated(&mut line, after);
            let is = all_of(&line);
            assert!(off(&is, &was) < 1.0 && off(&was, &is) < 1.0, "{after:?}: {} {}", off(&is, &was), off(&was, &is));
            // From there it moves, and comes to rest like any other.
            let mut before = is;
            for _ in 0..90 {
                run(&mut line, 1.0 / 60.0);
                let now = all_of(&line);
                assert!(off(&now, &before) < 50.0, "{after:?}: it jumps by {}", off(&now, &before));
                before = now;
            }
            assert!(!run(&mut line, 8.0), "it never stops");
            let mut other = Line::new(5.0, 1.1, gdk::RGBA::BLACK);
            seated(&mut other, after);
            run(&mut other, 9.0);
            assert!(off(&all_of(&line), &all_of(&other)) < 1.0);
        }
    }

    #[test]
    fn it_goes_round_somebody_past_the_one_beside_them() {
        let up = Some(-PI / 2.0);
        for from in [PI - 0.1, PI, PI + 0.1, -PI + 0.1] {
            let mut side = Side::new(from, 0.0, up);
            let mut over = false;
            while side.go_on(0.0, 1.0 / 60.0) {
                assert!(side.now.at.sin() < 0.2, "from {from} it's below them at {}", side.now.at);
                over |= side.now.at.sin() < -0.9;
            }
            assert!(over && side.now.at.cos() > 0.999, "from {from} to {}", side.now.at);
        }
        // Otherwise the short way, also when where it should be moves on.
        let mut side = Side::new(0.0, -2.5, None);
        for step in 0..120 {
            side.go_on(-2.5 - f64::from(step).min(60.0) / 60.0, 1.0 / 60.0);
            assert!((-3.6..0.01).contains(&side.now.at), "{}", side.now.at);
        }
        assert!((side.now.at + 3.5).abs() < 0.02, "{}", side.now.at);
        // A little is never all the way around.
        assert!((Side::new(0.1, 0.0, up).to).abs() < 1e-9);
    }

    #[test]
    fn where_somebody_goes_the_line_stays_whole() {
        let mut line = Line::new(5.0, 1.1, gdk::RGBA::BLACK);
        for (before, after) in
            [(&["a", "b", "you"][..], &["a", "you"][..]), (&["a", "b", "c", "d", "you"], &["a", "b", "c", "you"])]
        {
            seated(&mut line, before);
            run(&mut line, 8.0);
            let was = all_of(&line);
            seated(&mut line, after);
            // It's one piece that hangs as they did, and goes round as one of
            // them did.
            let (joined, round) = (&line.links[after.len() - 2], if after.len() > 3 { 1.0 } else { 0.0 });
            let off_middle = joined.was.as_ref().map_or(f64::MAX, |was| length(was.off(0.5)));
            assert!((joined.turned.at - round).abs() < 0.01 && off_middle < 1.0, "{after:?}: {off_middle}");
            // It goes on through where they were.
            let is = all_of(&line);
            assert!(off(&is, &was) < 1.5 && off(&was, &is) < 3.0, "{after:?}: {} {}", off(&is, &was), off(&was, &is));
            assert!(line.loose.is_empty());
            let tips = |line: &Line| {
                let all = all_of(line);
                (all[0], all[all.len() - 1])
            };
            let (first, last) = (was[0], was[was.len() - 1]);
            let (one, two) = tips(&line);
            assert!(length((one.0 - first.0, one.1 - first.1)) < 1.0, "{after:?}: {one:?} was {first:?}");
            assert!(length((two.0 - last.0, two.1 - last.1)) < 1.0, "{after:?}: {two:?} was {last:?}");
            let mut before = is;
            for _ in 0..60 {
                run(&mut line, 1.0 / 60.0);
                let now = all_of(&line);
                assert!(off(&now, &before) < 30.0, "{after:?}: it jumps by {}", off(&now, &before));
                before = now;
            }
            assert!(line.links.iter().all(|link| link.was.is_none()));
            assert!(!run(&mut line, 8.0), "it never stops");
            let mut other = Line::new(5.0, 1.1, gdk::RGBA::BLACK);
            seated(&mut other, after);
            run(&mut other, 9.0);
            assert!(off(&all_of(&line), &all_of(&other)) < 1.0);
        }
        // Six, of whom only the first and the last stay: that's further out than
        // a piece between two can be, and it doesn't jump either.
        seated(&mut line, &["a", "b", "c", "d", "e", "you"]);
        run(&mut line, 8.0);
        let was = all_of(&line);
        seated(&mut line, &["a", "you"]);
        assert!(off(&all_of(&line), &was) < 5.0, "it's off by {}", off(&all_of(&line), &was));
        run(&mut line, 1.0 / 60.0);
        assert!(off(&all_of(&line), &was) < 60.0, "it jumps by {}", off(&all_of(&line), &was));
        // Where nothing moves it's there at once.
        line.calm();
        assert!(line.links[0].was.is_none());
    }

    #[test]
    fn it_goes_on_until_nothing_is_left_of_what_it_was_like() {
        let mut line = on_a_line(2);
        assert!(!run(&mut line, 8.0) && !line.is_quick());
        let now = line.points(0, was::PARTS);
        let lower = |part: f64| {
            let (x, y) = part_of(&now, part);
            (x, y + 30.0)
        };
        line.links[0].was = Some(Was::new(&now, lower, Vec::new()));
        while line.links[0].was.is_some() {
            assert!(line.is_quick() && run(&mut line, 1.0 / 60.0) | line.links[0].was.is_none());
        }
    }

    #[test]
    fn a_piece_goes_from_one_side_of_them_to_the_other() {
        // From one row to the next, around the left or the right, or straight on.
        let seat =
            |at: Point, into: f64, out: f64| Seat { into: (into, 0.0), out: (out, 0.0), ..Seat::round(at, 90.0) };
        let left = [seat((300.0, 120.0), 1.0, -1.0), seat((300.0, 380.0), -1.0, 1.0)];
        let right = [seat((600.0, 120.0), -1.0, 1.0), seat((600.0, 380.0), 1.0, -1.0)];
        let straight = [seat((300.0, 450.0), -1.0, 1.0), seat((600.0, 450.0), -1.0, 1.0)];
        let set = |line: &mut Line, size: f64, seats: &[Seat; 2]| {
            let tied = |id: &str| Tied { id: id.into(), hue: None, away: false };
            line.set((size, 500.0), &[(tied("a"), seats[0]), (tied("b"), seats[1])], None, None, false);
        };
        let mut line = Line::new(5.0, 1.1, gdk::RGBA::BLACK);
        set(&mut line, 900.0, &left);
        run(&mut line, 8.0);
        for seats in [&straight, &right, &left, &straight, &left, &right] {
            let mut before = all_of(&line);
            set(&mut line, 900.0, seats);
            let is = all_of(&line);
            assert!(off(&is, &before) < 1.0 && off(&before, &is) < 1.0, "{} {}", off(&is, &before), off(&before, &is));
            for _ in 0..60 {
                run(&mut line, 1.0 / 60.0);
                let now = all_of(&line);
                assert!(off(&now, &before) < 60.0, "it jumps by {}", off(&now, &before));
                before = now;
            }
            assert!(!run(&mut line, 8.0), "it never stops");
            assert!(line.links[0].was.is_none());
        }
        // While the window changes its size, it goes along.
        let mut other = Line::new(5.0, 1.1, gdk::RGBA::BLACK);
        for step in 0..120 {
            let size = 900.0 - 2.0 * f64::from(step);
            set(&mut line, size, &right);
            set(&mut other, size, &right);
            other.settle();
            run(&mut line, 1.0 / 60.0);
        }
        assert!(off(&all_of(&line), &all_of(&other)) < 30.0, "it's off by {}", off(&all_of(&line), &all_of(&other)));
    }

    #[test]
    fn its_colours_do_not_change_at_once_either() {
        let hues: Vec<Hue> = Hue::all().collect();
        let seats = Rows { per: 3, ..Rows::default() }.seats(3, (900.0, 500.0)).1;
        let set = |line: &mut Line, who: &[(&str, usize)]| {
            let tied = |(id, hue): &(&str, usize)| Tied { id: (*id).into(), hue: Some(hues[*hue]), away: false };
            let seat = |at: usize| Seat { width: 100.0, ..seats[at] };
            let people: Vec<_> = who.iter().enumerate().map(|(at, who)| (tied(who), seat(at))).collect();
            line.set((900.0, 500.0), &people, None, None, false);
        };
        let looks =
            |line: &Line, at: usize| line.links[at].was.as_ref().map(|was| was.looks.clone()).unwrap_or_default();
        let mut line = Line::new(5.0, 1.1, gdk::RGBA::BLACK);
        set(&mut line, &[("a", 0), ("b", 1), ("you", 2)]);
        run(&mut line, 8.0);
        let (one, two) = (line.colours(0, false), line.colours(1, false));
        // Somebody goes from between two: both pieces are still seen, and
        // nothing where they were.
        set(&mut line, &[("a", 0), ("you", 2)]);
        let [first, second] = &looks(&line, 0)[..] else { panic!("{:?}", looks(&line, 0)) };
        assert_eq!((&first.colours, &second.colours), (&one, &two));
        assert!(
            first.from == 0.0 && second.to > 0.999 && (0.1..0.3).contains(&(second.from - first.to)),
            "{first:?} {second:?}"
        );
        run(&mut line, 1.0);
        assert!(looks(&line, 0).is_empty());
        // Somebody comes: each piece has its part of the one there was.
        let all = line.colours(0, false);
        set(&mut line, &[("a", 0), ("b", 1), ("you", 2)]);
        let ([first], [second]) = (&looks(&line, 0)[..], &looks(&line, 1)[..]) else { panic!("not one each") };
        assert_eq!((first.colours[0], second.colours[4]), (all[0], all[all.len() - 1]));
        assert_eq!(first.colours[4], second.colours[0]);
        // And goes again at once: most of what's seen is still what it was like
        // before they came, and a little later what it's like with them.
        for (after, colours) in [(0.05, 5), (0.2, one.len())] {
            set(&mut line, &[("a", 0), ("b", 1), ("you", 2)]);
            run(&mut line, after);
            set(&mut line, &[("a", 0), ("you", 2)]);
            assert!(looks(&line, 0).iter().all(|look| look.colours.len() == colours), "{after}: {:?}", looks(&line, 0));
            run(&mut line, 1.0);
        }
        // Who somebody is turns out: only the colours change.
        set(&mut line, &[("a", 0), ("b", 1), ("you", 2)]);
        run(&mut line, 8.0);
        let (was, before) = (all_of(&line), line.colours(0, false));
        line.rename("b", "c");
        set(&mut line, &[("a", 0), ("c", 3), ("you", 2)]);
        assert!(all_of(&line) == was && line.was("c") == Some((hues[1], 1.0)) && line.was("a").is_none());
        let apart =
            |one: &gdk::RGBA, other: &gdk::RGBA| (one.red() - other.red()).abs() + (one.blue() - other.blue()).abs();
        let still = line.colours(0, true);
        assert!(
            still.len() == before.len() && still.iter().zip(&before).all(|(now, before)| apart(now, before) < 0.01)
        );
        assert!(line.colours(0, false).last().zip(still.last()).is_some_and(|(now, before)| apart(now, before) > 0.1));
        assert!(run(&mut line, 0.1) && line.is_quick(), "it stops in the middle of that");
        assert!(line.was("c").is_some_and(|(_, left)| (0.4..0.8).contains(&left)));
        run(&mut line, 0.9);
        assert!(line.was("c").is_none());
        // Where nothing moves it has them at once.
        set(&mut line, &[("a", 0), ("c", 4), ("you", 2)]);
        line.calm();
        assert!(line.was("c").is_none());
        // What's drawn back from the first one who goes begins in the colours
        // that it had at the other end.
        let mut all = line.colours(0, false);
        all.reverse();
        set(&mut line, &[("c", 4), ("you", 2)]);
        assert_eq!(line.loose[0].looks[0].colours, all);
    }

    #[test]
    fn it_is_drawn_back_from_whoever_goes_at_its_end() {
        let mut line = on_a_line(3);
        run(&mut line, 8.0);
        let was = line.points(0, 40);
        let (_, seats) = Rows { per: 3, ..Rows::default() }.seats(2, (900.0, 500.0));
        let tied = |id: &str| Tied { id: id.into(), hue: None, away: false };
        let left = [(tied("1"), Seat { width: 100.0, ..seats[0] }), (tied("2"), Seat { width: 100.0, ..seats[1] })];
        line.set((900.0, 500.0), &left, None, None, false);
        let [loose] = &line.loose[..] else { panic!("{} loose ends", line.loose.len()) };
        assert_eq!(loose.who, "1");
        let (begins, ends) = (loose.points[0], loose.points[loose.points.len() - 1]);
        assert!(length((begins.0 - was[40].0, begins.1 - was[40].1)) < 0.01);
        assert!(length((ends.0 - was[0].0, ends.1 - was[0].1)) < 0.01);
        run(&mut line, 0.3);
        assert!(line.loose.is_empty());
        // Nothing's left of it either where nothing moves.
        line.set((900.0, 500.0), &left[..1], None, None, false);
        assert_eq!(line.loose.len(), 1);
        line.calm();
        assert!(line.loose.is_empty());
    }

    #[test]
    fn it_ends_at_the_edge_while_somebody_gets_larger_or_smaller() {
        let mut line = on_a_line(2);
        run(&mut line, 8.0);
        let (one, _) = line.tips(0, false);
        let middle = line.place("0").expect("on the line").at;
        assert!((length((one.0 - middle.0, one.1 - middle.1)) - 50.0).abs() < 0.01);
        line.set_size("0", (160.0, 160.0));
        let (one, _) = line.tips(0, false);
        assert!((length((one.0 - middle.0, one.1 - middle.1)) - 80.0).abs() < 0.01);
        // Where they belong is another thing.
        let (one, _) = line.tips(0, true);
        let home = line.seat("0").expect("on the line").at;
        assert!((length((one.0 - home.0, one.1 - home.1)) - 50.0).abs() < 0.01);
    }

    #[test]
    fn the_line_goes_to_whoever_has_come_and_then_round_them() {
        let mut line = Line::new(5.0, 1.1, gdk::RGBA::BLACK);
        let (_, seats) = Rows { per: 3, ..Rows::default() }.seats(2, (900.0, 500.0));
        let seat = |at: usize| Seat { width: 100.0, ..seats[at] };
        let tied = |id: &str, away| Tied { id: id.into(), hue: Hue::all().next(), away };
        let put = |line: &mut Line, who: &str, away| {
            line.set((900.0, 500.0), &[(tied(who, away), seat(0)), (tied("you", false), seat(1))], None, None, false);
        };
        put(&mut line, "nobody", true);
        assert!(!run(&mut line, 8.0), "it never stops");
        // Dots all the way, and no knot on theirs.
        assert_eq!(line.closing("you"), None);
        assert!(line.closing("nobody").is_some_and(|(ring, _)| ring == 0.0) && line.tied(0, 0).is_none());
        let was = all_of(&line);
        line.rename("nobody", "b");
        put(&mut line, "b", false);
        // Nobody moves, and it's still dots.
        assert_eq!(all_of(&line), was);
        let (mut line_before, mut ring_before) = line.knots[0].halves();
        assert_eq!((line_before, ring_before), (0.0, 0.0));
        let mut steps = 0;
        while let Some((_, side)) = line.closing("b") {
            assert!(line.is_quick() && run(&mut line, 1.0 / 60.0) | line.closing("b").is_none());
            let (to_them, ring) = line.knots[0].halves();
            assert!(to_them >= line_before && ring >= ring_before && (ring == 0.0 || to_them == 1.0));
            assert!(ring - ring_before < 0.2, "the ring jumps by {}", ring - ring_before);
            // Round them it goes from where it meets them.
            assert!(side.cos() > 0.9, "{side}");
            (line_before, ring_before) = (to_them, ring);
            steps += 1;
        }
        assert!((18..30).contains(&steps), "{steps}");
        assert!(line.tied(0, 0).is_some());
        assert!(!run(&mut line, 8.0), "it never stops");
        // And back, when they've lost their connection.
        line.rename("b", "nobody");
        put(&mut line, "nobody", true);
        assert_eq!(line.closing("nobody"), None);
        run(&mut line, 0.1);
        assert!(line.closing("nobody").is_some_and(|(ring, _)| (0.1..0.95).contains(&ring)));
        run(&mut line, 0.5);
        assert!(line.closing("nobody").is_some_and(|(ring, _)| ring == 0.0));
        // Where nothing moves it's there at once.
        put(&mut line, "nobody", false);
        line.calm();
        assert_eq!(line.closing("nobody"), None);
    }

    #[test]
    fn whoever_gets_there_otherwise_takes_it_along() {
        let mut line = on_a_line(2);
        run(&mut line, 8.0);
        line.carry("0", (200.0, 300.0));
        assert_eq!(line.place("0").expect("on the line").at, (200.0, 300.0));
        let (one, _) = line.tips(0, false);
        assert!((length((one.0 - 200.0, one.1 - 300.0)) - 50.0).abs() < 0.01);
        // From there they go back as if they had been let go.
        assert!(!run(&mut line, 8.0), "it never stops");
        let (at, home) = (line.place("0").expect("on the line").at, line.seat("0").expect("on the line").at);
        assert!(length((at.0 - home.0, at.1 - home.1)) < 0.5, "{at:?}");
    }

    #[test]
    fn no_knot_is_seen_through_somebody() {
        let mut line = Line::new(5.0, 1.1, gdk::RGBA::BLACK);
        let tied = |id: &str| Tied { id: id.into(), hue: Hue::all().next(), away: false };
        let (large, small) = (Seat { height: Some(300.0), ..Seat::round((400.0, 200.0), 600.0) }, (400.0, 420.0));
        line.set((800.0, 500.0), &[(tied("a"), large), (tied("b"), Seat::round(small, 100.0))], None, None, true);
        assert!(line.tied(0, 0).is_some() && line.tied(0, 1).is_some());
        // Whoever comes later is in front: of those two only one is hidden.
        line.carry("b", line.knots[0].edge(line.sides(0, false).0, false));
        assert!(line.tied(0, 0).is_none() && line.tied(0, 1).is_some());
        for (point, inside) in [((400.0, 200.0), true), ((690.0, 340.0), true), ((690.0, 352.0), false)] {
            assert_eq!(line.knots[0].covers(point), inside, "{point:?}");
        }
    }

    #[test]
    fn whoever_talks_has_a_steady_shine_where_nothing_moves() {
        let mut line = on_a_line(2);
        line.calm();
        let quiet = line.points(0, 60);
        line.set_loud("0", 1.0);
        run(&mut line, 0.5);
        assert!(line.place("0").expect("on the line").loud > 0.9);
        // That's switched off in the middle of a word.
        line.calm();
        assert_eq!(line.place("0").expect("on the line").loud, 0.0);
        let begin = Instant::now();
        let mut says = |loud, at| {
            let new = line.set_talking("0", loud, begin + Duration::from_millis(at));
            let place = line.place("0").expect("on the line");
            assert_eq!(place.scale, 1.0);
            for (now, before) in line.points(0, 60).iter().zip(&quiet) {
                assert!((now.0 - before.0).abs() < 0.01 && (now.1 - before.1).abs() < 0.01, "the line moves");
            }
            (new, place.loud)
        };
        assert_eq!(says(0.1, 0), (false, 0.0));
        assert_eq!(says(0.4, 20), (true, SHINE));
        assert_eq!(says(0.9, 40), (false, SHINE));
        // Between two words.
        assert_eq!(says(0.0, 600), (false, SHINE));
        assert_eq!(says(0.0, 660), (true, 0.0));
        assert_eq!(says(0.0, 680), (false, 0.0));
        // And it's switched on again.
        assert_eq!(says(0.4, 700), (true, SHINE));
        line.set_loud("0", 0.0);
        assert_eq!(line.place("0").expect("on the line").loud, 0.0);
    }

    #[test]
    fn goes_around_whoever_is_wider() {
        let mut line = Line::new(5.0, 1.1, gdk::RGBA::BLACK);
        let tied = |id: &str| Tied { id: id.into(), hue: None, away: false };
        let above = Seat::round((600.0, 100.0), 100.0);
        let below = Seat { height: Some(180.0), into: (1.0, 0.0), ..Seat::round((600.0, 380.0), 320.0) };
        line.set((800.0, 500.0), &[(tied("a"), above), (tied("b"), below)], None, None, true);
        let edge = 600.0 + 160.0;
        for (x, y) in line.points(0, 40).into_iter().filter(|(_, y)| *y > 380.0 - 90.0) {
            assert!(x >= edge - 0.01, "over the tile at {x} {y}");
        }
    }

    #[test]
    fn stays_calm_when_frames_are_late() {
        let mut line = on_a_line(6);
        for _ in 0..600 {
            line.step(2.0, 1.0);
        }
        for at in 0..6 {
            let place = line.place(&at.to_string()).expect("on the line");
            assert!((0.0..900.0).contains(&place.at.0) && (0.0..500.0).contains(&place.at.1), "{:?}", place.at);
        }
    }

    #[test]
    fn stays_in_reach_however_wildly_somebody_is_pulled() {
        let (wide, high) = (3600.0, 1900.0);
        for passed in [0.004, 1.0 / 60.0, 0.03] {
            let mut line = Line::new(5.0, 1.1, gdk::RGBA::BLACK);
            let (_, seats) = Rows { per: 6, ..Rows::default() }.seats(6, (wide, high));
            let tied = |at: usize| Tied { id: at.to_string(), hue: None, away: false };
            let people: Vec<_> =
                seats.into_iter().enumerate().map(|(at, seat)| (tied(at), Seat { width: 100.0, ..seat })).collect();
            line.set((wide, high), &people, None, None, true);
            let corners = [(60.0, 60.0), (wide - 60.0, high - 60.0), (60.0, high - 60.0), (wide - 60.0, 60.0)];
            for step in 0..(6.0 / passed) as usize {
                line.hold("2", Some(corners[(step as f64 * passed * 5.0) as usize % 4]));
                line.step(passed, 1.0);
                for (x, y) in (0..line.links.len()).flat_map(|at| line.points(at, 20)) {
                    let near = (-wide..wide * 2.0).contains(&x) && (-wide..wide * 2.0).contains(&y);
                    assert!(near, "at {x} {y} with frames of {passed}");
                }
            }
            // Pulled hard, but nobody moves any more.
            line.hold("2", Some(corners[1]));
            for _ in 0..(4.0 / passed) as usize {
                line.step(passed, 0.0);
            }
            let points = |line: &Line| (0..line.links.len()).map(|at| line.points(at, 20)[10]).collect::<Vec<_>>();
            let before = points(&line);
            line.step(passed, 0.0);
            for (now, before) in points(&line).into_iter().zip(before) {
                let moved = length((now.0 - before.0, now.1 - before.1));
                assert!(moved < 0.1, "it still swings by {moved} with frames of {passed}");
            }
        }
    }

    #[test]
    fn swings_back_from_as_far_out_as_it_can_be() {
        let mut line = on_a_line(2);
        run(&mut line, 8.0);
        line.links[0].speed = (0.0, 60_000.0);
        run(&mut line, 0.05);
        let out = line.links[0].off.1;
        assert!((150.0..300.0).contains(&out), "{out}");
        run(&mut line, 0.15);
        let back = line.links[0].off.1;
        assert!(back < out / 2.0, "{back} of {out}");
    }

    #[test]
    fn goes_to_and_fro() {
        let ((wide, _), seats) = Rows { per: 3, ..Rows::default() }.seats(5, (900.0, 500.0));
        assert_eq!(wide, 300.0);
        let columns: Vec<_> = seats.iter().map(|seat| seat.at.0).collect();
        assert_eq!(columns, [150.0, 450.0, 750.0, 750.0, 450.0]);
        assert_eq!(seats[3].into, (1.0, 0.0));
    }
}
