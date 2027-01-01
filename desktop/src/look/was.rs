//! What a piece of the line was like when who's on it changed. It turns from
//! that into what it's like now, so that nothing of the line jumps.

use gtk::gdk;

use super::{
    colour::between,
    line::{Gliding, Point, length, mix},
};

/// It's remembered at the ends of so many even parts.
pub const PARTS: usize = 48;
/// How soon it's what it's like now.
const QUICK: f64 = 14.0;

pub struct Was {
    /// How far it was from where it would be now, and how much is left of that.
    off: Vec<Point>,
    bent: Gliding,
    /// What colours it had, and how much is left of those.
    pub looks: Vec<Look>,
    left: Gliding,
}

/// The colours that a part of it had.
#[derive(Debug, Clone)]
pub struct Look {
    pub from: f64,
    pub to: f64,
    pub colours: Vec<gdk::RGBA>,
    /// It was only dots.
    pub away: bool,
}

/// While so much is left of what something was like: how much is seen of what
/// it's like now, and over that of what it was like. There's always all of it.
pub fn over(left: f64) -> (f64, f64) {
    ((2.0 * (1.0 - left)).clamp(0.0, 1.0), (2.0 * left).clamp(0.0, 1.0))
}

impl Was {
    /// `now`: where the ends of its parts would be now.
    pub fn new(now: &[Point], was: impl Fn(f64) -> Point, looks: Vec<Look>) -> Self {
        let last = now.len().saturating_sub(1).max(1) as f64;
        let off = |(at, now): (usize, &Point)| {
            let was = was(at as f64 / last);
            (was.0 - now.0, was.1 - now.1)
        };
        let all = Gliding::from(1.0);
        Self { off: now.iter().enumerate().map(off).collect(), bent: all, looks, left: all }
    }

    /// It only hung in another way: what's left of `before` goes on from where
    /// it is. Otherwise it would never end while a window changes its size.
    pub fn bent(now: &[Point], was: &[Point], before: Option<Self>) -> Option<Self> {
        let (bent, left) = before.as_ref().map_or_else(Default::default, |before| (before.bent, before.left));
        let quick = if bent.at > 0.01 { bent.speed / bent.at } else { 0.0 };
        let looks = before.map(|before| before.looks).unwrap_or_default();
        let bent = Gliding { speed: quick, ..Gliding::from(1.0) };
        let was = Self { bent, left, ..Self::new(now, |part| on(was, part), looks) };
        let far = was.off.iter().any(|(x, y)| x.abs() + y.abs() > 0.5);
        (far || !was.looks.is_empty()).then_some(was)
    }

    /// How far it still is from there, so far along.
    pub fn off(&self, part: f64) -> Point {
        let (x, y) = on(&self.off, part);
        (x * self.bent.at, y * self.bent.at)
    }

    /// How much is left of its colours.
    pub fn left(&self) -> f64 {
        if self.looks.is_empty() { 0.0 } else { self.left.at.clamp(0.0, 1.0) }
    }

    /// Whether anything is left of it.
    pub fn go_on(&mut self, passed: f64) -> bool {
        let (bent, left) = (goes_on(&mut self.bent, passed), goes_on(&mut self.left, passed));
        if !left {
            self.looks.clear();
        }
        bent || left
    }
}

/// The same of anything of which so much is left.
pub fn goes_on(left: &mut Gliding, passed: f64) -> bool {
    left.go_on(0.0, QUICK, passed)
}

impl Look {
    /// The same from the other end.
    pub fn turn(&mut self) {
        (self.from, self.to) = (1.0 - self.to, 1.0 - self.from);
        self.colours.reverse();
    }

    /// What there is of it from there to there, as a part of that.
    pub fn within(&self, from: f64, to: f64) -> Option<Self> {
        let (begins, ends) = (self.from.max(from), self.to.min(to));
        let of = |part: f64, from: f64, to: f64| (part - from) / (to - from);
        (ends - begins > 1e-3).then(|| Self {
            from: of(begins, from, to),
            to: of(ends, from, to),
            colours: cut(&self.colours, of(begins, self.from, self.to), of(ends, self.from, self.to)),
            away: self.away,
        })
    }
}

/// What pieces one after the other look like as a single one. Where whoever
/// was between two of them has been there's nothing.
pub fn joined(pieces: &[(&[Point], &[Look])]) -> Vec<Look> {
    let long = |points: &[Point]| points.windows(2).map(|two| apart(two[0], two[1])).sum::<f64>();
    let (mut looks, mut all) = (Vec::new(), 0.0);
    for (at, (points, its)) in pieces.iter().enumerate() {
        if let (Some(last), Some(first)) = (at.checked_sub(1).and_then(|at| pieces[at].0.last()), points.first()) {
            all += apart(*last, *first);
        }
        let own = long(points);
        looks.extend(its.iter().map(|look| Look {
            from: all + own * look.from,
            to: all + own * look.to,
            ..look.clone()
        }));
        all += own;
    }
    let all = all.max(0.001);
    looks.iter_mut().for_each(|look| (look.from, look.to) = (look.from / all, look.to / all));
    looks
}

fn apart(one: Point, other: Point) -> f64 {
    length((other.0 - one.0, other.1 - one.1))
}

/// So far along these, which are as far from each other as that.
fn on(points: &[Point], part: f64) -> Point {
    let at = part.clamp(0.0, 1.0) * points.len().saturating_sub(1) as f64;
    match points.get(at as usize..) {
        Some([one, two, ..]) => (mix(one.0, two.0, at.fract()), mix(one.1, two.1, at.fract())),
        Some([only]) => *only,
        _ => (0.0, 0.0),
    }
}

/// Only what's between there and there.
pub fn part(points: &[Point], from: f64, to: f64) -> Vec<Point> {
    let last = points.len().saturating_sub(1) as f64;
    let between = points.iter().enumerate().filter(|(at, _)| (*at as f64) > from * last && (*at as f64) < to * last);
    [on(points, from)].into_iter().chain(between.map(|(_, point)| *point)).chain([on(points, to)]).collect()
}

/// The same of colours that something goes through evenly.
fn cut(colours: &[gdk::RGBA], from: f64, to: f64) -> Vec<gdk::RGBA> {
    if colours.len() < 2 || (from < 0.001 && to > 0.999) {
        return colours.to_vec();
    }
    let on = |part: f64| {
        let at = part.clamp(0.0, 1.0) * (colours.len() - 1) as f64;
        let one = (at as usize).min(colours.len() - 2);
        between(colours[one], colours[one + 1], at - one as f64)
    };
    (0..=4).map(|step| on(mix(from, to, f64::from(step) / 4.0))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_of_it_is_seen_while_it_changes() {
        assert_eq!((over(1.0), over(0.5), over(0.0)), ((0.0, 1.0), (1.0, 1.0), (1.0, 0.0)));
        for left in 0..=20 {
            let (now, before) = over(f64::from(left) / 20.0);
            assert!(before + now * (1.0 - before) > 0.999, "{left}: {now} {before}");
        }
    }

    #[test]
    fn a_part_of_what_it_was_like_has_its_colours() {
        let colour = |red: f32| gdk::RGBA::new(red, 0.0, 0.0, 1.0);
        let look = Look { from: 0.2, to: 0.6, colours: vec![colour(0.0), colour(1.0)], away: true };
        assert!(look.within(0.0, 0.2).is_none() && look.within(0.6, 1.0).is_none());
        let half = look.within(0.0, 0.4).expect("it's there");
        assert!((half.from - 0.5).abs() < 1e-9 && (half.to - 1.0).abs() < 1e-9);
        assert!(half.colours[0].red().abs() < 1e-6 && (half.colours[4].red() - 0.5).abs() < 1e-6 && half.away);
        let mut turned = half.clone();
        turned.turn();
        assert!((turned.to - 0.5).abs() < 1e-9 && turned.from.abs() < 1e-9 && turned.colours[4] == half.colours[0]);
    }

    #[test]
    fn what_is_left_goes_on_while_it_hangs_otherwise_again_and_again() {
        let piece = |at: f64| [(at, 0.0), (at + 10.0, 0.0)];
        let look = Look { from: 0.0, to: 1.0, colours: vec![gdk::RGBA::RED], away: false };
        // It was 100 further, and while that gets less, somebody changes the
        // window's size.
        let mut was = Was::new(&piece(100.0), |part| on(&piece(0.0), part), vec![look]);
        for step in 1..=96 {
            was.go_on(1.0 / 240.0);
            let (left, far) = (was.left(), 100.0 + 0.1 * f64::from(step - 1) + was.off(0.0).0);
            was = Was::bent(&piece(100.0 + 0.1 * f64::from(step)), &piece(far), Some(was)).expect("there's some left");
            assert!(was.left() == left && was.looks.len() == 1, "its colours are forgotten");
        }
        assert!(was.off(0.0).0.abs() < 10.0 && was.left() < 0.05, "{} {}", was.off(0.0).0, was.left());
        // Where there was nothing, nothing is left of that.
        assert_eq!(Was::new(&piece(0.0), |_| (0.0, 0.0), Vec::new()).left(), 0.0);
    }

    #[test]
    fn what_is_between_there_and_there_begins_and_ends_right_there() {
        let points = [(0.0, 0.0), (10.0, 0.0), (20.0, 0.0), (20.0, 10.0)];
        assert_eq!(part(&points, 0.0, 1.0), points);
        assert_eq!(part(&points, 0.5, 0.75), [(15.0, 0.0), (20.0, 0.0), (20.0, 2.5)]);
        assert_eq!(part(&points, 0.375, 0.625), [(11.25, 0.0), (18.75, 0.0)]);
    }
}
