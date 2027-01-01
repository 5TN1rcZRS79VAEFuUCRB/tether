//! Which colours the line through a chat goes through, and how far down: beside
//! what somebody says from one of theirs to the other, there and back if they
//! go on, and then over to those of whoever is next.

use gtk::gdk;

use super::{Hue, Ink, Spot, colour::between, line::mix, way};

/// Above the first message it goes once through its colours within so much.
const ABOVE: f64 = 190.0;

/// What something on the line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The picture of somebody who says something.
    Said,
    /// A sign of something that nobody said.
    Happened,
    /// The mark over a new day.
    Day,
}

/// Something on the line, and where that is.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// Its middle, and half of how high it is: behind that the line isn't seen.
    pub y: f64,
    pub half: f64,
    pub hue: Hue,
    /// Somebody else's in the chat.
    pub other: Hue,
    pub kind: Kind,
    /// Which way the piece that comes here bends.
    pub right: bool,
    /// Where whatever else the same person says right after that begins.
    pub more: Vec<f64>,
}

/// The colours of a piece of the line, each with how far down it is, in order.
#[derive(Debug, Clone, PartialEq)]
pub struct Turns(Vec<(f64, gdk::RGBA)>);

/// Some colours in a row, and how much room they take beside others.
struct Leg {
    colours: Vec<gdk::RGBA>,
    long: f64,
}

impl Leg {
    /// Both of somebody's, or back.
    fn both(hue: Hue, back: bool) -> Self {
        let mut colours = hue.both().to_vec();
        if back {
            colours.reverse();
        }
        Self { colours, long: 1.0 }
    }

    /// Over to somebody else's. Between two that are alike there's little to
    /// see, so it's short.
    fn over(from: Spot, to: Spot) -> Self {
        Self { colours: way(from, to), long: (from.apart(to) / 46.0).min(1.0) }
    }

    fn back(mut self) -> Self {
        self.colours.reverse();
        self
    }
}

/// One after the other, from one height to another.
fn along((from, to): (f64, f64), legs: Vec<Leg>) -> Vec<(f64, gdk::RGBA)> {
    let all: f64 = legs.iter().map(|leg| leg.long).sum();
    let mut gone = 0.0;
    let mut stops = Vec::new();
    for Leg { colours, long } in legs {
        let last = colours.len().saturating_sub(1).max(1) as f64;
        let down = |at: usize| mix(from, to, (gone + long * at as f64 / last) / all);
        stops.extend(colours.into_iter().enumerate().map(|(at, colour)| (down(at), colour)));
        gone += long;
    }
    stops
}

/// Through both of another one's and then somebody's own, or back.
fn through(other: Hue, hue: Hue, back: bool) -> Vec<Leg> {
    let legs = vec![Leg::both(other, false), Leg::over(Spot(other, 1.0), Spot(hue, 0.0)), Leg::both(hue, false)];
    if back { legs.into_iter().rev().map(Leg::back).collect() } else { legs }
}

impl Turns {
    /// From one thing on the line to the next.
    pub fn between(a: &Place, b: &Place) -> Self {
        let (start, end) = (a.y + a.half, b.y - b.half);
        let end = end.max(start + 1.0);
        // What's on the line at either end is somebody's: behind that it's
        // between both of their colours.
        let mut stops = vec![(a.y, a.hue.at(0.5))];
        let same = a.kind == Kind::Happened && a.hue == b.hue;
        if a.kind == Kind::Day || same {
            // There's nothing else to see between a day's mark and what's under
            // it, nor between two signs of the same person.
            stops.extend(along((start, end), through(a.other, a.hue, same && !b.right)));
        } else {
            let (from, back) = Self::beside(a, (start, end), &mut stops);
            let over = Leg::over(Spot(a.hue, if back { 0.0 } else { 1.0 }), Spot(b.hue, 0.0));
            stops.extend(along((from, end), vec![Leg::both(a.hue, back), over, Leg::both(b.hue, false)]));
        }
        stops.push((b.y, b.hue.at(0.5)));
        Self(stops)
    }

    /// From the newest thing down to where you write: on to your second colour.
    pub fn to_you(a: &Place, hue: Hue, to: f64) -> Self {
        let start = a.y + a.half;
        let end = to.max(start + 1.0);
        let mut stops = vec![(a.y, a.hue.at(0.5))];
        let (from, back) = Self::beside(a, (start, end), &mut stops);
        let over = Leg::over(Spot(a.hue, if back { 0.0 } else { 1.0 }), Spot(hue, 1.0));
        stops.extend(along((from, end), vec![Leg::both(a.hue, back), over]));
        Self(stops)
    }

    /// Down to the first thing there is: to and fro.
    pub fn down_to(b: &Place) -> Self {
        let end = b.y - b.half;
        let turns = (end / ABOVE).ceil().max(1.0) as usize;
        let mut stops = Vec::new();
        for turn in (0..turns).rev() {
            let to = end - turn as f64 * ABOVE;
            stops.extend(along((to - ABOVE, to), through(b.other, b.hue, turn % 2 == 1)));
        }
        stops.push((b.y, b.hue.at(0.5)));
        Self(stops)
    }

    /// Beside all but the last of what somebody says in a row, there and back
    /// in their own. Returns where the last one begins, and whether that's on
    /// the way back.
    fn beside(a: &Place, (start, end): (f64, f64), stops: &mut Vec<(f64, gdk::RGBA)>) -> (f64, bool) {
        let (mut from, mut back) = (start, false);
        for to in a.more.iter().filter(|more| **more < end) {
            if *to > from {
                stops.extend(along((from, *to), vec![Leg::both(a.hue, back)]));
                from = *to;
            }
            back = !back;
        }
        (from, back)
    }

    /// What it's like so far down.
    pub fn at(&self, y: f64) -> gdk::RGBA {
        let after = self.0.partition_point(|(there, _)| *there < y);
        let (Some(last), before) = (self.0.last(), after.checked_sub(1)) else { return gdk::RGBA::TRANSPARENT };
        let (to, other) = *self.0.get(after).unwrap_or(last);
        let (from, one) = before.map_or((to, other), |before| self.0[before]);
        if to > from { between(one, other, (y - from) / (to - from)) } else { other }
    }

    /// A line that far from the left, from one height to another.
    pub fn ink(&self, x: f64, (from, to): (f64, f64)) -> Ink {
        let part = |y: f64| ((y - from) / (to - from).max(f64::MIN_POSITIVE)) as f32;
        let within = self.0.iter().filter(|(y, _)| (from..to).contains(y)).map(|(y, colour)| (part(*y), *colour));
        let stops = [(0.0, self.at(from))].into_iter().chain(within).chain([(1.0, self.at(to))]);
        Ink::Through((x, from), (x, to), stops.collect())
    }
}

/// Beside where you write, from what it's like over that: to your second
/// colour, the sooner the more alike those are, and to the first.
pub fn home(from: gdk::RGBA, hue: Hue) -> Vec<(f32, gdk::RGBA)> {
    let to = hue.at(1.0);
    let off = (from.red() - to.red()).abs() + (from.green() - to.green()).abs() + (from.blue() - to.blue()).abs();
    vec![(0.0, from), (0.45 * (off / 0.3).min(1.0), to), (1.0, hue.line())]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(y: f64, half: f64, hue: Hue, kind: Kind) -> Place {
        Place { y, half, hue, other: some(7), kind, right: true, more: Vec::new() }
    }

    fn some(at: usize) -> Hue {
        Hue::all().nth(at).expect("there are more")
    }

    fn near(one: gdk::RGBA, other: gdk::RGBA) -> bool {
        [(one.red(), other.red()), (one.green(), other.green()), (one.blue(), other.blue())]
            .into_iter()
            .all(|(one, other)| (one - other).abs() < 0.02)
    }

    #[test]
    fn goes_through_both_of_everybody() {
        let (noa, teo) = (some(2), some(11));
        let (a, b) = (place(100.0, 18.0, noa, Kind::Said), place(400.0, 18.0, teo, Kind::Said));
        let turns = Turns::between(&a, &b);
        // Under the picture, and over the next one.
        assert!(near(turns.at(118.0), noa.at(0.0)) && near(turns.at(382.0), teo.at(1.0)));
        // Each has a third of it, and between them it's neither.
        assert!(near(turns.at(206.0), noa.at(1.0)) && near(turns.at(294.0), teo.at(0.0)));
        assert!(near(turns.at(162.0), noa.at(0.5)));
        // Behind pictures it's the same whatever comes before and after.
        assert!(near(turns.at(100.0), noa.at(0.5)) && near(turns.at(400.0), teo.at(0.5)));
        assert!(near(Turns::down_to(&a).at(100.0), noa.at(0.5)));
    }

    #[test]
    fn goes_there_and_back_while_somebody_goes_on() {
        let (noa, teo) = (some(2), some(11));
        let mut a = place(100.0, 18.0, noa, Kind::Said);
        a.more = vec![200.0, 260.0];
        let turns = Turns::between(&a, &place(500.0, 18.0, teo, Kind::Said));
        assert!(near(turns.at(199.9), noa.at(1.0)) && near(turns.at(230.0), noa.at(0.5)));
        assert!(near(turns.at(260.0), noa.at(0.0)) && near(turns.at(482.0), teo.at(1.0)));
        // The last one is beside its own pair before it goes over.
        assert!(near(turns.at(260.0 + 222.0 / 3.0), noa.at(1.0)));
        // Two: it's over from the first one's colour then.
        a.more = vec![200.0];
        let turns = Turns::between(&a, &place(500.0, 18.0, teo, Kind::Said));
        assert!(near(turns.at(200.0 + 282.0 / 3.0), noa.at(0.0)));
        // What's out of order or under the next doesn't matter.
        a.more = vec![110.0, 900.0];
        let turns = Turns::between(&a, &place(500.0, 18.0, teo, Kind::Said));
        assert!(near(turns.at(482.0), teo.at(1.0)));
    }

    #[test]
    fn ends_in_yours() {
        let (noa, mine) = (some(2), some(11));
        let turns = Turns::to_you(&place(100.0, 18.0, noa, Kind::Said), mine, 300.0);
        assert!(near(turns.at(118.0), noa.at(0.0)) && near(turns.at(300.0), mine.at(1.0)));
        let home = home(turns.at(300.0), mine);
        assert!(near(home[0].1, mine.at(1.0)) && home[1].0 < 0.05 && near(home[2].1, mine.line()));
        assert!(super::home(noa.line(), mine)[1].0 > 0.4);
        // No room at all.
        let none = Turns::to_you(&place(100.0, 18.0, noa, Kind::Said), mine, 90.0);
        assert!(near(none.at(119.0), mine.at(1.0)));
    }

    #[test]
    fn signs_of_the_same_person_go_through_another_ones() {
        let noa = some(2);
        let (a, mut b) = (place(100.0, 9.0, noa, Kind::Happened), place(200.0, 9.0, noa, Kind::Happened));
        let turns = Turns::between(&a, &b);
        assert!(near(turns.at(109.0), some(7).at(0.0)) && near(turns.at(191.0), noa.at(1.0)));
        b.right = false;
        let turns = Turns::between(&a, &b);
        assert!(near(turns.at(109.0), noa.at(1.0)) && near(turns.at(191.0), some(7).at(0.0)));
        // A day's mark always leads to whoever is under it.
        let turns = Turns::between(&place(100.0, 9.0, noa, Kind::Day), &b);
        assert!(near(turns.at(109.0), some(7).at(0.0)) && near(turns.at(191.0), noa.at(1.0)));
    }

    #[test]
    fn goes_to_and_fro_over_the_first_one() {
        let noa = some(2);
        let turns = Turns::down_to(&place(618.0, 18.0, noa, Kind::Said));
        assert!(near(turns.at(600.0), noa.at(1.0)) && near(turns.at(410.0), some(7).at(0.0)));
        assert!(near(turns.at(220.0), noa.at(1.0)) && near(turns.at(30.0), some(7).at(0.0)));
        // All the way up, and no further than it has to be.
        assert!(turns.0[0].0 <= 0.0 && turns.0[0].0 > -ABOVE);
    }

    #[test]
    fn a_part_of_it_has_the_colours_it_has_there() {
        let turns = Turns::between(&place(100.0, 18.0, some(2), Kind::Said), &place(400.0, 18.0, some(11), Kind::Said));
        let Ink::Through(from, to, stops) = turns.ink(38.0, (150.0, 250.0)) else { panic!("several colours") };
        assert_eq!((from, to), ((38.0, 150.0), (38.0, 250.0)));
        assert!(stops.is_sorted_by(|one, other| one.0 <= other.0) && stops.len() > 3);
        assert_eq!((stops[0], stops[stops.len() - 1]), ((0.0, turns.at(150.0)), (1.0, turns.at(250.0))));
        let (at, colour) = stops[2];
        assert!(near(colour, turns.at(150.0 + f64::from(at) * 100.0)));
    }
}
