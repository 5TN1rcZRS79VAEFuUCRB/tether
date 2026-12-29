//! Where everybody is in a video call on a phone. Whoever has a camera on fills
//! the display with the others. You're small in a corner, or among them once
//! there are a few; and whoever has none on is round, on the line beside you.
//! The line also runs between the pictures. All of it is in points, or dp.

/// Between two pictures, where the line is.
const GAP: f64 = 8.0;
/// Between the small ones, and from them to the display's edge.
const BESIDE: f64 = 19.0;
const EDGE: f64 = 14.0;
/// If much less than this share of a picture would be seen, it isn't enlarged
/// as far as that.
const SEEN: f64 = 0.4;

/// The room there is.
#[derive(Clone, Copy, Debug, Default)]
pub struct Display {
    pub width: f64,
    pub height: f64,
    /// What the phone needs at its edges for itself, for a camera or a clock.
    pub top: f64,
    pub left: f64,
    pub right: f64,
    /// Up to there from the upper edge, and from the lower one, something lies
    /// over the pictures.
    pub head: f64,
    pub foot: f64,
}

/// Who there is to see. A picture is so many times as high as it's wide.
#[derive(Clone, Debug, Default)]
pub struct People {
    /// Nothing for whoever has no camera on.
    pub others: Vec<Option<f64>>,
    pub you: Option<f64>,
    /// Which of the others is to be large, with everybody else small.
    pub large: Option<usize>,
    /// Which of them shares a screen.
    pub screen: Option<(usize, f64)>,
    /// The corner you're in.
    pub right: bool,
    pub low: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// It fills the display together with the others.
    #[default]
    Filling,
    /// It has the whole display.
    Whole,
    /// It lies over them.
    Small,
    /// It does as well, and doesn't move: there's no camera on.
    Round,
}

/// Where a picture is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pane {
    pub kind: Kind,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A straight piece of the line, between pictures.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub from: (f64, f64),
    pub to: (f64, f64),
    /// Who's above it and below it, or on its left and right: their voices
    /// shake it.
    pub beside: Vec<usize>,
    /// Whose colour it has. Without, it goes from one's to the other's.
    pub of: Option<usize>,
}

/// Where one piece meets another, and is tied round it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knot {
    pub x: f64,
    pub y: f64,
    /// What it's tied round goes up and down, not across.
    pub upright: bool,
    pub of: usize,
}

/// Everybody goes by their number: the others as they were given, then you,
/// then the shared screen.
#[derive(Clone, Debug, Default)]
pub struct Panes {
    pub people: Vec<Pane>,
    pub screen: Option<Pane>,
    pub pieces: Vec<Piece>,
    pub knots: Vec<Knot>,
    /// The small ones on their own piece of the line, one after the other. It
    /// goes on to the edge of the display.
    pub strung: Vec<usize>,
    /// Who has the display to themselves: that's where it leads.
    pub beyond: Option<usize>,
}

#[derive(Clone, Copy)]
struct Area {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Area {
    fn pane(self, kind: Kind) -> Pane {
        Pane { kind, x: self.x, y: self.y, width: self.width, height: self.height }
    }

    /// As much of it as suits a picture that has it for itself.
    fn around(self, shape: f64) -> Self {
        let ratio = shape * self.width / self.height;
        if ratio.min(1.0 / ratio) > SEEN * 0.85 {
            return self;
        }
        let width = self.width.min(self.height / shape / SEEN);
        let height = self.height.min(self.width * shape / SEEN);
        let (x, y) = (self.x + (self.width - width) / 2.0, self.y + (self.height - height) / 2.0);
        Self { x, y, width, height }
    }
}

pub fn panes(people: &People, display: &Display) -> Panes {
    let whole = Area { x: 0.0, y: 0.0, width: display.width, height: display.height };
    let you = people.others.len();
    let mut panes = Panes { people: vec![Pane::default(); you + 1], ..Panes::default() };
    if you == 0 {
        // Until somebody comes.
        panes.people[you] = whole.around(people.you.unwrap_or(1.0)).pane(Kind::Whole);
        return panes;
    }
    let shape = |at: usize| if at == you { people.you } else { people.others[at] };
    let large = people.large.filter(|&at| at < you && shape(at).is_some());
    let mut cameras: Vec<usize> = (0..you).filter(|&at| shape(at).is_some() && large != Some(at)).collect();
    // Upright ones, side by side, get a row that's higher than one of these.
    cameras.sort_by_key(|&at| shape(at) > Some(1.0));

    // The others, small, from the far end of the line.
    let mut small: Vec<(usize, Option<f64>)> = vec![];
    let mut among = false;
    if let Some((at, shape)) = large.zip(large.and_then(shape)) {
        panes.people[at] = whole.around(shape).pane(Kind::Whole);
        panes.beyond = Some(at);
        small.extend(people.screen.map(|(_, shape)| (you + 1, Some(shape))));
        small.extend(cameras.iter().map(|&at| (at, people.others[at])));
    } else {
        let mut room = whole;
        if let Some((of, shape)) = people.screen {
            let (screen, piece, rest) = share(shape, display, of);
            (panes.screen, room) = (Some(screen), rest);
            panes.pieces.push(piece);
        }
        let shapes = |these: &[usize]| -> Vec<f64> { these.iter().filter_map(|&at| shape(at)).collect() };
        let mut rows = Rows::best(&shapes(&cameras), room, false);
        if people.you.is_some() && !cameras.is_empty() {
            let all = [&cameras[..], &[you]].concat();
            let with_you = Rows::best(&shapes(&all), room, true);
            // In a narrow room you'd cover somebody. And beside only one, a computer's wide picture leaves room.
            let narrow = room.width.min(room.height) < display.width.min(display.height) / 2.0;
            if cameras.len() > 2 || narrow || cameras.len() == 1 && with_you.score > rows.score * 1.2 {
                (rows, cameras, among) = (with_you, all, true);
            }
        }
        rows.fill(&cameras, room, &mut panes);
        if let [only] = cameras[..] {
            panes.people[only] = room.around(shapes(&cameras)[0]).pane(Kind::Filling);
            panes.beyond = Some(only);
        }
        give(&mut panes.pieces, &cameras);
    }
    small.extend((0..you).filter(|&at| shape(at).is_none()).map(|at| (at, None)));
    if !among {
        small.push((you, people.you));
    }
    let yours = if large.is_some() && small.len() > 1 {
        74.0
    } else if cameras.len() == 1 && small.len() == 1 {
        104.0
    } else {
        86.0
    };
    string(&small, (!among).then_some(yours), people, display, &mut panes);
    panes.knots = knots(&panes.pieces);
    panes
}

/// A shared screen, as large as it can be with some room left for the cameras,
/// under it or beside it; the piece of the line between them; and that room.
fn share(shape: f64, display: &Display, of: usize) -> (Pane, Piece, Area) {
    let (width, height) = (display.width, display.height);
    let least = width.min(height) * 0.3;
    let (screen, rest, from, to);
    if height > width {
        let high = (width * shape).min(height - display.top - GAP - least);
        let end = display.top + high + GAP;
        screen = Area { x: (width - high / shape) / 2.0, y: display.top, width: high / shape, height: high };
        rest = Area { x: 0.0, y: end, width, height: height - end };
        (from, to) = ((0.0, end - GAP / 2.0), (width, end - GAP / 2.0));
    } else {
        let wide = (height / shape).min(width - display.left - GAP - least);
        let end = display.left + wide + GAP;
        screen = Area { x: display.left, y: (height - wide * shape) / 2.0, width: wide, height: wide * shape };
        rest = Area { x: end, y: 0.0, width: width - end, height };
        (from, to) = ((end - GAP / 2.0, 0.0), (end - GAP / 2.0, height));
    }
    (screen.pane(Kind::Filling), Piece { from, to, beside: vec![of], of: Some(of) }, rest)
}

/// Pictures in rows.
struct Rows {
    /// How many are in each, and how high it is.
    rows: Vec<(usize, f64)>,
    /// How much there's to see of everybody.
    score: f64,
}

impl Rows {
    fn best(shapes: &[f64], room: Area, with_you: bool) -> Self {
        // More of them beside each other are too narrow.
        let most = if room.width > room.height { 5 } else { 3 };
        let mut best = Self { rows: vec![], score: 0.0 };
        if shapes.is_empty() {
            return best;
        }
        for split in splits(shapes.len(), most) {
            let rows = Self::new(&split, shapes, room, with_you);
            if rows.score > best.score + 1e-6 {
                best = rows;
            }
        }
        best
    }

    fn new(split: &[usize], shapes: &[f64], room: Area, with_you: bool) -> Self {
        let wide = |count: usize| (room.width - GAP * (count - 1) as f64) / count as f64;
        let high = room.height - GAP * (split.len() - 1) as f64;
        let mut left = shapes;
        let mut wanted: Vec<f64> = split
            .iter()
            .map(|&count| {
                let (these, others) = left.split_at(count);
                left = others;
                let mean = these.iter().sum::<f64>() / count as f64 * wide(count);
                mean.min(room.height).max(room.height * 0.16)
            })
            .collect();
        // You aren't larger than anybody else.
        if with_you && split.len() > 1 && split.last() == Some(&1) {
            let least = wanted.iter().copied().fold(f64::INFINITY, f64::min);
            *wanted.last_mut().expect("a row") = least;
        }
        // Not quite as different as they'd like to be.
        let sum: f64 = wanted.iter().map(|high| high.powf(0.45)).sum();
        let rows: Vec<_> =
            split.iter().zip(&wanted).map(|(&count, wanted)| (count, high * wanted.powf(0.45) / sum)).collect();

        let mut left = shapes.iter();
        let (mut score, mut least, mut all, mut most) = (0.0, f64::INFINITY, 0.0, 0.0);
        for (at, &(count, high)) in rows.iter().enumerate() {
            let area = wide(count) * high;
            if with_you && at > 0 && at + 1 == rows.len() && count == 1 && area > most * 1.001 {
                return Self { rows, score: 0.0 };
            }
            for shape in left.by_ref().take(count) {
                let ratio = shape * wide(count) / high;
                // It's enough if a little more than half of it is there: that's where the face is.
                score += area * (ratio.min(1.0 / ratio) / 0.55).min(1.0);
                all += area;
            }
            (least, most) = (area.min(least), area.max(most));
        }
        let even = least / (all / shapes.len() as f64);
        Self { rows, score: score / (room.width * room.height) * even.powf(0.25) }
    }

    /// Everybody gets their place, and the line runs between them.
    fn fill(&self, who: &[usize], room: Area, panes: &mut Panes) {
        let mut left = who;
        let mut y = room.y;
        // Who's in the row above, and where that ends.
        let mut above: &[usize] = &[];
        for (at, &(count, height)) in self.rows.iter().enumerate() {
            let (these, others) = left.split_at(count);
            left = others;
            let last = at + 1 == self.rows.len();
            let width = (room.width - GAP * (count - 1) as f64) / count as f64;
            let x = |at: usize| room.x + at as f64 * (width + GAP);
            for (at, &who) in these.iter().enumerate() {
                panes.people[who] = Area { x: x(at), y, width, height }.pane(Kind::Filling);
            }
            if at > 0 {
                across(above, these, room, y - GAP / 2.0, &mut panes.pieces);
            }
            let from = if at > 0 || room.y > 0.0 { y - GAP / 2.0 } else { y };
            let to = if last { y + height } else { y + height + GAP / 2.0 };
            for (at, pair) in these.windows(2).enumerate() {
                let x = x(at + 1) - GAP / 2.0;
                panes.pieces.push(Piece { from: (x, from), to: (x, to), beside: pair.to_vec(), of: None });
            }
            above = these;
            y += height + GAP;
        }
    }
}

/// The line between two rows, in as many pieces as there are pairs.
fn across(above: &[usize], under: &[usize], room: Area, y: f64, pieces: &mut Vec<Piece>) {
    let from = if room.x > 0.0 { room.x - GAP / 2.0 } else { room.x };
    let place = |part: f64| if part == 0.0 { from } else { room.x + part * room.width };
    let parts = |count: usize| (1..count).map(move |at| at as f64 / count as f64);
    let mut cuts: Vec<f64> = [0.0, 1.0].into_iter().chain(parts(above.len())).chain(parts(under.len())).collect();
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| *a - *b < 1e-9);
    for pair in cuts.windows(2) {
        let middle = (pair[0] + pair[1]) / 2.0;
        let at = |row: &[usize]| row[(middle * row.len() as f64) as usize];
        let (from, to) = ((place(pair[0]), y), (place(pair[1]), y));
        pieces.push(Piece { from, to, beside: vec![at(above), at(under)], of: None });
    }
}

/// In how many ways so many pictures can be in rows, from the first to the last.
fn splits(count: usize, most: usize) -> Vec<Vec<usize>> {
    if count == 0 {
        return vec![vec![]];
    }
    // There are too many, and with so many pictures all of them had better be of one size.
    if count > 8 {
        return (count.div_ceil(most)..=count)
            .flat_map(|rows| {
                let row = |at: usize| count / rows + usize::from(at < count % rows);
                let more_first: Vec<_> = (0..rows).map(row).collect();
                [more_first.iter().rev().copied().collect(), more_first]
            })
            .collect();
    }
    let first = 1..=most.min(count);
    first
        .flat_map(|first| splits(count - first, most).into_iter().map(move |rest| [&[first], &rest[..]].concat()))
        .collect()
}

/// Everybody gets a piece that's beside them, as far as there are enough.
fn give(pieces: &mut [Piece], who: &[usize]) {
    let mut waiting = who.to_vec();
    let mine = |pieces: &[Piece], who: usize| -> Vec<usize> {
        (0..pieces.len()).filter(|&at| pieces[at].of.is_none() && pieces[at].beside.contains(&who)).collect()
    };
    // Whoever has the fewest to choose from is first, and takes the one that fewest others wait for.
    while let Some(next) = (0..waiting.len()).min_by_key(|&at| mine(pieces, waiting[at]).len()) {
        let who = waiting.remove(next);
        let wanted = |at: &usize| pieces[*at].beside.iter().filter(|other| waiting.contains(other)).count();
        if let Some(at) = mine(pieces, who).into_iter().rev().min_by_key(wanted) {
            pieces[at].of = Some(who);
        }
    }
}

/// Where a piece ends at another one that goes the other way.
fn knots(pieces: &[Piece]) -> Vec<Knot> {
    let upright = |piece: &Piece| piece.from.0 == piece.to.0;
    let near = |a: f64, b: f64| (a - b).abs() < 0.5;
    // It's somewhere along it; `through` if it isn't one of the ends.
    let along = |piece: &Piece, (x, y): (f64, f64), through: bool| {
        let (off, at, from, to) = if upright(piece) {
            (piece.from.0 - x, y, piece.from.1, piece.to.1)
        } else {
            (piece.from.1 - y, x, piece.from.0, piece.to.0)
        };
        let more = if through { -0.5 } else { 0.5 };
        off.abs() < 0.5 && at > from - more && at < to + more
    };
    let mut knots: Vec<Knot> = vec![];
    for piece in pieces {
        for (x, y) in [piece.from, piece.to] {
            let meets = pieces.iter().any(|other| upright(other) != upright(piece) && along(other, (x, y), false));
            if !meets || knots.iter().any(|knot| near(knot.x, x) && near(knot.y, y)) {
                continue;
            }
            let mut up_and_down = pieces.iter().filter(|piece| upright(piece) && along(piece, (x, y), false));
            let goes_on = up_and_down.clone().count() > 1 || up_and_down.any(|piece| along(piece, (x, y), true));
            // The colour of what comes from the left, as people read.
            let across = || pieces.iter().filter(|piece| !upright(piece) && along(piece, (x, y), false));
            let of = across().min_by(|a, b| a.from.0.total_cmp(&b.from.0)).unwrap_or(piece);
            knots.push(Knot { x, y, upright: goes_on, of: of.of.unwrap_or(of.beside[0]) });
        }
    }
    knots
}

/// The small ones, one beside the other, up to the corner. `yours`: how wide
/// you are there, if you're one of them, and have an upright picture.
fn string(small: &[(usize, Option<f64>)], yours: Option<f64>, people: &People, display: &Display, panes: &mut Panes) {
    // On a tablet they're larger.
    let scale = (display.width.min(display.height) / 390.0).clamp(0.8, 1.5);
    let you = people.others.len();
    // Of the same area, whichever way it's held.
    let size = |wide: f64, shape: f64| {
        let shape = shape.clamp(2.0 / 3.0, 1.5);
        let width = wide * scale * (1.5 / shape).sqrt();
        (width, width * shape)
    };
    let mut sizes: Vec<(f64, f64)> = small
        .iter()
        .map(|&(who, shape)| match shape {
            Some(shape) => size(yours.filter(|_| who == you).unwrap_or(58.0), shape),
            None if who == you => (58.0 * scale, 58.0 * scale),
            None => (50.0 * scale, 50.0 * scale),
        })
        .collect();
    let edge = EDGE + if people.right { display.right } else { display.left };
    // What's too much is taken from the others.
    let (others, own) = sizes.split_at_mut(small.len() - usize::from(yours.is_some()));
    let own = own.first().map_or(0.0, |(width, _)| width + BESIDE);
    let wide: f64 = others.iter().map(|(width, _)| width + BESIDE).sum();
    let room = display.width - EDGE - display.left - display.right - EDGE - own;
    let fit = (room / wide.max(1.0)).min(1.0);
    others.iter_mut().for_each(|size| *size = (size.0 * fit, size.1 * fit));

    let half = sizes.iter().map(|&(_, height)| height / 2.0).fold(0.0, f64::max);
    // Whoever's round has their name under them.
    let names = small.iter().any(|&(who, shape)| who != you && shape.is_none());
    let under = if names { half.max(25.0 * scale + 29.0) } else { half };
    let middle =
        if people.low || yours.is_none() { display.height - display.foot - under } else { display.head + half };
    let mut from_edge = edge;
    for (at, (&(who, shape), &(width, height))) in small.iter().zip(&sizes).enumerate().rev() {
        let off = match small.len() - 1 - at {
            0 => 0.0,
            // Not like a row of buttons.
            odd if odd % 2 == 1 => 5.0,
            _ => -4.0,
        };
        let x = if people.right { display.width - from_edge - width } else { from_edge };
        let kind = if shape.is_some() { Kind::Small } else { Kind::Round };
        let pane = Pane { kind, x, y: middle + off - height / 2.0, width, height };
        if who > you {
            panes.screen = Some(pane);
        } else {
            panes.people[who] = pane;
        }
        from_edge += width + BESIDE * fit;
    }
    panes.strung = small.iter().map(|&(who, _)| who).collect();
}

#[cfg(test)]
mod tests {
    use super::*;

    const UPRIGHT: f64 = 16.0 / 9.0;
    const WIDE: f64 = 9.0 / 16.0;

    /// An iPhone held upright, with the buttons there.
    const PHONE: Display =
        Display { width: 393.0, height: 852.0, top: 59.0, left: 0.0, right: 0.0, head: 125.0, foot: 128.0 };
    const SIDEWAYS: Display =
        Display { width: 852.0, height: 393.0, top: 0.0, left: 59.0, right: 59.0, head: 66.0, foot: 89.0 };
    const TABLET: Display =
        Display { width: 1180.0, height: 820.0, top: 24.0, left: 0.0, right: 0.0, head: 90.0, foot: 114.0 };

    fn people(others: &[f64], you: f64) -> People {
        let camera = |shape: &f64| (*shape > 0.0).then_some(*shape);
        let others = others.iter().map(camera).collect();
        People { others, you: camera(&you), right: true, low: true, ..People::default() }
    }

    fn at(pane: Pane) -> (Kind, [i32; 4]) {
        (pane.kind, [pane.x, pane.y, pane.width, pane.height].map(|number| number.round() as i32))
    }

    /// How many there are in each row.
    fn rows(panes: &Panes) -> Vec<usize> {
        let mut rows: Vec<f64> =
            panes.people.iter().filter(|pane| pane.kind == Kind::Filling).map(|pane| pane.y).collect();
        rows.sort_by(f64::total_cmp);
        rows.chunk_by(|a, b| b - a < 1.0).map(<[f64]>::len).collect()
    }

    /// Whether two of them lie over each other.
    fn meet(a: Pane, b: Pane) -> bool {
        a.x + a.width > b.x + 0.01
            && b.x + b.width > a.x + 0.01
            && a.y + a.height > b.y + 0.01
            && b.y + b.height > a.y + 0.01
    }

    fn area(pane: Pane) -> f64 {
        pane.width * pane.height
    }

    /// Something like chance, the same each time.
    struct Dice(u64);

    impl Dice {
        fn next(&mut self, most: usize) -> usize {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) as usize % most
        }

        fn camera(&mut self, none: usize) -> Option<f64> {
            (self.next(10) >= none).then(|| [UPRIGHT, WIDE, 4.0 / 3.0, 0.75, 1.0, 2.1][self.next(6)])
        }
    }

    /// Many calls, each on one of the displays.
    fn calls() -> impl Iterator<Item = (People, Display)> {
        let mut dice = Dice(7);
        (0..4000).map(move |_| {
            let others: Vec<_> = (0..1 + dice.next(14)).map(|_| dice.camera(3)).collect();
            let count = others.len();
            let people = People {
                you: dice.camera(3),
                large: (dice.next(3) == 0).then(|| dice.next(count)),
                screen: (dice.next(3) == 0).then(|| (dice.next(count), [WIDE, 0.43, 2.1][dice.next(3)])),
                right: dice.next(2) == 0,
                low: dice.next(2) == 0,
                others,
            };
            (people, [PHONE, SIDEWAYS, TABLET][dice.next(3)])
        })
    }

    #[test]
    fn until_somebody_comes_you_fill_the_display() {
        let alone = panes(&people(&[], UPRIGHT), &PHONE);
        assert_eq!(alone.people.iter().copied().map(at).collect::<Vec<_>>(), [(Kind::Whole, [0, 0, 393, 852])]);
        assert!(alone.pieces.is_empty() && alone.strung.is_empty());
    }

    #[test]
    fn one_other_fills_the_display_and_you_are_in_the_corner() {
        let two = panes(&people(&[UPRIGHT], UPRIGHT), &PHONE);
        assert_eq!(at(two.people[0]), (Kind::Filling, [0, 0, 393, 852]));
        assert_eq!(at(two.people[1]), (Kind::Small, [274, 567, 105, 157]));
        assert_eq!((two.strung, two.beyond, two.pieces.len()), (vec![1], Some(0), 0));

        let elsewhere = People { right: false, low: false, ..people(&[UPRIGHT], UPRIGHT) };
        assert_eq!(at(panes(&elsewhere, &PHONE).people[1]), (Kind::Small, [14, 125, 105, 157]));
        // Clear of what the phone needs at its sides; and as large if it's held that way.
        let sideways = panes(&people(&[WIDE], WIDE), &SIDEWAYS);
        assert_eq!(at(sideways.people[1]), (Kind::Small, [622, 199, 157, 105]));
        assert_eq!(at(panes(&people(&[UPRIGHT], 0.0), &PHONE).people[1]), (Kind::Round, [321, 666, 58, 58]));
    }

    #[test]
    fn beside_a_computer_you_each_get_half() {
        let two = panes(&people(&[WIDE], UPRIGHT), &PHONE);
        assert_eq!(
            two.people.iter().copied().map(at).collect::<Vec<_>>(),
            [(Kind::Filling, [0, 0, 393, 422]), (Kind::Filling, [0, 430, 393, 422]),]
        );
        let line = Piece { from: (0.0, 426.0), to: (393.0, 426.0), beside: vec![0, 1], of: Some(0) };
        assert_eq!((two.pieces, two.beyond, two.strung), (vec![line], None, vec![]));
    }

    #[test]
    fn a_wide_picture_is_not_enlarged_beyond_measure() {
        for (people, at_) in
            [(people(&[WIDE], 0.0), 0), (People { large: Some(1), ..people(&[UPRIGHT, WIDE], UPRIGHT) }, 1)]
        {
            let pane = panes(&people, &PHONE).people[at_];
            assert_eq!(at(pane).1, [0, 150, 393, 553]);
        }
        // A little too much is better than a gap.
        let tablet = panes(&People { large: Some(0), ..people(&[UPRIGHT, UPRIGHT], WIDE) }, &TABLET);
        assert_eq!(at(tablet.people[0]).1, [0, 0, 1180, 820]);
    }

    #[test]
    fn a_few_are_in_rows() {
        let kinds = |people: &People| panes(people, &PHONE).people.iter().map(|pane| pane.kind).collect::<Vec<_>>();
        use Kind::{Filling, Round, Small, Whole};
        assert_eq!(kinds(&people(&[UPRIGHT, UPRIGHT], UPRIGHT)), [Filling, Filling, Small]);
        assert_eq!(kinds(&people(&[UPRIGHT, UPRIGHT, UPRIGHT], UPRIGHT)), [Filling; 4]);
        assert_eq!(kinds(&people(&[UPRIGHT, 0.0, UPRIGHT], UPRIGHT)), [Filling, Round, Filling, Small]);
        assert_eq!(kinds(&people(&[UPRIGHT, UPRIGHT, UPRIGHT], 0.0)), [Filling, Filling, Filling, Round]);
        let large = People { large: Some(1), ..people(&[UPRIGHT, UPRIGHT, 0.0], UPRIGHT) };
        assert_eq!(kinds(&large), [Small, Whole, Round, Small]);
        // Whoever has no camera on can't be large.
        let nobody = People { large: None, ..large.clone() };
        assert_eq!(panes(&People { large: Some(2), ..large }, &PHONE).people, panes(&nobody, &PHONE).people);
        assert_eq!(kinds(&nobody), [Filling, Filling, Round, Small]);

        // The wide one has the first row for itself, and you're the last.
        let five = panes(&people(&[UPRIGHT, WIDE, UPRIGHT, UPRIGHT], UPRIGHT), &PHONE);
        let places: Vec<_> = five.people.iter().copied().map(|pane| at(pane).1).collect();
        assert_eq!(
            places,
            [[0, 251, 193, 296], [0, 0, 393, 243], [201, 251, 193, 296], [0, 556, 193, 296], [201, 556, 193, 296],]
        );
        // Three beside each other are narrow, but there's more to see of them than in a third row.
        let five = panes(&people(&[UPRIGHT; 4], UPRIGHT), &PHONE);
        assert_eq!(rows(&five), [2, 3]);
        // As much of one as of the other, rather than one that's large.
        assert_eq!(rows(&panes(&people(&[UPRIGHT, WIDE, UPRIGHT], UPRIGHT), &PHONE)), [2, 2]);
        // The wide ones are together in the first row, and it's them who get more room.
        let many = [&[UPRIGHT; 6][..], &[WIDE; 2]].concat();
        let many = panes(&people(&many, UPRIGHT), &PHONE);
        assert_eq!(rows(&many), [2, 2, 2, 3]);
        assert!(many.people[6..8].iter().all(|pane| pane.y == 0.0));
    }

    #[test]
    fn it_is_tied_in_the_right_colour() {
        let five = panes(&people(&[UPRIGHT, WIDE, UPRIGHT, UPRIGHT], UPRIGHT), &PHONE);
        // Tied where a piece ends at another one, or goes across it.
        let knots: Vec<_> =
            five.knots.iter().map(|knot| (knot.x as i32, knot.y as i32, knot.upright, knot.of)).collect();
        assert_eq!(knots, [(196, 247, false, 1), (196, 551, true, 3)]);
    }

    #[test]
    fn the_small_ones_hang_on_the_line() {
        let large = People { large: Some(1), ..people(&[UPRIGHT, UPRIGHT, UPRIGHT, 0.0], UPRIGHT) };
        let all = panes(&large, &PHONE);
        assert_eq!((&all.strung[..], all.beyond), (&[0, 2, 3, 4][..], Some(1)));
        let small: Vec<Pane> = all.strung.iter().map(|&at| all.people[at]).collect();
        let middle = |pane: Pane| pane.y + pane.height / 2.0;
        for pair in small.windows(2) {
            assert!((pair[1].x - pair[0].x - pair[0].width - 19.0).abs() < 0.01, "{small:?}");
            // Not like a row of buttons.
            assert!((middle(pair[1]) - middle(pair[0])).abs() > 3.0, "{small:?}");
        }
        assert_eq!(small[3].x + small[3].width, 393.0 - 14.0);
        // Turned to one side, only that side of the phone needs room for itself.
        let turned = Display { right: 0.0, ..SIDEWAYS };
        let you = |right: bool| panes(&People { right, ..people(&[WIDE], WIDE) }, &turned).people[1];
        assert_eq!((you(true).x + you(true).width, you(false).x), (852.0 - 14.0, 59.0 + 14.0));
        // Names are under the round ones, and above the buttons.
        let names = panes(&people(&[UPRIGHT, 0.0], 0.0), &PHONE).people[1];
        assert!(names.y + names.height + 23.0 <= 852.0 - 128.0, "{names:?}");
    }

    #[test]
    fn a_shared_screen_has_the_cameras_beside_it() {
        let shared = People { screen: Some((0, WIDE)), ..people(&[WIDE, UPRIGHT], UPRIGHT) };
        let upright = panes(&shared, &PHONE);
        assert_eq!(at(upright.screen.unwrap()).1, [0, 59, 393, 221]);
        assert_eq!(
            upright.pieces[0],
            Piece { from: (0.0, 284.0625), to: (393.0, 284.0625), beside: vec![0], of: Some(0) }
        );
        assert!(upright.people[..2].iter().all(|pane| pane.kind == Kind::Filling && pane.y > 288.0));
        assert_eq!(upright.people[2].kind, Kind::Small);
        // There you'd cover them: so you're among them.
        let sideways = panes(&shared, &SIDEWAYS);
        assert_eq!(at(sideways.screen.unwrap()).1, [59, 9, 667, 375]);
        assert!(sideways.people.iter().all(|pane| pane.kind == Kind::Filling && pane.x > 733.0));
        assert_eq!(sideways.pieces[0].from.0, sideways.pieces[0].to.0);
        // The line between them begins at the one beside the screen.
        let three = panes(&People { screen: Some((0, WIDE)), ..people(&[UPRIGHT; 3], 0.0) }, &SIDEWAYS);
        assert!(three.pieces.len() > 1);
        assert!(three.pieces[1..].iter().all(|piece| piece.from.0 == three.pieces[0].from.0), "{:?}", three.pieces);
        // A phone's screen is in the middle, and there's only room for one row under it.
        let phones = People { screen: Some((0, 2.1)), ..people(&[UPRIGHT; 3], UPRIGHT) };
        let phones = panes(&phones, &PHONE);
        let screen = phones.screen.unwrap();
        assert!((screen.x * 2.0 + screen.width - 393.0).abs() < 0.01, "{screen:?}");
        assert_eq!(rows(&phones), [4]);
        // Under a wide one, four beside each other would be nothing but noses.
        let many = People { screen: Some((0, WIDE)), ..people(&[UPRIGHT; 6], UPRIGHT) };
        assert_eq!(rows(&panes(&many, &PHONE)), [2, 2, 3]);
        // It's small as well while somebody is large, at the far end of the line.
        let large = panes(&People { large: Some(1), ..shared }, &PHONE);
        assert_eq!((large.screen.unwrap().kind, large.strung), (Kind::Small, vec![3, 0, 2]));
    }

    #[test]
    fn everybody_has_room() {
        for (people, display) in calls() {
            let case = format!("{people:?} {display:?}");
            let panes = panes(&people, &display);
            let you = people.others.len();
            let mut filling: Vec<Pane> = vec![];
            for (who, &pane) in panes.people.iter().enumerate() {
                let camera = if who == you { people.you } else { people.others[who] };
                assert_eq!(pane.kind == Kind::Round, camera.is_none(), "{case}");
                assert!(pane.width >= 8.0 && pane.height >= 8.0, "{pane:?} {case}");
                assert!(pane.x >= -0.01 && pane.x + pane.width <= display.width + 0.01, "{pane:?} {case}");
                assert!(pane.y >= -0.01 && pane.y + pane.height <= display.height + 0.01, "{pane:?} {case}");
                assert_eq!(panes.strung.contains(&who), matches!(pane.kind, Kind::Small | Kind::Round), "{case}");
                filling.extend((pane.kind == Kind::Filling).then_some(pane));
            }
            filling.extend(panes.screen.filter(|pane| pane.kind == Kind::Filling));
            for (at, &one) in filling.iter().enumerate() {
                assert!(filling[at + 1..].iter().all(|&other| !meet(one, other)), "{case}");
            }
            // They leave nothing but the gaps.
            if people.screen.is_none() && filling.len() > 1 {
                let gaps =
                    panes.pieces.iter().map(|piece| (piece.to.0 - piece.from.0 + piece.to.1 - piece.from.1) * GAP);
                let whole = filling.iter().copied().map(area).sum::<f64>() + gaps.sum::<f64>();
                assert!((whole / (display.width * display.height) - 1.0).abs() < 0.01, "{whole} {case}");
            }
            // The small ones neither, and they stay clear of what's at the edges.
            let strung: Vec<Pane> = panes
                .strung
                .iter()
                .map(|&at| if at > you { panes.screen.unwrap() } else { panes.people[at] })
                .collect();
            for (at, &one) in strung.iter().enumerate() {
                assert!(strung[at + 1..].iter().all(|&other| !meet(one, other)), "{case}");
                assert!(one.x >= EDGE + display.left - 0.01, "{one:?} {case}");
                assert!(one.x + one.width <= display.width - EDGE - display.right + 0.01, "{one:?} {case}");
                assert!(
                    one.y >= display.head - 10.0 && one.y + one.height <= display.height - display.foot + 10.0,
                    "{one:?} {case}"
                );
            }
            // You're at the end of it.
            assert!(
                panes.strung.is_empty() || !panes.strung.contains(&you) || panes.strung.last() == Some(&you),
                "{case}"
            );
        }
    }

    #[test]
    fn you_are_never_the_largest() {
        let filmed = |people: &People| people.you.is_some() && people.others.iter().any(Option::is_some);
        for (people, display) in calls().filter(|(people, _)| filmed(people)) {
            let panes = panes(&people, &display);
            let (you, others) = panes.people.split_last().unwrap();
            assert!(others.iter().any(|&other| area(other) >= area(*you) - 0.01), "{people:?} {display:?}");
        }
    }

    #[test]
    fn the_line_runs_through_the_gaps() {
        for (people, display) in calls() {
            let case = format!("{people:?} {display:?}");
            let panes = panes(&people, &display);
            let filling: Vec<usize> =
                (0..panes.people.len()).filter(|&at| panes.people[at].kind == Kind::Filling).collect();
            for piece in &panes.pieces {
                let ((x, y), (a, b)) = (piece.from, piece.to);
                assert!((x == a) != (y == b) && a >= x && b >= y, "{piece:?} {case}");
                assert!(piece.of.is_none_or(|of| piece.beside.contains(&of)), "{piece:?} {case}");
                let through = Pane { kind: Kind::Small, x, y, width: (a - x).max(0.1), height: (b - y).max(0.1) };
                assert!(filling.iter().all(|&at| !meet(panes.people[at], through)), "{piece:?} {case}");
                assert!(!meet(panes.screen.unwrap_or_default(), through), "{piece:?} {case}");
                // Whoever's beside it really is: no further away than half the gap.
                let wider = Pane {
                    x: x - GAP / 2.0 - 0.1,
                    y: y - GAP / 2.0 - 0.1,
                    width: a - x + GAP + 0.2,
                    height: b - y + GAP + 0.2,
                    ..through
                };
                let shares = people.screen.map(|(who, _)| who);
                for &who in &piece.beside {
                    let beside =
                        meet(panes.people[who], wider) || shares == Some(who) && meet(panes.screen.unwrap(), wider);
                    assert!(beside, "{who} {piece:?} {case}");
                }
            }
            // As long as there are enough, everybody has one of their own.
            let owns = |who: usize| panes.pieces.iter().any(|piece| piece.of == Some(who));
            let pieces = panes.pieces.iter().filter(|piece| piece.beside.len() == 2).count();
            if filling.len() > 3 && pieces >= filling.len() {
                assert!(filling.iter().filter(|&&who| !owns(who)).count() <= 1, "{case}");
            }
        }
    }

    #[test]
    fn it_is_tied_wherever_it_meets() {
        for (people, display) in calls() {
            let case = format!("{people:?} {display:?}");
            let panes = panes(&people, &display);
            let on = |piece: &Piece, knot: &Knot| {
                (piece.from.0 - 0.5..=piece.to.0 + 0.5).contains(&knot.x)
                    && (piece.from.1 - 0.5..=piece.to.1 + 0.5).contains(&knot.y)
            };
            for knot in &panes.knots {
                let (up, across): (Vec<_>, Vec<_>) =
                    panes.pieces.iter().filter(|piece| on(piece, knot)).partition(|piece| piece.from.0 == piece.to.0);
                assert!(!up.is_empty() && !across.is_empty(), "{knot:?} {case}");
                assert!(across.iter().any(|piece| piece.beside.contains(&knot.of)), "{knot:?} {case}");
            }
            // Pieces that go down begin and end at a knot, unless that's at the display's edge.
            for piece in panes.pieces.iter().filter(|piece| piece.from.0 == piece.to.0) {
                for (x, y) in [piece.from, piece.to] {
                    let edge = y < 0.5 || y > display.height - 0.5;
                    let tied = panes.knots.iter().any(|knot| (knot.x - x).abs() < 0.5 && (knot.y - y).abs() < 0.5);
                    assert!(edge || tied, "{piece:?} {case}");
                }
            }
        }
    }

    #[test]
    fn so_many_are_worked_out_quickly() {
        // Not all the ways there are, by the thousand.
        assert!((9..60).all(|count| splits(count, 3).len() <= 2 * count && splits(count, 5).len() <= 2 * count));
        for count in 1..60 {
            for split in splits(count, 3) {
                assert_eq!(split.iter().sum::<usize>(), count);
                assert!(split.iter().all(|&row| (1..=3).contains(&row)), "{split:?}");
            }
        }
    }

    /// Whatever a phone says while it lays out the call.
    #[test]
    fn a_display_without_room_is_no_mistake() {
        for size in [0.0, 1e-9, 0.1, 1.0, 40.0, -1.0, f64::NAN] {
            for others in 0..10 {
                for display in [
                    Display { width: size, ..PHONE },
                    Display { height: size, ..PHONE },
                    Display { width: size, height: size, ..PHONE },
                    Display { width: 0.0, height: size, top: 0.0, left: 0.0, right: 0.0, head: 0.0, foot: 0.0 },
                    Display { width: size, height: size, top: 0.0, left: 0.0, right: 0.0, head: 0.0, foot: 0.0 },
                ] {
                    panes(&people(&vec![UPRIGHT; others], WIDE), &display);
                }
            }
        }
    }
}
