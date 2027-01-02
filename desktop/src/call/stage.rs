//! Where everybody is in a call: on one line, with their picture in a ring or,
//! with a camera, as a tile; or one of them large and the others on the line
//! below. It sways when somebody talks, and they glide from one place to the
//! next.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    time::{Duration, Instant},
};

use adw::{prelude::*, subclass::prelude::*};
use gtk::{gdk, glib, graphene, gsk};

use super::user_of;
use crate::{
    look::{self, Hue, Ink, Landing, Line, Moving, Pages, Rows, STEP, Seat, Shade, Tied, Whereabouts},
    zoom::{px, zoom},
};

const WIDE: f64 = 16.0 / 9.0;
/// Between what's large and the others below it, where they aren't tied.
const GAP: f64 = 14.0;
/// Between tiles that are tied to each other: the line has to be seen.
const BESIDE: f64 = 44.0;
const BELOW: f64 = 40.0;
/// Beside small ones that's at least this much of a tile's width.
const SHORT: f64 = 1.0 / 3.0;
/// And between them and the edge, where it goes around.
const AROUND: f64 = 16.0;
/// Room for the name under a picture.
const NAME: f64 = 32.0;
/// And for a line more, like "Waiting for others…", where it's on top.
const NEWS: f64 = 18.0;
/// Between the small tile and the edges.
const MARGIN: f64 = 12.0;
/// And between all of them and the edges: whoever talks has a shine around
/// them.
const SHINE: f64 = 10.0;
/// What's left for them at least where something is at the lower edge.
const LEAST_ABOVE_FOOT: i32 = 140;
/// How thick the line is, and around those who are small.
const THICK: f64 = 5.0;
const THIN: f64 = 3.2;
/// Around a tile.
const EDGE: f64 = 4.0;
const GLIDE_MS: u32 = 260;
/// The same while the window gets another size, which takes about that long.
const WITH_WINDOW_MS: u32 = 300;
/// Moved less than this, it was a click.
const DRAG_FROM: f64 = 8.0;
/// How many seconds they sway by themselves after something happened.
const LIVELY: f64 = 7.0;
/// And how long somebody is on their way out.
const LEAVES: f64 = 0.24;
/// What's at the lower edge comes and goes in this time.
const FADE_MS: u32 = 200;
/// While it rings the line twitches this often.
const TWITCH: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Place {
    fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self { x, y, width, height }
    }

    fn around((x, y): (f64, f64), width: f64, height: f64) -> Self {
        Self { x: x - width / 2.0, y: y - height / 2.0, width, height }
    }

    fn middle(&self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }

    /// Nothing of one is over the other.
    fn off(&self, other: &Place) -> bool {
        self.x + self.width <= other.x
            || other.x + other.width <= self.x
            || self.y + self.height <= other.y
            || other.y + other.height <= self.y
    }

    fn times(&self, zoom: f64) -> Place {
        Place::new(self.x * zoom, self.y * zoom, self.width * zoom, self.height * zoom)
    }

    fn within(&self, edge: f64) -> Place {
        let (width, height) = ((self.width - 2.0 * edge).max(1.0), (self.height - 2.0 * edge).max(1.0));
        Place::around(self.middle(), width, height)
    }

    /// As large as a video of this shape can be in here, inside the ring.
    fn shaped(&self, shape: f64, edge: f64) -> Place {
        let Place { width, height, .. } = self.within(edge);
        let wide = width.min(height * shape);
        Place::around(self.middle(), wide + 2.0 * edge, wide / shape + 2.0 * edge)
    }

    fn towards(&self, to: Place, part: f64) -> Place {
        let mix = |from: f64, to: f64| from + (to - from) * part;
        Place::new(mix(self.x, to.x), mix(self.y, to.y), mix(self.width, to.width), mix(self.height, to.height))
    }

    fn rect(&self) -> graphene::Rect {
        graphene::Rect::new(self.x as f32, self.y as f32, self.width as f32, self.height as f32)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}

impl Corner {
    const ALL: [Self; 4] = [Self::BottomRight, Self::BottomLeft, Self::TopRight, Self::TopLeft];

    fn beside(self) -> Self {
        match self {
            Self::TopLeft => Self::TopRight,
            Self::TopRight => Self::TopLeft,
            Self::BottomLeft => Self::BottomRight,
            Self::BottomRight => Self::BottomLeft,
        }
    }
}

/// What there is to see of somebody; of videos, how much wider than high they
/// are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// Their picture.
    Picture,
    /// Their camera, or their screen.
    Video(f64),
    /// The screen that's shared from here. Whoever does that sees it anyway,
    /// so it's in a corner, over the others.
    Mine(f64),
}

impl Kind {
    fn shape(self) -> Option<f64> {
        match self {
            Self::Picture => None,
            Self::Video(shape) | Self::Mine(shape) => Some(shape.clamp(0.4, 4.0)),
        }
    }
}

/// How they're laid out; numbers are places in the list of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Layout {
    /// Everyone the same size.
    #[default]
    Grid,
    /// One large, the others on the line under it.
    Spotlight(usize),
    /// Two, one of them larger, the other under it or, where there's too
    /// little room for that, in a corner of it.
    Duo { large: usize, small: usize },
    /// Only this one.
    Only(usize),
}

/// Where somebody goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub place: Place,
    /// Their picture in a ring; otherwise a tile.
    pub round: bool,
    /// On the line, and the sides where that comes in and goes on.
    tied: Option<((f64, f64), (f64, f64))>,
    /// Smaller than somebody else.
    pub small: bool,
    /// The name is over the picture: under it goes the line.
    above: bool,
    /// How wide it can be. None at all where there's no room for it.
    name: f64,
    /// Over the large one, in a corner.
    floating: bool,
}

impl Spot {
    fn alone(place: Place) -> Self {
        Self { place, round: false, tied: None, small: false, above: false, name: place.width, floating: false }
    }

    fn round(place: Place, seat: &Seat) -> Self {
        Self { round: true, tied: Some((seat.into, seat.out)), ..Self::alone(place) }
    }

    fn tile(place: Place, seat: &Seat) -> Self {
        Self { tied: Some((seat.into, seat.out)), ..Self::alone(place) }
    }

    /// The large one: on no line, and not over anybody.
    fn is_behind(&self) -> bool {
        self.tied.is_none() && !self.floating
    }

    /// With the name that's over or under a picture.
    fn with_name(&self) -> Place {
        let name = if self.round { NAME } else { 0.0 };
        let y = self.place.y - if self.above { name } else { 0.0 };
        Place { y, height: self.place.height + name, ..self.place }
    }

    /// How thick the ring round them is, and how far their picture is from
    /// its outside.
    fn edges(&self) -> (f64, f64) {
        match (self.round, self.tied.is_some(), self.small) {
            (true, _, true) => (THIN, THIN + 2.0),
            (true, _, false) => (THICK, THICK + 3.0),
            (false, true, true) => (THIN, THIN),
            (false, true, false) => (EDGE, EDGE),
            (false, false, _) => (0.0, 0.0),
        }
    }

    /// Where their picture is once they're there, in pixels like `place`.
    fn picture(&self) -> Place {
        self.place.within(self.edges().1 * zoom())
    }

    /// The same on the way from a ring to a tile, or back: 1 is a ring.
    fn edges_at(&self, round: f64) -> (f64, f64) {
        let of = |round: bool| Self { round, ..*self }.edges();
        let (tile, ring) = (of(false), of(true));
        (tile.0 + (ring.0 - tile.0) * round, tile.1 + (ring.1 - tile.1) * round)
    }
}

/// Where each of them goes; `None` for those out of sight. The corners are
/// for the small one of two, and for the screen that's shared from here: as
/// long as nobody put that in one, it's where it covers nobody.
pub fn spots(
    width: f64,
    height: f64,
    kinds: &[Kind],
    layout: Layout,
    (corner, screens): (Corner, Option<Corner>),
) -> Vec<Option<Spot>> {
    let large = match layout {
        Layout::Only(only) => {
            let whole = Place::new(0.0, 0.0, width, height);
            return (0..kinds.len()).map(|at| (at == only).then(|| Spot::alone(whole))).collect();
        }
        Layout::Spotlight(large) | Layout::Duo { large, .. } => Some(large),
        Layout::Grid => None,
    };
    let mine = kinds.iter().position(|kind| matches!(kind, Kind::Mine(_))).filter(|mine| large != Some(*mine));
    let others = kinds.iter().enumerate().filter(|(at, _)| mine != Some(*at));
    let videos: Vec<Option<f64>> = others.map(|(_, kind)| kind.shape()).collect();
    let among = |at: usize| at - usize::from(mine.is_some_and(|mine| mine < at));
    let others = match layout {
        Layout::Spotlight(large) => Layout::Spotlight(among(large)),
        Layout::Duo { large, small } => Layout::Duo { large: among(large), small: among(small) },
        other => other,
    };
    let inner = Place::new(0.0, 0.0, (width - 2.0 * SHINE).max(1.0), (height - 2.0 * SHINE).max(1.0));
    let mut spots = within(inner.width, inner.height, &videos, others, corner);
    // In a corner of what's large, not over the line.
    let over = large.and_then(|large| spots[among(large)]).filter(|spot| !spot.round);
    let over = over.map_or(inner, |spot| spot.place);
    if let Some(mine) = mine.filter(|_| over.height < 96.0) {
        // So low that it would hide nearly all of that.
        spots.insert(mine, None);
    } else if let Some(mine) = mine {
        let place = |corner| {
            let place = in_corner(over.width, over.height, corner, kinds[mine].shape());
            Place { x: place.x + over.x, y: place.y + over.y, ..place }
        };
        let floating = || spots.iter().flatten().any(|spot| spot.floating);
        let free = |corner: &Corner| {
            let people = spots.iter().flatten().filter(|spot| spot.round || spot.floating);
            people.map(Spot::with_name).all(|person| place(*corner).off(&person))
        };
        let screens = match screens {
            Some(chosen) if chosen == corner && floating() => Some(chosen.beside()),
            Some(chosen) => Some(chosen),
            None => Corner::ALL.into_iter().find(free),
        };
        let place = place(screens.unwrap_or_default());
        if screens.is_none() {
            // They make room, beside it or above it.
            let (wide, high) = (inner.width - place.width - 2.0 * MARGIN, inner.height - place.height - 2.0 * MARGIN);
            let least = |spots: &[Option<Spot>]| {
                spots.iter().flatten().map(|spot| spot.place.width).fold(f64::INFINITY, f64::min)
            };
            let beside = within(wide.max(1.0), inner.height, &videos, others, corner);
            let below = within(inner.width, high.max(1.0), &videos, others, corner);
            let too_low = high < NAME + 20.0;
            spots = if too_low || least(&beside) > least(&below) { beside } else { below };
        }
        spots.insert(mine, Some(Spot { small: true, floating: true, ..Spot::alone(place) }));
    }
    for spot in spots.iter_mut().flatten() {
        spot.place.x += SHINE;
        spot.place.y += SHINE;
    }
    spots
}

/// The same between what lies over their upper and their lower edge, which is
/// this high.
fn spots_between(
    (above, below): (f64, f64),
    (width, height): (f64, f64),
    kinds: &[Kind],
    layout: Layout,
    corners: (Corner, Option<Corner>),
) -> Vec<Option<Spot>> {
    // What fills the screen has no room around it.
    let above = if above > 0.0 && matches!(layout, Layout::Only(_)) { above + MARGIN } else { above };
    let mut spots = spots(width, (height - above - below).max(1.0), kinds, layout, corners);
    for spot in spots.iter_mut().flatten() {
        spot.place.y += above;
    }
    spots
}

fn within(width: f64, height: f64, videos: &[Option<f64>], layout: Layout, corner: Corner) -> Vec<Option<Spot>> {
    match layout {
        Layout::Spotlight(large) if videos[large].is_some() => spotlight(width, height, videos, large),
        Layout::Duo { large, small } if videos.iter().any(Option::is_some) => {
            duo(width, height, videos, (large, small), corner)
        }
        _ if videos.iter().any(Option::is_some) => tiles(width, height, videos),
        _ => rings(width, height, videos.len()),
    }
}

/// Nobody has a camera on: pictures in rings, as large as goes.
fn rings(width: f64, height: f64, count: usize) -> Vec<Option<Spot>> {
    if count == 0 {
        return Vec::new();
    }
    let (most, cell, row) = if count <= 2 { (196.0, 430.0f64, 320.0f64) } else { (156.0, 300.0, 270.0) };
    let across = |per: usize| {
        let rows = count.div_ceil(per) as f64;
        let part = if per <= 3 && width < 560.0 { 0.62 } else { 0.58 };
        let (wide, high) = ((width / per as f64).min(cell), (height / rows).min(row));
        (wide * part).min((high - NAME - 14.0) * 0.76).min(most).max(20.0)
    };
    // As few rows as that's possible with, and one where two don't fit.
    let longest = if height < 2.0 * (NAME + 20.0) { count } else { count.min(6) };
    let per = (1..=longest).max_by(|a, b| across(*a).total_cmp(&across(*b))).unwrap_or(1);
    let across = across(per).round();
    let uneven = if count <= 2 || width < 560.0 { 0.0 } else { 14.0f64.min(height * 0.02) };
    let ((cell, _), seats) = Rows { per, cell, row, uneven, ..Rows::default() }.seats(count, (width, height));
    seats
        .iter()
        .enumerate()
        .map(|(at, seat)| {
            let middle = (seat.at.0, seat.at.1 - NAME / 2.0);
            let spot = Spot::round(Place::around(middle, across, across), seat);
            // In one column the line goes on below: all but the last have
            // their name on top.
            let above = per == 1 && at + 1 < count;
            let place = if above { Place { y: spot.place.y + NAME, ..spot.place } } else { spot.place };
            Some(Spot { above, place, name: cell - 8.0, ..spot })
        })
        .collect()
}

/// Tiles of the same size for those with a camera, in between those without.
fn tiles(width: f64, height: f64, videos: &[Option<f64>]) -> Vec<Option<Spot>> {
    let count = videos.len();
    // How wide they are, and how far from each other.
    let sizes = |per: usize| {
        let (rows, gaps) = (count.div_ceil(per) as f64, (per - 1) as f64);
        // At the sides the line goes from one row to the next.
        let width = if rows > 1.0 && per > 1 { width - 2.0 * AROUND } else { width };
        // Between small ones it's shorter, so there's something to see of them.
        let across = ((width - BESIDE * gaps) / per as f64).max(width / (per as f64 + gaps * SHORT));
        let across = across.min((height - BELOW * (rows - 1.0)) / rows * WIDE).max(1.0);
        (across, BESIDE.min((width - across * per as f64) / gaps.max(1.0)))
    };
    let per = (1..=count).max_by(|a, b| sizes(*a).0.total_cmp(&sizes(*b).0)).unwrap_or(1);
    let (wide, beside) = sizes(per);
    let high = wide / WIDE;
    let rows = Rows { per, cell: wide + beside, row: high + BELOW, ..Rows::default() };
    // The gaps at the edges are there twice.
    let (_, seats) = rows.seats(count, (width + beside, height + BELOW));
    videos
        .iter()
        .zip(&seats)
        .map(|(video, seat)| {
            let middle = (seat.at.0 - beside / 2.0, seat.at.1 - BELOW / 2.0);
            if let Some(shape) = video {
                return Some(Spot::tile(Place::around(middle, wide, high).shaped(*shape, EDGE), seat));
            }
            let across = (high - NAME).min(high * 0.72).min(wide * 0.6).clamp(16.0, 170.0);
            let middle = (middle.0, (middle.1 - NAME / 2.0).max((across - SHINE) / 2.0));
            Some(Spot { name: wide, ..Spot::round(Place::around(middle, across, across), seat) })
        })
        .collect()
}

/// One large, the others beside each other on the line under it.
fn spotlight(width: f64, height: f64, videos: &[Option<f64>], large: usize) -> Vec<Option<Spot>> {
    let whole = Place::new(0.0, 0.0, width, height);
    let shape = videos[large].unwrap_or(WIDE);
    let others: Vec<Option<f64>> =
        videos.iter().enumerate().filter(|(at, _)| *at != large).map(|(_, video)| *video).collect();
    if others.is_empty() {
        return vec![Some(Spot::alone(whole.shaped(shape, 0.0)))];
    }
    let count = others.len() as f64;
    let most = (height * 0.2).clamp(54.0, 126.0) * WIDE;
    let any = others.iter().any(Option::is_some);
    let step = (width / count).min(if any { most + BESIDE * 0.8 } else { 160.0 });
    let tile = if any { (step - (BESIDE * 0.8).min(step * 0.2)).max(1.0) } else { 0.0 };
    // Those without a camera have their name under them.
    let across = if others.iter().any(Option::is_none) {
        (height * 0.13).clamp(30.0, 66.0).min(step * 0.62).max(16.0)
    } else {
        0.0
    };
    let named = across > 0.0 && step >= 40.0;
    let strip = (tile / WIDE).max(across + if named { NAME } else { 0.0 });
    let top = height - strip;
    if top - GAP < height / 5.0 {
        // So low that they'd leave nothing of the large one.
        let mut spots = vec![None; videos.len()];
        spots[large] = Some(Spot::alone(whole.shaped(shape, 0.0)));
        return spots;
    }
    let round = Seat::round((0.0, 0.0), 0.0);
    let mut spots: Vec<Option<Spot>> = others
        .iter()
        .enumerate()
        .map(|(nth, video)| {
            let x = width / 2.0 + (nth as f64 - (count - 1.0) / 2.0) * step;
            let spot = match video {
                Some(shape) => {
                    let place = Place::around((x, top + strip / 2.0), tile, tile / WIDE);
                    Spot::tile(place.shaped(*shape, THIN), &round)
                }
                None => {
                    let y = top + across / 2.0 + (strip - across - if named { NAME } else { 0.0 }) / 2.0;
                    let name = if named { step - 6.0 } else { 0.0 };
                    Spot { name, ..Spot::round(Place::around((x, y), across, across), &round) }
                }
            };
            Some(Spot { small: true, ..spot })
        })
        .collect();
    let place = Place { height: (top - GAP).max(1.0), ..whole };
    spots.insert(large, Some(Spot::alone(place.shaped(shape, 0.0))));
    spots
}

/// The two of you: one large and the other tied to it, below or beside it,
/// whichever leaves more for the large one.
fn duo(
    width: f64,
    height: f64,
    videos: &[Option<f64>],
    (large, small): (usize, usize),
    corner: Corner,
) -> Vec<Option<Spot>> {
    let mut spots = vec![None; 2];
    let whole = Place::new(0.0, 0.0, width, height);
    // The small one, with its name if that isn't in it.
    let (wide, high) = match videos[small] {
        Some(shape) => {
            let across = (width * 0.6).min(228.0);
            let place = Place::new(0.0, 0.0, across, across / WIDE).shaped(shape, THIN);
            (place.width, place.height)
        }
        None => {
            let across = 76.0f64.min(height - NAME).max(20.0);
            (across, across)
        }
    };
    let (name_beside, name_below) = if videos[small].is_some() { (0.0, 0.0) } else { (34.0, NAME) };
    let place = |spot: Spot, name: f64| Some(Spot { small: true, name, ..spot });
    let made = |middle: (f64, f64), seat: &Seat| {
        let place = Place::around(middle, wide, high);
        if videos[small].is_some() { Spot::tile(place, seat) } else { Spot::round(place, seat) }
    };
    // They're on the line in the order they're in, so it goes from one to the
    // other the shorter way.
    let first = large < small;
    let upright = Seat::round((0.0, 0.0), 0.0).upright();
    let upright = if first { upright } else { Seat { into: upright.out, out: upright.into, ..upright } };
    let level = Seat::round((0.0, 0.0), 0.0);

    let room = height - high - name_below - BELOW;
    let Some(shape) = videos[large] else {
        let name = NAME + NEWS;
        if room - name < 20.0 {
            return tiles(width, height, videos);
        }
        // Their picture, with the name on top.
        let across = (room - name).min(width * 0.6).clamp(40.0, 170.0);
        let middle = (width / 2.0, name + (room - name) / 2.0);
        spots[large] =
            Some(Spot { above: true, name: width, ..Spot::round(Place::around(middle, across, across), &upright) });
        spots[small] = place(made((width / 2.0, height - name_below - high / 2.0), &upright), width.min(wide));
        return spots;
    };
    let below = Place { height: room.max(1.0), ..whole }.shaped(shape, EDGE);
    let side = wide + name_beside + BESIDE;
    let beside = Place { width: (width - side).max(1.0), ..whole }.shaped(shape, EDGE);
    let alone = whole.shaped(shape, 0.0);
    let most = if beside.width > below.width { beside } else { below };
    if most.width < alone.width * 0.64 || most.height < high * 0.9 {
        // No room for that.
        spots[large] = Some(Spot::alone(alone));
        let place = in_corner(width, height, corner, videos[small]);
        spots[small] = Some(Spot { round: videos[small].is_none(), small: true, floating: true, ..Spot::alone(place) });
    } else if beside.width > below.width * 1.15 {
        let left = (width - beside.width - side) / 2.0;
        let (at, x) = if first {
            (left, left + beside.width + BESIDE + (wide + name_beside) / 2.0)
        } else {
            (left + side, left + (wide + name_beside) / 2.0)
        };
        spots[large] = Some(Spot::tile(Place { x: at, ..beside }, &level));
        spots[small] = place(made((x, (height - name_below) / 2.0), &level), wide + name_beside);
    } else {
        spots[large] = Some(Spot::tile(below, &upright));
        let name = if videos[small].is_some() { wide } else { width };
        spots[small] = place(made((width / 2.0, height - name_below - high / 2.0), &upright), name);
    }
    spots
}

/// In a corner, over the rest; without a shape it's a picture in a ring.
fn in_corner(width: f64, height: f64, corner: Corner, shape: Option<f64>) -> Place {
    let most = (width - 2.0 * MARGIN).max(1.0);
    let place = match shape {
        Some(shape) => {
            let high = (height - 2.0 * MARGIN).max(1.0);
            let across = (width * 0.24).clamp(128.0, 280.0).min(most).min(high * WIDE);
            Place::new(0.0, 0.0, across, across / WIDE).shaped(shape, 0.0)
        }
        None => Place::new(0.0, 0.0, most.min(72.0), most.min(72.0)),
    };
    let (right, bottom) = (width - place.width - MARGIN, height - place.height - MARGIN);
    let (x, y) = match corner {
        Corner::TopLeft => (MARGIN, MARGIN),
        Corner::TopRight => (right, MARGIN),
        Corner::BottomLeft => (MARGIN, bottom),
        Corner::BottomRight => (right, bottom),
    };
    Place { x, y, ..place }
}

/// One of those on the stage.
#[derive(Clone)]
pub struct Member {
    /// The same for as long as it's the same person or screen.
    pub key: String,
    /// Their picture, or their video.
    pub tile: gtk::Widget,
    /// The picture in it: made as large as goes into the ring.
    pub avatar: adw::Avatar,
    /// Their name: under a ring, or in a corner of a tile.
    pub tag: gtk::Widget,
    /// What can be done with them, for while the pointer is there.
    pub tools: Option<gtk::Widget>,
    pub hue: Hue,
    pub kind: Kind,
    /// Not there yet: dots, no line.
    pub away: bool,
}

impl Member {
    fn widgets(&self) -> impl Iterator<Item = &gtk::Widget> {
        [Some(&self.tile), Some(&self.tag), self.tools.as_ref()].into_iter().flatten()
    }

    /// Whether it's their picture that is shown, and not a video.
    fn shows_face(&self) -> bool {
        let stack = self.avatar.parent().and_downcast::<gtk::Stack>();
        stack.and_then(|stack| stack.visible_child()).is_none_or(|child| child == self.avatar)
    }

    fn same(&self, other: &Self) -> bool {
        self.key == other.key && self.hue == other.hue && self.kind == other.kind && self.away == other.away
    }
}

/// How somebody is shown at the moment.
#[derive(Clone, Copy)]
struct Shown {
    place: Place,
    /// As large as they'd be if they had been there for a while.
    whole: (f64, f64),
    /// 1 in a ring, 0 in a tile, and between them on the way from one to the
    /// other.
    round: f64,
    /// How much they're there, from 0 to 1.
    there: f64,
    /// How thick what's round them is, and how far their picture is from its
    /// outside.
    edges: (f64, f64),
    /// They aren't where the line has them: they're on none, or on their way
    /// to it.
    own: bool,
    /// They take the line along.
    carried: bool,
    /// How much wider and higher than that they're drawn, see `follow`.
    drawn: (f64, f64),
}

impl Shown {
    /// What's seen of them goes as far as this.
    fn seen(&self) -> Place {
        let Place { width, height, .. } = self.place;
        Place::around(self.place.middle(), width * self.drawn.0, height * self.drawn.1)
    }
}

/// Where the stage is in the window, and how large that is.
#[derive(Clone, Copy)]
struct InWindow {
    at: (f64, f64),
    window: (f64, f64),
}

/// Somebody who isn't there any more: they get smaller where they were, or
/// fade.
struct Leaving {
    member: Member,
    spot: Spot,
    /// What they were like when they went.
    shown: Shown,
    /// How much is left of them, from 1 to 0.
    left: f64,
    /// They're there under this key now, and only what was different goes.
    renamed: Option<String>,
}

/// Who has another key now. Whoever was known to be there has their user id for
/// one until they are. Whoever was waited for is who comes, and whoever has
/// lost their connection is waited for: in a group it's the group's picture
/// that turns into the first one's. Of each it's given whether they're waited
/// for.
fn same_people(before: &[(String, bool)], now: &[(String, bool)]) -> Vec<(String, String)> {
    let new = |these: &[(String, bool)], those: &[(String, bool)]| {
        let new = these.iter().filter(|(key, _)| those.iter().all(|(known, _)| known != key));
        new.cloned().collect::<Vec<_>>()
    };
    let (gone, mut came) = (new(before, now), new(now, before));
    let mut same = Vec::new();
    for (key, was_away) in gone {
        let themselves = came.iter().position(|(other, _)| user_of(other) == key);
        let Some(at) = themselves.or_else(|| came.iter().position(|(_, is_away)| *is_away != was_away)) else {
            continue;
        };
        same.push((key, came.remove(at).0));
    }
    same
}

/// What the pointer holds.
#[derive(Clone)]
enum Held {
    /// What's in a corner, over the others.
    Floating(String),
    /// Somebody on the line, and how far beside their middle.
    Somebody(String, (f64, f64)),
}

mod imp {
    use super::*;

    pub struct Stage {
        pub line: RefCell<Line>,
        pub members: RefCell<Vec<Member>>,
        /// Where each belongs, in pixels.
        pub spots: RefCell<Vec<Option<Spot>>>,
        pub layout: Cell<Layout>,
        /// For the small one of two, and for the screen shared from here.
        pub corners: Cell<(Corner, Option<Corner>)>,
        /// How far something has been dragged from its corner.
        pub dragged: RefCell<Option<(String, (f64, f64))>>,
        /// Where each is, and where it was when the layout changed.
        pub(super) now: RefCell<HashMap<String, Shown>>,
        pub(super) from: RefCell<HashMap<String, Shown>>,
        /// Where it was before the window gets another size along with that.
        pub(super) before: Cell<Option<InWindow>>,
        pub(super) leaving: RefCell<Vec<Leaving>>,
        /// How much of the way there they are.
        pub part: Cell<f64>,
        /// How thick the line was then, and how thick it will be.
        pub thick: Cell<(f64, f64)>,
        pub glide: RefCell<Option<adw::TimedAnimation>>,
        pub size: Cell<(i32, i32)>,
        /// How far down something lies over it.
        pub above: Cell<i32>,
        /// What's at its lower edge if there's room, and how high that is.
        pub foot: RefCell<Option<gtk::Widget>>,
        pub below: Cell<i32>,
        /// It's to be there, or on its way out.
        pub with_foot: Cell<bool>,
        pub fade: RefCell<Option<adw::TimedAnimation>>,
        pub ticking: RefCell<Option<gtk::TickCallbackId>>,
        pub last: Cell<i64>,
        /// Seconds since something happened.
        pub alone: Cell<f64>,
        pub pointer: Cell<Option<(f64, f64)>>,
        pub(super) held: RefCell<Option<Held>>,
        pub twitching: RefCell<Option<glib::SourceId>>,
        /// Whoever isn't there yet isn't being rung.
        pub quiet: Cell<bool>,
        /// Who's on their way here from another page, and what's done once
        /// they're there.
        pub flying: RefCell<Option<String>>,
        pub landed: RefCell<Option<Box<dyn Fn()>>>,
    }

    impl Default for Stage {
        fn default() -> Self {
            Self {
                line: RefCell::new(Line::new(THICK, 1.09, Shade::Ground.rgba()).with_floor()),
                members: RefCell::default(),
                spots: RefCell::default(),
                layout: Cell::default(),
                corners: Cell::default(),
                dragged: RefCell::default(),
                now: RefCell::default(),
                from: RefCell::default(),
                before: Cell::default(),
                leaving: RefCell::default(),
                part: Cell::new(1.0),
                thick: Cell::default(),
                glide: RefCell::default(),
                size: Cell::default(),
                above: Cell::default(),
                foot: RefCell::default(),
                below: Cell::default(),
                with_foot: Cell::default(),
                fade: RefCell::default(),
                ticking: RefCell::default(),
                last: Cell::default(),
                alone: Cell::default(),
                pointer: Cell::default(),
                held: RefCell::default(),
                twitching: RefCell::default(),
                quiet: Cell::default(),
                flying: RefCell::default(),
                landed: RefCell::default(),
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Stage {
        const NAME: &'static str = "TetherCallStage";
        type Type = super::Stage;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Stage {
        fn constructed(&self) {
            self.parent_constructed();
            let stage = self.obj();
            stage.set_overflow(gtk::Overflow::Hidden);
            stage.set_hexpand(true);
            stage.set_vexpand(true);
            stage.listen();
        }

        fn dispose(&self) {
            self.glide.take();
            self.fade.take();
            if let Some(ticking) = self.ticking.take() {
                ticking.remove();
            }
            if let Some(twitching) = self.twitching.take() {
                twitching.remove();
            }
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Stage {
        fn measure(&self, orientation: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            (px(if orientation == gtk::Orientation::Horizontal { 200 } else { 120 }), px(320), -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, _: i32) {
            self.follow();
            if self.size.replace((width, height)) != (width, height) {
                self.obj().seat();
                // It doesn't swing behind while the window is made larger.
                let mut line = self.line.borrow_mut();
                if self.before.get().is_some() { line.settle_places() } else { line.settle() }
            }
            if let Some(foot) = self.foot.borrow().as_ref().filter(|foot| foot.is_child_visible()) {
                let high = self.below.get();
                let to = graphene::Point::new(0.0, (height - high) as f32);
                foot.allocate(width, high, -1, Some(gsk::Transform::new().translate(&to)));
            }
            self.place_all();
        }

        fn map(&self) {
            self.parent_map();
            self.obj().start();
        }

        fn unmap(&self) {
            self.parent_unmap();
            if let Some(ticking) = self.ticking.take() {
                ticking.remove();
            }
            self.all_left();
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let stage = self.obj();
            if let Some(foot) = self.foot.borrow().as_ref() {
                stage.snapshot_child(foot, snapshot);
            }
            let leaving = self.leaving.borrow();
            let members = self.members.borrow();
            let spots = self.spots.borrow();
            let there = || members.iter().zip(spots.iter()).filter_map(|(member, spot)| Some((member, (*spot)?)));
            let on_line = there().any(|(_, spot)| spot.tied.is_some());
            // Somebody's screen, or whoever is as large as that, goes behind
            // everybody: they pass in front of it on their way.
            leaving.iter().filter(|gone| gone.spot.is_behind()).for_each(|gone| self.draw_leaving(snapshot, gone));
            for (member, spot) in there().filter(|(_, spot)| spot.is_behind()) {
                self.draw_tile(snapshot, member, &spot);
                member.widgets().skip(1).for_each(|widget| stage.snapshot_child(widget, snapshot));
            }
            // The line goes behind them, while it goes round somebody, too, and
            // its knots are on their rings.
            let mut moving = Moving::default();
            for (member, spot) in there().filter(|(member, spot)| !spot.floating && self.closing(member).is_some()) {
                self.draw_ring(snapshot, &mut moving, member, &spot);
            }
            if on_line {
                self.line.borrow().draw_line(&*stage, snapshot, moving);
            } else {
                moving.show(&*stage, snapshot);
            }
            leaving.iter().filter(|gone| gone.spot.tied.is_some()).for_each(|gone| self.draw_leaving(snapshot, gone));
            // Whoever comes from being the large one is behind the others yet.
            let is_own = |member: &Member| self.now.borrow().get(&member.key).is_some_and(|shown| shown.own);
            for (member, spot) in there().filter(|(member, spot)| spot.tied.is_some() && is_own(member)) {
                self.draw_tile(snapshot, member, &spot);
                member.widgets().skip(1).for_each(|widget| stage.snapshot_child(widget, snapshot));
            }
            for (member, spot) in there().filter(|(member, spot)| spot.tied.is_some() && !is_own(member)) {
                self.draw_tile(snapshot, member, &spot);
            }
            if on_line {
                self.line.borrow_mut().draw_knots(&*stage, snapshot, self.flying.borrow().as_deref());
            }
            for (member, _) in there().filter(|(member, spot)| spot.tied.is_some() && !is_own(member)) {
                member.widgets().skip(1).for_each(|widget| stage.snapshot_child(widget, snapshot));
            }
            for (member, spot) in there().filter(|(_, spot)| spot.floating) {
                let mut moving = Moving::default();
                if self.closing(member).is_some() {
                    self.draw_ring(snapshot, &mut moving, member, &spot);
                }
                moving.show(&*stage, snapshot);
                self.draw_tile(snapshot, member, &spot);
                member.widgets().skip(1).for_each(|widget| stage.snapshot_child(widget, snapshot));
            }
            leaving.iter().filter(|gone| gone.spot.floating).for_each(|gone| self.draw_leaving(snapshot, gone));
        }
    }

    impl Stage {
        pub(super) fn in_window(&self) -> Option<InWindow> {
            let window = self.obj().root()?;
            let at = self.obj().compute_point(&window, &graphene::Point::zero())?;
            let window = (f64::from(window.width()), f64::from(window.height()));
            Some(InWindow { at: (at.x().into(), at.y().into()), window })
        }

        /// While the window gets its other size: everybody sets out from the
        /// same part of it. Until it's there the desktop stretches what's in
        /// it, so they are too, the other way around.
        fn follow(&self) {
            let (Some(before), Some(now)) = (self.before.get(), self.in_window()) else { return };
            self.before.set(Some(now));
            let (across, down) = (now.window.0 / before.window.0, now.window.1 / before.window.1);
            let even = across.min(down);
            let stretches = before.window != now.window && look::windows_stretch();
            for they in self.from.borrow_mut().values_mut() {
                let ((x, y), Place { width, height, .. }) = (they.place.middle(), they.place);
                let middle = ((x + before.at.0) * across - now.at.0, (y + before.at.1) * down - now.at.1);
                they.place = Place::around(middle, width * even, height * even);
                they.whole = (they.whole.0 * even, they.whole.1 * even);
                if stretches {
                    they.edges = (they.edges.0 * even, they.edges.1 * even);
                    they.drawn = (they.drawn.0 * across / even, they.drawn.1 * down / even);
                }
            }
            if let Some(glide) = self.glide.borrow().as_ref().filter(|_| stretches) {
                // The window is quick at first, and they are once it's slow.
                glide.set_easing(adw::Easing::EaseInOutCubic);
                glide.set_duration(WITH_WINDOW_MS);
            }
        }

        /// Where somebody is right now, and how large.
        fn shown(&self, member: &Member, spot: &Spot) -> Shown {
            let (mut place, mut round, mut there) = (spot.place, f64::from(u8::from(spot.round)), 1.0);
            let (mut edges, mut whole) = (spot.edges_at(round), (place.width, place.height));
            let mut drawn = (1.0, 1.0);
            let on = spot.tied.and_then(|_| self.line.borrow().place(&member.key));
            let scale = on.as_ref().map_or(1.0, |on| on.scale.max(0.001));
            let scaled = |at: (f64, f64), place: Place| Place::around(at, place.width * scale, place.height * scale);
            let on_line = |place: Place| on.as_ref().map_or(place, |on| scaled(on.at, place));
            let part = self.part.get();
            let from = self.from.borrow().get(&member.key).copied().filter(|_| part < 1.0);
            let own = on.is_none() || from.is_some_and(|from| from.own);
            // Of two, whoever gets that much larger or smaller would hang out
            // of the window if they didn't get there as soon.
            let two = matches!(self.layout.get(), Layout::Duo { .. });
            let carried = !own && two && from.is_some_and(|from| !spot.round || from.round < 1.0);
            match from {
                Some(from) => {
                    let mix = |a: f64, b: f64| a + (b - a) * part;
                    (round, there) = (mix(from.round, round), mix(from.there, 1.0));
                    let to = spot.edges_at(round);
                    edges = (mix(from.edges.0, to.0), mix(from.edges.1, to.1));
                    drawn = (mix(from.drawn.0, 1.0), mix(from.drawn.1, 1.0));
                    if own {
                        // Whoever was the large one gets to the line from
                        // there: it has only just taken them.
                        place = from.place.towards(on_line(place), part);
                    } else {
                        let size = from.place.towards(place, part);
                        place = if carried { scaled(size.middle(), size) } else { on_line(size) };
                        whole = (size.width, size.height);
                    }
                }
                // What isn't tied to the others comes up where it belongs.
                None if part < 1.0 && on.is_none() => {
                    let size = 0.94 + 0.06 * part;
                    place = Place::around(place.middle(), place.width * size, place.height * size);
                    there = part;
                }
                None => place = on_line(place),
            }
            if let Some((_, (x, y))) = self.dragged.borrow().as_ref().filter(|(key, _)| *key == member.key) {
                place.x += x;
                place.y += y;
            }
            Shown { place, whole, round, there, edges, own, carried, drawn }
        }

        pub(super) fn place_all(&self) {
            let zoom = zoom();
            let members = self.members.borrow();
            let spots = self.spots.borrow();
            let leaving = self.leaving.borrow();
            let mut now = HashMap::with_capacity(members.len());
            let ((was, will), part) = (self.thick.get(), self.part.get());
            self.line.borrow_mut().set_thick(was + (will - was) * part, part >= 1.0);
            for (member, spot) in members.iter().zip(spots.iter()) {
                let Some(spot) = spot else { continue };
                let shown = self.shown(member, spot);
                let Shown { place, round, .. } = shown;
                self.line.borrow_mut().set_size(&member.key, shown.whole);
                if shown.carried {
                    self.line.borrow_mut().carry(&member.key, place.middle());
                }
                now.insert(member.key.clone(), shown);
                let edge = shown.edges.1 * zoom;
                let before = leaving.iter().filter(|gone| gone.is_now(member)).map(|gone| &gone.member.tile);
                for tile in before.chain([&member.tile]) {
                    if spot.round && round >= 1.0 {
                        draw(tile, place.within(edge), spot.picture());
                    } else {
                        let beneath = if edge > 0.0 { self.beneath(member, round) } else { 0.0 };
                        put(tile, place.within(edge - beneath));
                    }
                }
                // Their name comes as they do, and where it goes when their ring
                // turns into a tile, or back.
                // Whoever takes somebody's place takes that of their name, too.
                let come = self.line.borrow().place(&member.key).filter(|_| !shown.own);
                let turned = if spot.round { round } else { 1.0 - round };
                let before = leaving.iter().find(|gone| gone.is_now(member));
                let taken = before.map_or(1.0, |gone| (2.0 * (1.0 - gone.left)).clamp(0.0, 1.0));
                member.tag.set_opacity(come.map_or(shown.there, |on| on.scale.clamp(0.0, 1.0)) * turned * taken);
                let place = shown.seen();
                put_name(&member.tag, spot, place);
                if let Some(tools) = &member.tools {
                    let (wide, high) = natural(tools);
                    let at = if spot.round {
                        // On the ring, on the upper right.
                        let (off, (x, y)) = (place.width / 2.0 * std::f64::consts::FRAC_1_SQRT_2, place.middle());
                        Place::around((x + off, y - off), wide, high)
                    } else {
                        let edge = if spot.small { 6.0 } else { 10.0 } * zoom;
                        Place::new(place.x + place.width - wide - edge, place.y + edge, wide, high)
                    };
                    put(tools, at);
                }
            }
            for gone in leaving.iter() {
                // With whoever they are now.
                let goes_on = gone.renamed.as_ref().and_then(|key| now.get(key)).map(|shown| shown.place);
                let place = goes_on.unwrap_or_else(|| gone.place_now());
                if gone.renamed.is_none() {
                    let in_ring = gone.spot.round && gone.shown.round >= 1.0;
                    let edge = gone.inside();
                    let whole = if in_ring { gone.spot.picture() } else { gone.shown.place.within(edge) };
                    draw(&gone.member.tile, place.within(edge), whole);
                }
                put_name(&gone.member.tag, &gone.spot, place);
            }
            self.now.replace(now);
        }

        fn draw_leaving(&self, snapshot: &gtk::Snapshot, gone: &Leaving) {
            snapshot.push_opacity(gone.there());
            if gone.renamed.is_some() {
                self.obj().snapshot_child(&gone.member.tag, snapshot);
                snapshot.pop();
                return;
            }
            let (place, hue) = (gone.place_now(), gone.member.hue);
            let (thick, corner) = (gone.shown.edges.0 * zoom(), gone.corner());
            if thick > 0.0 && gone.member.away {
                let mut moving = Moving::default();
                dots(&mut moving, &outline(place, corner, thick), &gone.spot, thick, ink(hue, place));
                moving.show(&*self.obj(), snapshot);
            } else if thick > 0.0 && !gone.covers() {
                ring(snapshot, place, corner, thick, hue);
            }
            let cut = cut(snapshot, &gone.spot, gone.shown.round, place, corner, gone.inside());
            self.obj().snapshot_child(&gone.member.tile, snapshot);
            if cut {
                snapshot.pop();
            }
            if gone.covers() {
                self.draw_frame(snapshot, place, corner, thick, hue);
            }
            self.obj().snapshot_child(&gone.member.tag, snapshot);
            snapshot.pop();
        }

        /// Nobody is on their way out any more.
        pub(super) fn all_left(&self) {
            for gone in self.leaving.take() {
                gone.member.widgets().for_each(|widget| widget.unparent());
            }
        }

        /// They're on their way here from another page, which is drawn there.
        fn is_flying(&self, member: &Member) -> bool {
            self.flying.borrow().as_ref() == Some(&member.key)
        }

        /// Somebody's ring with their picture, or their tile.
        fn draw_tile(&self, snapshot: &gtk::Snapshot, member: &Member, spot: &Spot) {
            if self.is_flying(member) {
                return;
            }
            let Shown { place, round, there, edges: edge, drawn, .. } = self.shown(member, spot);
            if there < 1.0 {
                snapshot.push_opacity(there);
            }
            snapshot.save();
            if drawn != (1.0, 1.0) {
                let (x, y) = place.middle();
                snapshot.translate(&graphene::Point::new(x as f32, y as f32));
                snapshot.scale(drawn.0 as f32, drawn.1 as f32);
                snapshot.translate(&graphene::Point::new(-x as f32, -y as f32));
            }
            if self.closing(member).is_none() {
                self.draw_ring(snapshot, &mut Moving::default(), member, spot);
            }
            let (thick, inside) = (edge.0 * zoom(), edge.1 * zoom() - self.beneath(member, round));
            let corner = corner(place, round, thick);
            let cut = cut(snapshot, spot, round, place, corner, inside);
            self.obj().snapshot_child(&member.tile, snapshot);
            for gone in self.leaving.borrow().iter().filter(|gone| gone.is_now(member)) {
                snapshot.push_opacity(gone.there());
                self.obj().snapshot_child(&gone.member.tile, snapshot);
                snapshot.pop();
            }
            if cut {
                snapshot.pop();
            }
            if covers(edge) && self.closing(member).is_none() {
                self.draw_frame(snapshot, place, corner, thick, member.hue);
            }
            snapshot.restore();
            if there < 1.0 {
                snapshot.pop();
            }
        }

        /// The edge of a tile, over the picture in it.
        fn draw_frame(&self, snapshot: &gtk::Snapshot, place: Place, corner: f64, thick: f64, hue: Hue) {
            look::frame(&*self.obj(), snapshot, &place.rect(), corner, thick, &ink(hue, place));
        }

        /// How far a picture goes on under the edge that's drawn over it.
        fn beneath(&self, member: &Member, round: f64) -> f64 {
            if self.closing(member).is_some() { 0.0 } else { 1.0 - round }
        }

        /// While there isn't all of their ring yet, or not any more: how much
        /// there is, and from which side it goes round them.
        fn closing(&self, member: &Member) -> Option<(f64, f64)> {
            self.line.borrow().closing(&member.key).or(member.away.then_some((0.0, 0.0)))
        }

        fn draw_ring(&self, snapshot: &gtk::Snapshot, moving: &mut Moving, member: &Member, spot: &Spot) {
            if self.is_flying(member) {
                return;
            }
            let zoom = zoom();
            let Shown { place, round, edges, .. } = self.shown(member, spot);
            let thick = edges.0 * zoom;
            if thick <= 0.0 {
                return;
            }
            if let Some((part, side)) = self.closing(member) {
                // None while there's only room for one.
                if place.width > thick {
                    let outline = outline(place, corner(place, round, thick), thick);
                    for (hue, solid, dotted) in self.hues(member) {
                        dots(moving, &outline, spot, thick, ink(hue, place).with_alpha(dotted));
                        if part > 0.0 {
                            let round = look::part_around(&outline, place.middle(), side, part);
                            moving.line(round, thick, ink(hue, place).with_alpha(solid));
                        }
                    }
                }
                return;
            }
            // Whoever talks has a shine around them.
            let loud = self.line.borrow().place(&member.key).map_or(0.0, |on| on.loud);
            if loud > 0.01 {
                let wide = loud * if spot.small { 6.0 } else { 9.0 } * zoom;
                let (around, thick) = (place.within(-wide), wide + 1.0);
                let ink = ink(member.hue, around).with_alpha(look::SHINE);
                look::edge(snapshot, &around.rect(), corner(around, round, thick), thick, &ink, None);
            }
            if !covers(edges) {
                let corner = corner(place, round, thick);
                ring(snapshot, place, corner, thick, member.hue);
                for (hue, seen, _) in self.hues(member).into_iter().skip(1) {
                    look::edge(snapshot, &place.rect(), corner, thick, &ink(hue, place).with_alpha(seen), None);
                }
            }
        }

        /// Whose colours are round them: theirs, and over those the ones of
        /// whoever they were. With how much of each is seen, and how much it
        /// is where there are only dots, which cover nothing.
        fn hues(&self, member: &Member) -> Vec<(Hue, f32, f32)> {
            let was = self.line.borrow().was(&member.key);
            let left = was.map_or(0.0, |(_, left)| left);
            let (now, before) = look::over(left);
            let was = was.map(|(hue, _)| (hue, before as f32, left as f32));
            [(member.hue, now as f32, 1.0 - left as f32)].into_iter().chain(was).collect()
        }

        /// Whose place that is, the one on top first.
        pub(super) fn under(&self, x: f64, y: f64) -> Option<(String, Spot)> {
            let members = self.members.borrow();
            let spots = self.spots.borrow();
            let now = self.now.borrow();
            let hits = |member: &Member, spot: &Spot| {
                let Some(Shown { place, .. }) = now.get(&member.key) else { return false };
                let (middle_x, middle_y) = place.middle();
                let inside = if spot.round {
                    (middle_x - x).hypot(middle_y - y) < place.width / 2.0
                } else {
                    place.contains(x, y)
                };
                inside
                    || member.tools.as_ref().is_some_and(|tools| {
                        tools.has_css_class("over")
                            && tools
                                .compute_bounds(&*self.obj())
                                .is_some_and(|bounds| bounds.contains_point(&graphene::Point::new(x as f32, y as f32)))
                    })
            };
            members
                .iter()
                .zip(spots.iter())
                .filter_map(|(member, spot)| Some((member, (*spot)?)))
                .filter(|(member, spot)| hits(member, spot))
                .max_by_key(|(_, spot)| spot.floating)
                .map(|(member, spot)| (member.key.clone(), spot))
        }
    }

    impl Leaving {
        /// On the line they get smaller, as they got larger when they came.
        /// Whoever was still to come, or is large, only fades.
        fn shrinks(&self) -> bool {
            self.spot.tied.is_some() && !self.member.away && self.renamed.is_none()
        }

        fn is_now(&self, member: &Member) -> bool {
            self.renamed.as_ref() == Some(&member.key)
        }

        fn size(&self) -> f64 {
            if self.shrinks() { (self.left * (2.0 - self.left)).max(0.001) } else { 1.0 }
        }

        fn place_now(&self) -> Place {
            let (place, size) = (self.shown.place, self.size());
            Place::around(place.middle(), place.width * size, place.height * size)
        }

        /// All of them gets smaller, also how round their corners are.
        fn corner(&self) -> f64 {
            corner(self.shown.place, self.shown.round, self.shown.edges.0 * zoom()) * self.size()
        }

        fn covers(&self) -> bool {
            covers(self.shown.edges) && !self.member.away
        }

        /// How far their picture is from the outside of what's round it.
        fn inside(&self) -> f64 {
            self.shown.edges.1 * zoom() - if self.covers() { 1.0 - self.shown.round } else { 0.0 }
        }

        fn there(&self) -> f64 {
            if self.shrinks() { (self.left * 2.0).min(1.0) } else { self.left }
        }
    }

    /// How round the corners are of something with an edge that's this thick.
    fn corner(place: Place, round: f64, thick: f64) -> f64 {
        let (tile, ring) = (16.0 * zoom() + (thick - EDGE * zoom()).max(0.0), place.width.min(place.height) / 2.0);
        tile + (ring - tile) * round
    }

    /// A ring around a picture, or the edge of a tile. Nothing else is seen
    /// between a ring and the picture in it.
    fn ring(snapshot: &gtk::Snapshot, place: Place, corner: f64, thick: f64, hue: Hue) {
        look::edge(snapshot, &place.rect(), corner, thick, &ink(hue, place), Some(Shade::Ground.rgba()));
    }

    /// What's `inside` of something that's on its way from a ring to a tile, or back, has the corners of neither, so
    /// it's cut to fit. Whether it has to be.
    fn cut(snapshot: &gtk::Snapshot, spot: &Spot, round: f64, place: Place, corner: f64, inside: f64) -> bool {
        let turns = round > 0.0 && !(spot.round && round >= 1.0);
        if turns {
            let (within, corner) = (place.within(inside), (corner - inside).max(0.0));
            snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(within.rect(), corner as f32));
        }
        turns
    }

    /// Whether there's nothing between a picture and what's round it: then
    /// that's drawn over the picture, which goes on a little under it.
    /// Something dark would be seen between them otherwise.
    fn covers((thick, inside): (f64, f64)) -> bool {
        thick > 0.0 && inside - thick < 0.5
    }

    /// Their colours, round that.
    fn ink(hue: Hue, place: Place) -> Ink {
        Ink::round(hue, place.middle(), (place.width, place.height))
    }

    /// Along the middle of a ring or an edge, once around.
    fn outline(place: Place, corner: f64, thick: f64) -> Vec<(f64, f64)> {
        let along = place.within(thick / 2.0);
        look::around((along.x, along.y), (along.width, along.height), corner - thick / 2.0)
    }

    /// Around somebody who isn't there yet.
    fn dots(moving: &mut Moving, along: &[(f64, f64)], spot: &Spot, thick: f64, ink: Ink) {
        let corner = corner(spot.place, f64::from(u8::from(spot.round)), thick);
        moving.dots(along, &outline(spot.place, corner, thick), (thick, thick), ink);
    }

    /// How large it would like to be.
    fn natural(widget: &gtk::Widget) -> (f64, f64) {
        let (_, wide, ..) = widget.measure(gtk::Orientation::Horizontal, -1);
        let (_, high, ..) = widget.measure(gtk::Orientation::Vertical, wide);
        (f64::from(wide), f64::from(high))
    }

    /// The name goes under a ring, or into the corner of a tile.
    fn put_name(tag: &gtk::Widget, spot: &Spot, place: Place) {
        let (zoom, (wide, high)) = (zoom(), natural(tag));
        let wide = wide.min(spot.name * zoom);
        let at = if spot.round {
            let gap = if spot.small { 5.0 } else { 9.0 } * zoom;
            let y = if spot.above { place.y - gap - high } else { place.y + place.height + gap };
            Place::new(place.middle().0 - wide / 2.0, y, wide, high)
        } else {
            let wide = wide.min(place.width - 2.0);
            Place::new(place.x, place.y + place.height - high, wide, high)
        };
        put(tag, at);
    }

    /// Something that's made as large as it's to be, and drawn as large as it
    /// is on its way there: a picture in a ring can't be made smaller.
    fn draw(widget: &gtk::Widget, now: Place, whole: Place) {
        let wide = (whole.width.round() as i32).max(widget.measure(gtk::Orientation::Horizontal, -1).0);
        let high = (whole.height.round() as i32).max(widget.measure(gtk::Orientation::Vertical, wide).0);
        let size = (now.width / whole.width).min(now.height / whole.height);
        let at = Place::around(now.middle(), whole.width * size, whole.height * size);
        let to = gsk::Transform::new().translate(&graphene::Point::new(at.x as f32, at.y as f32));
        // Not even a little when it's there: that makes it less sharp.
        let there = (at.width - whole.width).abs() < 0.5;
        widget.allocate(wide, high, -1, Some(if there { to } else { to.scale(size as f32, size as f32) }));
    }

    fn put(widget: &gtk::Widget, place: Place) {
        let (least_wide, ..) = widget.measure(gtk::Orientation::Horizontal, -1);
        let wide = (place.width.round() as i32).max(least_wide);
        let (least_high, ..) = widget.measure(gtk::Orientation::Vertical, wide);
        let high = (place.height.round() as i32).max(least_high);
        // What can't be made as small as that stays in the middle of it.
        let beside = |least: i32, most: f64| (f64::from(least) - most.max(1.0)).max(0.0).floor() / 2.0;
        let (x, y) = (place.x - beside(wide, place.width.round()), place.y - beside(high, place.height.round()));
        widget.allocate(
            wide,
            high,
            -1,
            Some(gsk::Transform::new().translate(&graphene::Point::new(x as f32, y as f32))),
        );
    }
}

/// Whoever is on their way to the stage from another page. They can get another
/// key meanwhile, which the stage knows.
struct Awaited {
    stage: Stage,
    key: String,
}

impl Landing for Awaited {
    fn place(&self, pages: &Pages) -> Option<Whereabouts> {
        let key = self.stage.imp().flying.borrow().clone()?;
        self.stage.whereabouts(&key, pages)
    }

    fn ground(&self, _: Hue) -> gdk::RGBA {
        Shade::Ground.rgba()
    }

    fn has_dots(&self) -> bool {
        let imp = self.stage.imp();
        let key = imp.flying.borrow();
        imp.members.borrow().iter().any(|member| Some(&member.key) == key.as_ref() && member.away)
    }

    fn show(&self, there: bool) {
        let imp = self.stage.imp();
        imp.flying.replace((!there).then(|| self.key.clone()));
        self.stage.queue_draw();
        if let Some(landed) = imp.landed.borrow().as_ref().filter(|_| there) {
            landed();
        }
    }
}

glib::wrapper! {
    pub struct Stage(ObjectSubclass<imp::Stage>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Stage {
    pub fn new() -> Self {
        glib::Object::new()
    }

    /// Show these, laid out like this. Those already here glide to their new
    /// place.
    pub fn arrange(&self, members: Vec<Member>, layout: Layout) {
        let imp = self.imp();
        {
            let before = imp.members.borrow();
            let same = before.len() == members.len() && before.iter().zip(&members).all(|(a, b)| a.same(b));
            if same && imp.layout.get() == layout {
                return;
            }
        }
        if let (Layout::Only(only), false) = (imp.layout.get(), matches!(layout, Layout::Only(_)))
            && let Some(member) = imp.members.borrow().get(only)
            && let Some(shape) = member.kind.shape()
            && let Some(shown) = imp.now.borrow_mut().get_mut(&member.key)
        {
            // The room around their video stays behind.
            shown.place = shown.place.shaped(shape, 0.0);
        }
        // Whoever was waited for before, and already is again.
        imp.leaving.borrow_mut().retain(|gone| members.iter().all(|member| member.tile != gone.member.tile));
        // Pictures, then names, then buttons: from the bottom to the top.
        for part in 0..3 {
            for widget in members.iter().filter_map(|member| match part {
                0 => Some(&member.tile),
                1 => Some(&member.tag),
                _ => member.tools.as_ref(),
            }) {
                if widget.parent().is_none() {
                    widget.set_parent(self);
                }
                widget.insert_before(self, None::<&gtk::Widget>);
            }
        }
        for member in &members {
            member.tag.set_can_target(false);
            member.widgets().for_each(|widget| look::wear(widget, member.hue));
        }
        let whom = |members: &[Member]| {
            let people = members.iter().filter(|member| !matches!(member.kind, Kind::Mine(_)));
            people.map(|member| (member.key.clone(), member.away)).collect::<Vec<_>>()
        };
        let same = same_people(&whom(&imp.members.borrow()), &whom(&members));
        let is_there = |tile: &gtk::Widget| imp.members.borrow().iter().any(|member| member.tile == *tile);
        let (before, spots) = (imp.members.replace(members), imp.spots.take());
        for (gone, spot) in before.into_iter().zip(spots).filter(|(gone, _)| !is_there(&gone.tile)) {
            let renamed = same.iter().find(|(from, _)| *from == gone.key).map(|(_, to)| to.clone());
            self.see_off(gone, spot, renamed);
        }
        for (from, to) in same {
            imp.line.borrow_mut().rename(&from, &to);
            imp.flying.borrow_mut().iter_mut().filter(|key| **key == from).for_each(|key| to.clone_into(key));
            for shown in [&imp.now, &imp.from] {
                let mut shown = shown.borrow_mut();
                if let Some(they) = shown.remove(&from) {
                    shown.insert(to.clone(), they);
                }
            }
        }
        imp.layout.set(layout);
        self.seat();
        self.twitch();
        self.glide();
        self.start();
    }

    /// The window is about to get another size, and they'll be laid out
    /// another way along with that.
    pub fn follow_window(&self) {
        let imp = self.imp();
        imp.before.set(imp.in_window().filter(|_| self.is_mapped() && look::moves(self)));
    }

    /// Somebody is gone, but not from one moment to the next.
    fn see_off(&self, member: Member, spot: Option<Spot>, renamed: Option<String>) {
        let imp = self.imp();
        let shown = imp.now.borrow().get(&member.key).copied();
        let (Some(spot), Some(shown), true) = (spot, shown, self.is_mapped() && look::moves(self)) else {
            member.widgets().for_each(|widget| widget.unparent());
            return;
        };
        // Their name may not have been where it would go by now.
        let turned = if spot.round { shown.round } else { 1.0 - shown.round };
        member.tag.set_opacity(member.tag.opacity().min(turned));
        if let Some(tools) = &member.tools {
            tools.unparent();
        }
        let member = Member { tools: None, ..member };
        member.tile.set_can_target(false);
        member.tile.set_can_focus(false);
        imp.leaving.borrow_mut().push(Leaving { member, spot, shown, left: 1.0, renamed });
    }

    /// How loud somebody talks, from 0 to 1.
    pub fn set_loud(&self, key: &str, loud: f64) {
        let line = &self.imp().line;
        if !look::moves(self) {
            if line.borrow_mut().set_talking(key, loud, Instant::now()) {
                self.queue_draw();
            }
            return;
        }
        line.borrow_mut().set_loud(key, loud);
        if loud > 0.0 {
            self.start();
        }
    }

    /// Set the line swinging where they are.
    pub fn pluck(&self, key: &str, power: f64) {
        self.imp().line.borrow_mut().pluck(key, power);
        self.start();
    }

    /// Whether they're in a ring, not in a tile.
    pub fn is_round(&self, key: &str) -> bool {
        self.spot(key).is_some_and(|spot| spot.round)
    }

    fn spot(&self, key: &str) -> Option<Spot> {
        let imp = self.imp();
        let at = imp.members.borrow().iter().position(|member| member.key == key)?;
        imp.spots.borrow().get(at).copied().flatten()
    }

    /// Where somebody in a ring is, on `other`.
    pub fn whereabouts(&self, key: &str, other: &impl IsA<gtk::Widget>) -> Option<Whereabouts> {
        self.spot(key).filter(|spot| spot.round)?;
        let Shown { place, edges: (thick, inside), .. } = self.imp().now.borrow().get(key).copied()?;
        let place = place.within(inside * zoom()).rect();
        let (off, picture) = (self.compute_point(other, &graphene::Point::zero())?, place);
        let picture = picture.offset_r(off.x(), off.y());
        Some(Whereabouts { picture, thick: thick * zoom(), gap: (inside - thick) * zoom() })
    }

    /// Where they fly to from another page.
    pub fn awaits(&self, key: &str) -> impl Landing + use<> {
        Awaited { stage: self.clone(), key: key.to_owned() }
    }

    /// Who's on their way here.
    pub fn awaited(&self) -> Option<String> {
        self.imp().flying.borrow().clone()
    }

    /// Call `landed` once they're there.
    pub fn connect_landed(&self, landed: impl Fn() + 'static) {
        self.imp().landed.replace(Some(Box::new(landed)));
    }

    /// How large somebody's video would be, whose picture is there for now, in
    /// pixels.
    pub fn room_for(&self, key: &str) -> Option<(i32, i32)> {
        let imp = self.imp();
        let members = imp.members.borrow();
        let at = members.iter().position(|member| member.key == key)?;
        let kinds: Vec<Kind> =
            members.iter().map(|member| if member.key == key { Kind::Video(WIDE) } else { member.kind }).collect();
        let spot = self.belong(&kinds, imp.layout.get()).get(at).copied()??;
        Some((spot.place.width.round() as i32, spot.place.height.round() as i32))
    }

    /// The same for a screen that's about to come.
    pub fn room_for_screen(&self) -> Option<(i32, i32)> {
        let members = self.imp().members.borrow();
        let kinds: Vec<Kind> = members.iter().map(|member| member.kind).chain([Kind::Video(WIDE)]).collect();
        let spot = self.belong(&kinds, Layout::Spotlight(members.len())).pop()??;
        Some((spot.place.width.round() as i32, spot.place.height.round() as i32))
    }

    /// Where these belong in the room there is, in pixels.
    fn belong(&self, kinds: &[Kind], layout: Layout) -> Vec<Option<Spot>> {
        let imp = self.imp();
        let (zoom, (width, height)) = (zoom(), imp.size.get());
        let size = (f64::from(width) / zoom, f64::from(height) / zoom);
        let lies = [imp.above.get(), self.foot_height()].map(|high| f64::from(high) / zoom);
        let mut spots = spots_between(lies.into(), size, kinds, layout, imp.corners.get());
        for spot in spots.iter_mut().flatten() {
            spot.place = spot.place.times(zoom);
        }
        spots
    }

    /// Something lies over the upper edge, this far down: they go below it.
    pub fn leave_room(&self, above: i32) {
        if self.imp().above.replace(above) != above {
            self.make_room();
        }
    }

    /// This is for the lower edge, see `show_foot`.
    pub fn set_foot(&self, foot: &impl IsA<gtk::Widget>) {
        let foot = foot.upcast_ref::<gtk::Widget>();
        foot.set_visible(false);
        foot.set_parent(self);
        self.imp().foot.replace(Some(foot.clone()));
    }

    /// Have it there, if that leaves enough for them, or not any more: then it
    /// fades where it was, and they already have its room.
    pub fn show_foot(&self, there: bool) {
        let imp = self.imp();
        let Some(foot) = imp.foot.borrow().clone() else { return };
        if imp.with_foot.replace(there) == there {
            return;
        }
        if let Some(before) = imp.fade.take() {
            before.pause();
        }
        foot.set_can_target(there);
        foot.set_can_focus(there);
        if !self.is_mapped() || !look::moves(self) {
            foot.set_opacity(1.0);
            foot.set_visible(there);
            return self.make_room();
        }
        if !foot.is_visible() {
            foot.set_opacity(0.0);
            foot.set_visible(true);
        }
        let target = adw::CallbackAnimationTarget::new(glib::clone!(
            #[weak]
            foot,
            move |shows| {
                foot.set_opacity(shows);
                if shows <= 0.0 && !there {
                    foot.set_visible(false);
                }
            }
        ));
        let fade = adw::TimedAnimation::new(self, foot.opacity(), f64::from(u8::from(there)), FADE_MS, target);
        fade.set_easing(adw::Easing::Linear);
        fade.play();
        imp.fade.replace(Some(fade));
        self.make_room();
    }

    fn foot_height(&self) -> i32 {
        let imp = self.imp();
        let foot = imp.foot.borrow();
        let Some(foot) = foot.as_ref().filter(|_| imp.with_foot.get()) else { return 0 };
        let (width, height) = imp.size.get();
        let (high, ..) = foot.measure(gtk::Orientation::Vertical, width);
        if height - imp.above.get() - high < px(LEAST_ABOVE_FOOT) { 0 } else { high }
    }

    fn make_room(&self) {
        self.seat();
        self.glide();
        self.go_on();
    }

    /// Whether whoever isn't there yet is being rung.
    pub fn set_ringing(&self, ringing: bool) {
        if self.imp().quiet.replace(!ringing) == ringing {
            self.twitch();
        }
    }

    /// Where everybody belongs in the room there is.
    fn seat(&self) {
        let imp = self.imp();
        let (width, height) = imp.size.get();
        if width == 0 || height == 0 {
            return;
        }
        if let Some(foot) = imp.foot.borrow().as_ref().filter(|_| imp.with_foot.get()) {
            let high = self.foot_height();
            imp.below.set(high);
            foot.set_child_visible(high > 0);
        }
        let zoom = zoom();
        let members = imp.members.borrow();
        let kinds: Vec<Kind> = members.iter().map(|member| member.kind).collect();
        let size = (f64::from(width), f64::from(height));
        let spots = self.belong(&kinds, imp.layout.get());
        let mut line = imp.line.borrow_mut();
        let small = spots.iter().flatten().any(|spot| spot.small && spot.tied.is_some());
        let upright = matches!(imp.layout.get(), Layout::Duo { .. });
        let thick = if small && !upright { THIN } else { THICK } * zoom;
        let before = imp.thick.get().0;
        imp.thick.set((if before > 0.0 { before } else { thick }, thick));
        let now = imp.now.borrow();
        let mut people = Vec::new();
        for (member, spot) in members.iter().zip(&spots) {
            member.widgets().for_each(|widget| widget.set_child_visible(spot.is_some()));
            let Some(spot) = spot else { continue };
            // A tile that turns into a ring is round once it has got there.
            let turns = spot.round && now.get(&member.key).is_some_and(|shown| shown.round < 1.0);
            if !turns || !look::moves(self) {
                set_class(&member.tile, "round", spot.round);
            }
            set_class(&member.tile, "small", spot.small);
            set_class(&member.tile, "strung", spot.tied.is_some());
            set_class(&member.tag, "under", spot.round);
            set_class(&member.tag, "small", spot.small);
            if let Some(tools) = &member.tools {
                set_class(tools, "small", spot.small || spot.round);
            }
            // A letter and three dots say nothing, and a very low tile would
            // be all name.
            let low = !spot.round && spot.place.height < if spot.small { 26.0 } else { 32.0 } * zoom;
            member.tag.set_child_visible(spot.name >= 34.0 && !low && !(spot.floating && spot.round));
            let (side, edge) = (spot.place.width.min(spot.place.height), spot.edges().1 * zoom);
            let across = if spot.round { side - 2.0 * edge } else { (side * 0.44).min(196.0 * zoom) };
            // Not while it fades: a video has taken its place.
            if spot.round || member.shows_face() {
                member.avatar.set_size(across.max(8.0) as i32);
            }
            if let Some((into, out)) = spot.tied {
                let tied = Tied { id: member.key.clone(), hue: Some(member.hue), away: member.away };
                let tall = (!spot.round).then_some(spot.place.height);
                people.push((tied, Seat { at: spot.place.middle(), width: spot.place.width, height: tall, into, out }));
            }
        }
        line.set(size, &people, None, None, !look::moves(self));
        drop(line);
        imp.spots.replace(spots);
    }

    /// From where they are now to where they belong.
    fn glide(&self) {
        let imp = self.imp();
        if let Some(before) = imp.glide.take() {
            before.pause();
        }
        self.queue_allocate();
        if !look::moves(self) {
            imp.part.set(1.0);
            return;
        }
        let whole = |shown: &Shown| {
            let (width, height) = if shown.own { (shown.place.width, shown.place.height) } else { shown.whole };
            Shown { place: Place::around(shown.place.middle(), width, height), ..*shown }
        };
        imp.thick.set((imp.line.borrow().thick, imp.thick.get().1));
        imp.from.replace(imp.now.borrow().iter().map(|(key, shown)| (key.clone(), whole(shown))).collect());
        imp.part.set(0.0);
        let target = adw::CallbackAnimationTarget::new(glib::clone!(
            #[weak(rename_to = stage)]
            self,
            move |part| {
                stage.imp().part.set(part);
                if part >= 1.0 {
                    stage.turned();
                }
                stage.queue_allocate();
            }
        ));
        let glide = adw::TimedAnimation::new(self, 0.0, 1.0, GLIDE_MS, target);
        glide.set_easing(adw::Easing::EaseOutCubic);
        glide.play();
        imp.glide.replace(Some(glide));
    }

    /// Whoever has turned from a tile into a ring is as round as that from now
    /// on.
    fn turned(&self) {
        let imp = self.imp();
        imp.before.take();
        for (member, spot) in imp.members.borrow().iter().zip(imp.spots.borrow().iter()) {
            if let Some(spot) = spot {
                set_class(&member.tile, "round", spot.round);
            }
        }
    }

    /// While somebody isn't there yet, the line twitches now and then: it's
    /// ringing at their end.
    fn twitch(&self) {
        let imp = self.imp();
        let ringing = !imp.quiet.get() && imp.members.borrow().iter().any(|member| member.away);
        if !ringing {
            if let Some(twitching) = imp.twitching.take() {
                twitching.remove();
            }
            return;
        }
        if imp.twitching.borrow().is_some() {
            return;
        }
        let twitching = glib::timeout_add_local(
            TWITCH,
            glib::clone!(
                #[weak(rename_to = stage)]
                self,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    let away: Vec<String> = {
                        let members = stage.imp().members.borrow();
                        members.iter().filter(|member| member.away).map(|member| member.key.clone()).collect()
                    };
                    away.iter().for_each(|key| stage.pluck(key, 210.0));
                    glib::ControlFlow::Continue
                }
            ),
        );
        imp.twitching.replace(Some(twitching));
    }

    /// Something happened: sway again for a while.
    fn start(&self) {
        self.imp().alone.set(0.0);
        self.go_on();
    }

    /// Move, as long as there's something that does.
    fn go_on(&self) {
        let imp = self.imp();
        if !self.is_mapped() || imp.ticking.borrow().is_some() {
            return;
        }
        if !look::moves(self) {
            imp.line.borrow_mut().calm();
            self.queue_allocate();
            return;
        }
        imp.last.set(0);
        let ticking = self.add_tick_callback(|stage, clock| stage.tick(clock.frame_time()));
        imp.ticking.replace(Some(ticking));
    }

    fn tick(&self, now: i64) -> glib::ControlFlow {
        let imp = self.imp();
        if !look::moves(self) {
            // That was switched off just now.
            imp.line.borrow_mut().calm();
            imp.all_left();
            self.queue_allocate();
            imp.ticking.take();
            return glib::ControlFlow::Break;
        }
        let last = imp.last.get();
        let quick = !imp.leaving.borrow().is_empty() || imp.line.borrow().is_quick();
        if last != 0 && now - last < STEP && !quick {
            return glib::ControlFlow::Continue;
        }
        imp.last.set(now);
        let passed = if last == 0 { 1.0 / 60.0 } else { (now - last) as f64 / 1e6 };
        let alone = imp.alone.get() + passed;
        imp.alone.set(alone);
        // The last seconds of it, less and less.
        let sway = ((LIVELY - alone) / 4.0).clamp(0.0, 1.0);
        let busy = imp.line.borrow_mut().step(passed, 0.7 * sway * sway * (3.0 - 2.0 * sway));
        let left: Vec<Leaving> = {
            let mut leaving = imp.leaving.borrow_mut();
            leaving.iter_mut().for_each(|gone| gone.left -= passed.min(0.03) / LEAVES);
            leaving.extract_if(.., |gone| gone.left <= 0.0).collect()
        };
        for gone in left {
            gone.member.widgets().for_each(|widget| widget.unparent());
        }
        self.queue_allocate();
        if busy || quick {
            return glib::ControlFlow::Continue;
        }
        imp.ticking.take();
        glib::ControlFlow::Break
    }

    fn listen(&self) {
        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion(glib::clone!(
            #[weak(rename_to = stage)]
            self,
            move |_, x, y| stage.pointed(Some((x, y)))
        ));
        motion.connect_enter(glib::clone!(
            #[weak(rename_to = stage)]
            self,
            move |_, x, y| stage.pointed(Some((x, y)))
        ));
        motion.connect_leave(glib::clone!(
            #[weak(rename_to = stage)]
            self,
            move |_| stage.pointed(None)
        ));
        self.add_controller(motion);

        // The small one can be dragged to another corner, and somebody on the
        // line pulled at. On the stage, not the tile: that moves along with
        // the pointer.
        let drag = gtk::GestureDrag::new();
        drag.connect_drag_begin(glib::clone!(
            #[weak(rename_to = stage)]
            self,
            move |drag, x, y| {
                let imp = stage.imp();
                let held = imp.under(x, y).and_then(|(key, spot)| {
                    if spot.floating {
                        return Some(Held::Floating(key));
                    }
                    let at = imp.line.borrow().place(&key).filter(|_| spot.round)?.at;
                    Some(Held::Somebody(key, (at.0 - x, at.1 - y)))
                });
                if held.is_none() {
                    drag.set_state(gtk::EventSequenceState::Denied);
                }
                imp.held.replace(held);
            }
        ));
        drag.connect_drag_update(glib::clone!(
            #[weak(rename_to = stage)]
            self,
            move |drag, x, y| {
                let imp = stage.imp();
                let claimed = drag
                    .current_sequence()
                    .is_some_and(|sequence| drag.sequence_state(&sequence) == gtk::EventSequenceState::Claimed);
                if !claimed && x.hypot(y) < DRAG_FROM {
                    return;
                }
                let held = imp.held.borrow().clone();
                match held {
                    None => return,
                    Some(Held::Floating(key)) => {
                        imp.dragged.replace(Some((key, (x, y))));
                        stage.queue_allocate();
                    }
                    Some(Held::Somebody(key, off)) => {
                        let Some(from) = drag.start_point() else { return };
                        imp.line.borrow_mut().hold(&key, Some((from.0 + x + off.0, from.1 + y + off.1)));
                        stage.set_cursor_from_name(Some("grabbing"));
                        stage.start();
                    }
                }
                // Now it's no click on the tile any more.
                drag.set_state(gtk::EventSequenceState::Claimed);
            }
        ));
        drag.connect_drag_end(glib::clone!(
            #[weak(rename_to = stage)]
            self,
            move |_, _, _| stage.let_go()
        ));
        drag.connect_cancel(glib::clone!(
            #[weak(rename_to = stage)]
            self,
            move |_, _| stage.let_go()
        ));
        self.add_controller(drag);
    }

    fn let_go(&self) {
        let imp = self.imp();
        match imp.held.take() {
            Some(Held::Somebody(key, _)) => {
                imp.line.borrow_mut().hold(&key, None);
                self.set_cursor(None);
                self.start();
            }
            Some(Held::Floating(key)) if imp.dragged.borrow().is_some() => {
                if let Some((x, y)) = imp.now.borrow().get(&key).map(|shown| shown.place.middle()) {
                    let left = x < f64::from(self.width()) / 2.0;
                    let top = y < f64::from(self.height() + imp.above.get() - imp.below.get()) / 2.0;
                    let corner = match (top, left) {
                        (true, true) => Corner::TopLeft,
                        (true, false) => Corner::TopRight,
                        (false, true) => Corner::BottomLeft,
                        (false, false) => Corner::BottomRight,
                    };
                    let screen = imp
                        .members
                        .borrow()
                        .iter()
                        .any(|member| member.key == key && matches!(member.kind, Kind::Mine(_)));
                    let (small, screens) = imp.corners.get();
                    imp.corners.set(if screen { (small, Some(corner)) } else { (corner, screens) });
                }
                imp.dragged.take();
                self.seat();
                self.glide();
            }
            _ => {}
        }
    }

    /// The pointer is there: whoever it's over shows what can be done with
    /// them, and what it crosses trembles.
    fn pointed(&self, at: Option<(f64, f64)>) {
        let imp = self.imp();
        let before = imp.pointer.replace(at);
        let under = at.and_then(|(x, y)| imp.under(x, y));
        for member in imp.members.borrow().iter() {
            if let Some(tools) = &member.tools {
                set_class(tools, "over", under.as_ref().is_some_and(|(key, _)| *key == member.key));
            }
        }
        let round = under.as_ref().filter(|(_, spot)| spot.round && spot.tied.is_some());
        let mut line = imp.line.borrow_mut();
        let other = line.set_over(round.map(|(key, _)| key.as_str()));
        if let (Some(before), Some(now), None) = (before, at, &under) {
            line.crossed(before, now);
        }
        drop(line);
        if !imp.spots.borrow().iter().flatten().any(|spot| spot.tied.is_some()) {
            return;
        }
        // GTK also says so whenever something was laid out under a still
        // pointer, as each step of the line does: it would never rest.
        if before != at {
            self.start();
        } else if other {
            self.go_on();
        }
    }
}

fn set_class(widget: &impl IsA<gtk::Widget>, class: &str, on: bool) {
    if on {
        widget.add_css_class(class);
    } else {
        widget.remove_css_class(class);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [(f64, f64); 6] =
        [(1100.0, 700.0), (360.0, 600.0), (1920.0, 1080.0), (700.0, 300.0), (796.0, 560.0), (420.0, 260.0)];
    /// In the smallest window: there's room for four.
    const LEAST: (f64, f64) = (332.0, 120.0);

    /// Nobody has a camera, all have, or some.
    const CAMERAS: [usize; 4] = [0, 0b1111_1111_1111, 0b0101_1010_0110, 0b0000_0000_0001];

    /// With how many people it's tried in which size.
    fn sizes() -> impl Iterator<Item = ((f64, f64), usize)> {
        SIZES.into_iter().map(|size| (size, 12)).chain([(LEAST, 4)])
    }

    fn inside(place: &Place, width: f64, height: f64) -> bool {
        place.x >= -0.01
            && place.y >= -0.01
            && place.x + place.width <= width + 0.01
            && place.y + place.height <= height + 0.01
    }

    const HERE: (Corner, Option<Corner>) = (Corner::BottomRight, None);

    fn kinds(cameras: &[bool]) -> Vec<Kind> {
        cameras.iter().map(|camera| if *camera { Kind::Video(WIDE) } else { Kind::Picture }).collect()
    }

    #[test]
    fn they_fit_and_keep_off_each_other() {
        for ((width, height), most) in sizes() {
            for count in 1..=most {
                for cameras in CAMERAS {
                    let cameras: Vec<bool> = (0..count).map(|at| cameras >> at & 1 == 1).collect();
                    for layout in [Layout::Grid, Layout::Spotlight(0), Layout::Spotlight(count - 1)] {
                        let spots = spots(width, height, &kinds(&cameras), layout, HERE);
                        let places: Vec<Place> = spots.iter().flatten().map(|spot| spot.place).collect();
                        assert_eq!(places.len(), count);
                        for (index, place) in places.iter().enumerate() {
                            let what = format!("{layout:?} {cameras:?} in {width}x{height}: {place:?}");
                            assert!(inside(place, width, height), "{what}");
                            assert!(places[index + 1..].iter().all(|other| place.off(other)), "{what}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn nobody_is_under_what_lies_over_them() {
        // As high as "Your microphone is silent" is.
        const BAR: f64 = 58.0;
        let low = [120.0, 140.0, 160.0, 180.0, 220.0].into_iter().flat_map(|high| [(332.0, high), (900.0, high)]);
        for ((width, height), mine) in SIZES.into_iter().chain(low).flat_map(|size| [(size, false), (size, true)]) {
            // One's own screen leaves room for six there.
            let most = if mine && height < 240.0 { 6 } else { 12 };
            for (count, cameras) in (1..=most).flat_map(|count| CAMERAS.map(|cameras| (count, cameras))) {
                let cameras: Vec<bool> = (0..count).map(|at| cameras >> at & 1 == 1).collect();
                let mut kinds = kinds(&cameras);
                kinds.extend(mine.then_some(Kind::Mine(WIDE)));
                let mut layouts =
                    vec![Layout::Grid, Layout::Spotlight(0), Layout::Spotlight(count - 1), Layout::Only(0)];
                if count == 2 {
                    layouts.extend([(0, 1), (1, 0)].map(|(large, small)| Layout::Duo { large, small }));
                }
                for layout in layouts {
                    let spots = spots_between((BAR, 0.0), (width, height), &kinds, layout, HERE);
                    let what = format!("{layout:?} {kinds:?} in {width}x{height}: {spots:?}");
                    for spot in spots.iter().flatten() {
                        assert!(spot.with_name().y >= BAR && inside(&spot.place, width, height), "{what}");
                        assert!(spot.place.width > 12.0, "{what}");
                    }
                    let people: Vec<&Spot> = spots[..count].iter().flatten().filter(|spot| !spot.floating).collect();
                    for one in &people {
                        let others = people.iter().filter(|other| *other != one);
                        assert!(others.map(|other| other.place).all(|other| one.with_name().off(&other)), "{what}");
                    }
                    if let Layout::Spotlight(large) | Layout::Duo { large, .. } = layout
                        && cameras[large]
                    {
                        // There's still something to see of the large one.
                        let place = spots[large].unwrap().place;
                        assert!(place.height >= (height - BAR - 2.0 * SHINE) / 5.0, "{what}");
                    }
                }
            }
        }
    }

    #[test]
    fn nobody_is_on_what_is_at_the_foot() {
        // As high as the faces of whoever isn't in a group's call are.
        const FOOT: f64 = 126.0;
        for (width, height) in SIZES.into_iter().chain([(332.0, FOOT + f64::from(LEAST_ABOVE_FOOT))]) {
            for (cameras, mine) in [(0b00, false), (0b10, false), (0b00, true), (0b10, true)] {
                let mut kinds = kinds(&[cameras & 1 == 1, cameras >> 1 & 1 == 1]);
                kinds.extend(mine.then_some(Kind::Mine(WIDE)));
                for layout in [(0, 1), (1, 0)].map(|(large, small)| Layout::Duo { large, small }) {
                    if height - FOOT < f64::from(LEAST_ABOVE_FOOT) {
                        continue;
                    }
                    let spots = spots_between((0.0, FOOT), (width, height), &kinds, layout, HERE);
                    for spot in spots.iter().flatten() {
                        let what = format!("{layout:?} {kinds:?} in {width}x{height}: {spots:?}");
                        assert!(inside(&spot.with_name(), width, height - FOOT), "{what}");
                        assert!(spot.place.width > 24.0, "{what}");
                    }
                }
            }
        }
    }

    #[test]
    fn names_have_room() {
        for (width, height) in SIZES.into_iter().filter(|(_, height)| *height >= 300.0) {
            for count in 1..=6 {
                let spots = spots(width, height, &vec![Kind::Picture; count], Layout::Grid, HERE);
                for spot in spots.iter().flatten().filter(|spot| !spot.above) {
                    let below = spot.place.y + spot.place.height + 26.0;
                    assert!(below <= height, "{count} in {width}x{height}: {below}");
                    let under = Place { y: spot.place.y + spot.place.height, height: 24.0, ..spot.place };
                    let free = spots.iter().flatten().all(|other| under.off(&other.place));
                    assert!(free, "{count} in {width}x{height}");
                }
            }
        }
    }

    #[test]
    fn two_without_a_camera_sit_beside_each_other() {
        let duo = Layout::Duo { large: 0, small: 1 };
        let spots: Vec<Spot> = spots(796.0, 560.0, &kinds(&[false, false]), duo, HERE).into_iter().flatten().collect();
        assert!(spots.iter().all(|spot| spot.round && spot.tied.is_some()));
        assert_eq!((spots[0].place.width, spots[0].place.y), (196.0, spots[1].place.y));
        assert!(spots[0].place.x < spots[1].place.x);
    }

    #[test]
    fn the_small_one_is_tied_under_the_large_one() {
        for small in [true, false] {
            let duo = Layout::Duo { large: 0, small: 1 };
            let spots: Vec<Spot> =
                spots(796.0, 560.0, &kinds(&[true, small]), duo, HERE).into_iter().flatten().collect();
            assert!(spots[0].place.width > 600.0, "{:?}", spots[0].place);
            assert!(spots[1].place.y >= spots[0].place.y + spots[0].place.height + BELOW - 0.01);
            assert_eq!((spots[1].round, spots[1].floating), (!small, false));
            assert!(spots[1].place.y + spots[1].place.height <= 560.01);
        }
    }

    #[test]
    fn or_beside_it_where_that_leaves_more() {
        // A low window, and a phone held upright.
        for (height, shape) in [(330.0, WIDE), (560.0, 9.0 / 16.0)] {
            for (large, small) in [(0, 1), (1, 0)] {
                let mut kinds = [Kind::Video(WIDE); 2];
                kinds[large] = Kind::Video(shape);
                let spots = spots(1000.0, height, &kinds, Layout::Duo { large, small }, HERE);
                let place = spots[large].unwrap().place;
                assert!((place.height - (height - 2.0 * SHINE)).abs() < 0.01, "{place:?}");
                let inner = place.within(EDGE);
                assert!((inner.width / inner.height - shape).abs() < 0.001, "{place:?}");
                // In the order they're on the line.
                let (first, second) = (spots[0].unwrap(), spots[1].unwrap());
                assert!(first.place.x + first.place.width + BESIDE <= second.place.x + 0.01);
                assert!(!first.floating && !second.floating && inside(&second.place, 1000.0, height));
            }
        }
    }

    #[test]
    fn or_in_its_corner_where_there_is_little_room() {
        let duo = Layout::Duo { large: 0, small: 1 };
        let spots = spots(420.0, 300.0, &[Kind::Video(WIDE); 2], duo, (Corner::TopLeft, None));
        assert_eq!(spots[0].unwrap().place.width, 420.0 - 2.0 * SHINE);
        let small = spots[1].unwrap();
        assert!(small.floating);
        assert_eq!((small.place.x, small.place.y), (SHINE + MARGIN, SHINE + MARGIN));
    }

    #[test]
    fn what_is_shared_from_here_covers_nobody() {
        for ((width, height), most) in sizes() {
            for count in 1..=most {
                let mut kinds = vec![Kind::Picture; count];
                let without = spots(width, height, &kinds, Layout::Grid, HERE);
                kinds.insert(count / 2, Kind::Mine(WIDE));
                let mut people = spots(width, height, &kinds, Layout::Grid, HERE);
                let mine = people.remove(count / 2).unwrap();
                assert!(mine.floating && !mine.round && inside(&mine.place, width, height));
                for spot in people.iter().flatten() {
                    let what = format!("{count} in {width}x{height}: {:?} and {:?}", mine.place, spot.place);
                    assert!(mine.place.off(&spot.with_name()) && inside(&spot.place, width, height), "{what}");
                }
                // They only make room for it where no corner is free.
                let corner = |corner| {
                    let place = in_corner(width - 2.0 * SHINE, height - 2.0 * SHINE, corner, Some(WIDE));
                    let place = Place { x: place.x + SHINE, y: place.y + SHINE, ..place };
                    without.iter().flatten().all(|spot| place.off(&spot.with_name()))
                };
                assert_eq!(people == without, Corner::ALL.into_iter().any(corner), "{count} in {width}x{height}");
            }
        }
        // Room beside it in a low window, above it in a narrow one.
        for (width, height) in [(700.0, 300.0), (360.0, 600.0)] {
            let kinds = [Kind::Picture, Kind::Picture, Kind::Mine(WIDE)];
            let spots = spots(width, height, &kinds, Layout::Grid, HERE);
            assert!(spots[0].unwrap().place.width > 140.0, "{width}x{height}: {:?}", spots[0]);
        }
        // Not over the small one of two either, whoever put it there.
        let duo = Layout::Duo { large: 0, small: 2 };
        let videos = [Kind::Video(WIDE), Kind::Mine(WIDE), Kind::Video(WIDE)];
        for screens in [None, Some(Corner::BottomRight)] {
            let spots = spots(420.0, 300.0, &videos, duo, (Corner::BottomRight, screens));
            assert!(spots[2].unwrap().floating);
            assert!(spots[1].unwrap().place.off(&spots[2].unwrap().place));
        }
    }

    #[test]
    fn it_stays_where_it_was_put() {
        let mut kinds = vec![Kind::Picture; 3];
        kinds.push(Kind::Mine(WIDE));
        for corner in Corner::ALL {
            let spots = spots(700.0, 500.0, &kinds, Layout::Grid, (Corner::BottomRight, Some(corner)));
            let (x, y) = spots[3].unwrap().place.middle();
            let left = matches!(corner, Corner::TopLeft | Corner::BottomLeft);
            let top = matches!(corner, Corner::TopLeft | Corner::TopRight);
            assert_eq!((x < 350.0, y < 250.0), (left, top));
        }
    }

    #[test]
    fn unless_it_is_the_large_one() {
        let all = [Kind::Picture, Kind::Mine(WIDE), Kind::Picture];
        let spots = spots(1100.0, 700.0, &all, Layout::Spotlight(1), HERE);
        assert!(!spots[1].unwrap().floating && spots[1].unwrap().place.width > 900.0);
        assert!(spots[0].unwrap().small && spots[2].unwrap().small);
    }

    #[test]
    fn whoever_was_waited_for_is_who_comes() {
        let these = |people: &[(&str, bool)]| people.iter().map(|(key, away)| ((*key).to_owned(), *away)).collect();
        let same = |before: &[(&str, bool)], now: &[(&str, bool)]| {
            let (before, now): (Vec<_>, Vec<_>) = (these(before), these(now));
            same_people(&before, &now)
        };
        let (waits, talks) = (&[("away", true), ("you", false)], &[("b", false), ("you", false)]);
        assert_eq!(same(waits, talks), [("away".into(), "b".into())]);
        // They've lost their connection.
        assert_eq!(same(talks, waits), [("b".into(), "away".into())]);
        // Nobody else has come, or it's somebody else.
        assert_eq!(same(waits, waits), []);
        assert_eq!(same(&waits[1..], waits), []);
        assert_eq!(same(talks, &[("c", false), ("you", false)]), []);
        assert_eq!(same(talks, &talks[1..]), []);
    }

    #[test]
    fn whoever_was_known_to_be_there_stays() {
        let these = |people: &[(&str, bool)]| people.iter().map(|(key, away)| ((*key).to_owned(), *away)).collect();
        let same = |before: &[(&str, bool)], now: &[(&str, bool)]| {
            let (before, now): (Vec<_>, Vec<_>) = (these(before), these(now));
            same_people(&before, &now)
        };
        // You get in, and they're told one after the other, as they come.
        let known = [("a", false), ("b", false), ("", true)];
        assert_eq!(same(&known, &[("a", false), ("b:1", false), ("", false)]), [("b".into(), "b:1".into())]);
        let both = [("b:1", false), ("a:7", false), ("", false)];
        assert_eq!(same(&known, &both), [("a".into(), "a:7".into()), ("b".into(), "b:1".into())]);
        // With a second device, and with somebody else.
        assert_eq!(same(&both, &[("a:7", false), ("a:8", false), ("b:1", false), ("", false)]), []);
        assert_eq!(same(&known[..1], &[("c:1", false)]), []);
        // Nobody is there any more: they're waited for.
        assert_eq!(same(&known, &[("?", true), ("", false)]), [("a".into(), "?".into())]);
    }

    #[test]
    fn only_one_is_shown_in_full_screen() {
        let spots = spots(800.0, 600.0, &kinds(&[false, true, true]), Layout::Only(1), HERE);
        assert_eq!(spots.iter().flatten().count(), 1);
        assert!(spots[1].is_some_and(|spot| spot.tied.is_none() && !spot.round));
    }
}
