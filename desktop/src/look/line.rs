//! One line, and everybody is on it, one after the other. It sags between the
//! pictures and trembles when somebody talks, and when somebody is pulled at,
//! it takes the neighbours along. This is how it moves, and how it's drawn;
//! the widgets with the pictures (`rope.rs`, and the stage of a call) say
//! where everybody belongs.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use gtk::{cairo, gdk, graphene, prelude::*};

use super::{
    Hue,
    knot::hitch,
    moving::{Ink, Moving, Still, along, scale_of},
};

pub type Point = (f64, f64);

/// Where nothing moves, whoever is louder than this has a steady shine, that
/// stays between two words.
const TALKS: f64 = 0.15;
const SHINE: f64 = 0.6;
const PAUSE: Duration = Duration::from_millis(600);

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

/// Somebody, and where they are at the moment.
struct Knot {
    who: Tied,
    seat: Seat,
    at: Point,
    speed: Point,
    /// How loud they are, from 0 to 1, and what that's going towards.
    loud: f64,
    louder: f64,
    /// Where nothing moves: when they last said something.
    heard: Option<Instant>,
    /// From 0, when they've just come, to 1.
    grown: f64,
    /// The pointer is over it, from 0 to 1.
    raised: f64,
    over: bool,
    held: Option<Point>,
    /// So not all sway alike.
    seed: f64,
    /// Not a person but where the line comes from or goes on to.
    end: bool,
    new: bool,
}

/// A piece of the line between two of them.
#[derive(Default, Clone)]
struct Link {
    /// How far its middle is from the straight way.
    off: Point,
    speed: Point,
    /// How long it is without being pulled.
    rest: f64,
    middle: Option<Point>,
    /// It goes around, from one row to the next.
    turn: bool,
    between: (String, String),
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
    /// How thick it is, and how much longer than the straight way.
    pub thick: f64,
    pub slack: f64,
    /// Behind it, for the gaps in the knots.
    ground: gdk::RGBA,
    /// The knot in everybody's colour, for a line that's this thick, on a
    /// screen of that scale.
    painted: (f64, f64, HashMap<Hue, Option<Still>>),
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
            links: Vec::new(),
            thick,
            slack,
            ground,
            painted: Default::default(),
            time: 0.0,
            size: (0.0, 0.0),
        }
    }

    fn find(&self, id: &str) -> Option<&Knot> {
        self.knots.iter().find(|knot| knot.who.id == id)
    }

    fn find_mut(&mut self, id: &str) -> Option<&mut Knot> {
        self.knots.iter_mut().find(|knot| knot.who.id == id)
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
        let mut before = std::mem::take(&mut self.knots);
        let mut take = |who: &Tied, seat: &Seat, at: usize| {
            let known = before.iter().position(|knot| knot.who.id == who.id).map(|at| before.swap_remove(at));
            match known {
                Some(mut knot) => {
                    knot.who = who.clone();
                    knot.seat = *seat;
                    knot
                }
                None => Knot {
                    who: who.clone(),
                    seat: *seat,
                    at: seat.at,
                    speed: (0.0, 0.0),
                    loud: 0.0,
                    louder: 0.0,
                    heard: None,
                    // One after the other, the first time.
                    grown: if first { -0.16 * at as f64 } else { 0.0 },
                    raised: 0.0,
                    over: false,
                    held: None,
                    seed: at as f64 * 3.7 + 1.0,
                    end: false,
                    new: true,
                },
            }
        };
        let end_of_line = |id: &str, (at, hue): (Point, Option<Hue>)| Knot {
            who: Tied { id: id.into(), hue, away: false },
            seat: Seat::round(at, 0.0),
            at,
            speed: (0.0, 0.0),
            loud: 0.0,
            louder: 0.0,
            heard: None,
            grown: 1.0,
            raised: 0.0,
            over: false,
            held: None,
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
                let known = old.iter().position(|link| link.between == between).map(|at| old.swap_remove(at));
                let mut link = known.unwrap_or_else(|| Link { between, ..Link::default() });
                link.turn = !a.end && !b.end && a.seat.out.0 * b.seat.into.0 + a.seat.out.1 * b.seat.into.1 > 0.0;
                link
            })
            .collect();
        for at in 0..self.links.len() {
            let (from, to) = self.tips(at, true);
            let straight = length((to.0 - from.0, to.1 - from.1));
            self.links[at].rest = straight * if self.links[at].turn { 1.25 } else { self.slack };
        }
        if calm {
            self.calm();
        }
        for knot in &mut self.knots {
            knot.new = false;
        }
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
        for knot in &mut self.knots {
            knot.at = knot.seat.at;
            knot.speed = (0.0, 0.0);
            knot.grown = 1.0;
            knot.raised = 0.0;
            knot.held = None;
        }
        for at in 0..self.links.len() {
            let (from, to) = self.tips(at, false);
            let link = &mut self.links[at];
            link.off = hang(link, from, to);
            link.speed = (0.0, 0.0);
            link.middle = None;
        }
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

    /// Hold somebody there, or let go.
    pub fn hold(&mut self, id: &str, at: Option<Point>) {
        if let Some(knot) = self.find_mut(id) {
            knot.held = at;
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
        // How far each piece is pulled, and where to.
        let pulls: Vec<(f64, Point)> = (0..self.links.len())
            .map(|at| {
                let (from, to) = self.tips(at, false);
                let way = (to.0 - from.0, to.1 - from.1);
                let far = length(way).max(1.0);
                ((far - self.links[at].rest).max(0.0), (way.0 / far, way.1 / far))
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
            let raised = if knot.over { 1.0 } else { 0.0 };
            knot.raised += (raised - knot.raised) * (passed * 18.0).min(1.0);
            let far = (knot.at.0 - to.0).abs() + (knot.at.1 - to.1).abs();
            busy |= knot.held.is_some()
                || knot.grown < 1.0
                || knot.loud > 0.02
                || (raised - knot.raised).abs() > 0.02
                || far > 0.15
                || knot.speed.0.abs() + knot.speed.1.abs() > 0.6;
        }
        for (at, (pull, _)) in pulls.iter().enumerate() {
            let (from, to) = self.tips(at, false);
            let link = &mut self.links[at];
            let wanted = hang(link, from, to);
            let middle = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
            // It's slow to follow when its ends move.
            if let Some(before) = link.middle {
                link.off.0 -= (middle.0 - before.0).clamp(-30.0, 30.0) * 0.5;
                link.off.1 -= (middle.1 - before.1).clamp(-30.0, 30.0) * 0.5;
            }
            link.middle = Some(middle);
            // The more it's pulled the quicker it swings, but not quicker than
            // frames come: that would never end.
            let stiff = (90.0 + pull * 9.0).min(1.0 / (passed * passed).max(1e-6));
            link.speed.0 += ((wanted.0 - link.off.0) * stiff - link.speed.0 * 4.6) * passed;
            link.speed.1 += ((wanted.1 - link.off.1) * stiff - link.speed.1 * 4.6) * passed;
            link.off = (link.off.0 + link.speed.0 * passed, link.off.1 + link.speed.1 * passed);
            // Nor further out than it's long.
            let (out, most) = (length(link.off), link.most(from, to));
            if out > most {
                let way = (link.off.0 / out, link.off.1 / out);
                link.off = (way.0 * most, way.1 * most);
                let on = (link.speed.0 * way.0 + link.speed.1 * way.1).max(0.0);
                link.speed = (link.speed.0 - way.0 * on, link.speed.1 - way.1 * on);
            }
            busy |= link.speed.0.abs() + link.speed.1.abs() > 1.0;
        }
        busy
    }

    /// Whether anything goes so fast that it looks better the more often it's
    /// drawn.
    pub fn is_quick(&self) -> bool {
        let fast = |(x, y): Point, most: f64| x.abs() + y.abs() > most;
        self.knots.iter().any(|knot| knot.held.is_some() || knot.grown < 1.0 || fast(knot.speed, 20.0))
            || self.links.iter().any(|link| fast(link.speed, 40.0))
    }

    /// Where a piece begins and ends, at the edges of what it's tied to; at
    /// `home`, where those belong.
    fn tips(&self, at: usize, home: bool) -> (Point, Point) {
        let (a, b) = (&self.knots[at], &self.knots[at + 1]);
        let turn = self.links[at].turn;
        let middle = |knot: &Knot| if home { knot.seat.at } else { knot.at };
        let (from, to) = (middle(a), middle(b));
        let far = length((to.0 - from.0, to.1 - from.1)).max(1.0);
        let way = ((to.0 - from.0) / far, (to.1 - from.1) / far);
        let tip = |knot: &Knot, at: Point, side: Point, way: Point| {
            let grown = if home || knot.end { 1.0 } else { knot.scale() };
            // Of something round, the point that's nearest.
            let (side, high) = match knot.seat.height {
                None if !turn => (way, knot.seat.width),
                _ => (side, knot.seat.high()),
            };
            (at.0 + side.0 * knot.seat.width / 2.0 * grown, at.1 + side.1 * high / 2.0 * grown)
        };
        (tip(a, from, a.seat.out, way), tip(b, to, b.seat.into, (-way.0, -way.1)))
    }

    /// The two points a piece bends towards.
    fn bends(&self, at: usize, from: Point, to: Point) -> (Point, Point) {
        let link = &self.links[at];
        let (a, b) = (&self.knots[at].seat, &self.knots[at + 1].seat);
        if link.turn {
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
            return (
                (within(outer.0 + link.off.0), from.1 + a.out.1 * round + link.off.1),
                (within(outer.1 + link.off.0), to.1 + b.into.1 * round + link.off.1),
            );
        }
        let bend = |part: f64| {
            (mix(from.0, to.0, part) + link.off.0 * 4.0 / 3.0, mix(from.1, to.1, part) + link.off.1 * 4.0 / 3.0)
        };
        (bend(1.0 / 3.0), bend(2.0 / 3.0))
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
                let (x, y) = (on(from.0, one.0, two.0, to.0), on(from.1, one.1, two.1, to.1));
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

    fn colour(&self, at: usize, other: usize) -> gdk::RGBA {
        let hue = self.knots[at].who.hue.or(self.knots[other].who.hue);
        hue.map_or(gdk::RGBA::WHITE, Hue::line)
    }

    /// The pieces of the line, with whatever else moves, and round what they're
    /// tied to, the knots.
    pub fn draw(&mut self, widget: &impl IsA<gtk::Widget>, snapshot: &gtk::Snapshot, mut moving: Moving) {
        for at in 0..self.links.len() {
            self.draw_piece(&mut moving, at);
        }
        moving.show(widget, snapshot);
        let (thick, scale) = (self.thick, scale_of(widget));
        if (self.painted.0, self.painted.1) != (thick, scale) {
            self.painted = (thick, scale, HashMap::new());
        }
        for (link, who) in (0..self.links.len()).flat_map(|link| [(link, link), (link, link + 1)]) {
            let Some((hue, at, angle, size)) = self.tied(link, who) else { continue };
            let ground = self.ground;
            let knot = self.painted.2.entry(hue).or_insert_with(|| {
                let painted = paint_knot(thick, hue.line(), ground, scale);
                painted.inspect_err(|error| tracing::debug!("can't paint a knot: {error}")).ok()
            });
            if let Some(knot) = knot {
                knot.show(snapshot, at, angle, size);
            }
        }
    }

    fn draw_piece(&self, moving: &mut Moving, at: usize) {
        let (a, b) = (&self.knots[at], &self.knots[at + 1]);
        let there = if b.end { a.grown } else { b.grown + 0.1 }.clamp(0.0, 1.0);
        if there == 0.0 {
            return;
        }
        let (from, to) = self.tips(at, false);
        let mut points = if a.loud.max(b.loud) > 0.02 {
            let far = length((to.0 - from.0, to.1 - from.1));
            self.points(at, (far / 3.0).clamp(48.0, 170.0) as usize)
        } else {
            let (one, two) = self.bends(at, from, to);
            along([from, one, two, to])
        };
        // It comes from one of them and grows towards the other.
        let until = there * (points.len() - 1) as f64;
        if let [one, two, ..] = points[until as usize..] {
            points.truncate(until as usize + 1);
            points.push((mix(one.0, two.0, until.fract()), mix(one.1, two.1, until.fract())));
        }
        // Near each of them it's all in their colour.
        let on = |part: f64| (mix(from.0, to.0, part), mix(from.1, to.1, part));
        let ink = |alpha: f32| {
            let of = |at: usize, other: usize| {
                let colour = self.colour(at, other);
                colour.with_alpha(colour.alpha() * alpha)
            };
            Ink::between((on(0.12), of(at, at + 1)), (on(0.88), of(at + 1, at)))
        };
        if a.who.away || b.who.away {
            moving.dashes(&points, (0.0, self.thick * 2.6), self.thick, ink(0.5));
        } else {
            moving.line(points, self.thick, ink(1.0));
        }
    }

    /// Where a piece meets somebody, it's tied to the ring round them: in
    /// their colour, where, which way it's turned, and how large it is.
    fn tied(&self, link: usize, who: usize) -> Option<(Hue, Point, f64, f64)> {
        let knot = &self.knots[who];
        if knot.end || knot.who.away || knot.grown <= 0.75 {
            return None;
        }
        let (from, to) = self.tips(link, false);
        let (at, side) = if link == who { (from, knot.seat.out) } else { (to, knot.seat.into) };
        let angle =
            if knot.seat.height.is_none() { (at.1 - knot.at.1).atan2(at.0 - knot.at.0) } else { side.1.atan2(side.0) };
        let half = self.thick / 2.0;
        let middle = (at.0 - angle.cos() * half, at.1 - angle.sin() * half);
        Some((knot.who.hue?, middle, angle, ((knot.grown - 0.75) * 4.0).min(1.0)))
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
    fn scale(&self) -> f64 {
        let grown = self.grown.clamp(0.0, 1.0);
        let round = self.seat.height.is_none();
        let (loud, raised) = if round { (0.03, 0.04) } else { (0.006, 0.008) };
        (1.0 - (1.0 - grown).powi(3)) * (1.0 + self.loud * loud + self.raised * raised)
    }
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
