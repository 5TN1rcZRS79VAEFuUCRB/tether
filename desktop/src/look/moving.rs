//! Painting what looks different in the next frame already.
//!
//! GTK has cairo do that, and it keeps the shape of every path it has drawn
//! for half a minute and longer, in case it's needed again. A line that sways
//! is a new path in every frame: that took 60 MB a second, up to 2 GB. So such
//! lines are painted here, which is also several times as fast: a pixel is
//! part of a line if it's close enough to it.
//!
//! What only turns or goes elsewhere is painted once (`Still`), and from then
//! on the graphics card moves it.

use std::{f64::consts::TAU, iter, ops::Range};

use gtk::{cairo, gdk, glib, graphene, gsk, prelude::*};

use super::{
    Hue,
    colour::tilt,
    line::{Point, length, mix, point},
};

/// What a line is drawn with.
#[derive(Debug, Clone)]
pub enum Ink {
    One(gdk::RGBA),
    /// From one point to another through these colours, each with how far
    /// along that is, in order.
    Through(Point, Point, Vec<(f32, gdk::RGBA)>),
}

impl Ink {
    /// Through these, one after the other, all as far from the next.
    pub fn evenly(from: Point, to: Point, colours: &[gdk::RGBA]) -> Self {
        if let [colour] = colours {
            return Self::One(*colour);
        }
        let last = colours.len().saturating_sub(1) as f32;
        Self::Through(from, to, colours.iter().enumerate().map(|(at, colour)| (at as f32 / last, *colour)).collect())
    }

    /// Both of somebody's, round something that size.
    pub fn round(hue: Hue, middle: Point, size: Point) -> Self {
        let (right, down) = tilt(size);
        let (from, to) = ((middle.0 - right, middle.1 - down), (middle.0 + right, middle.1 + down));
        Self::evenly(from, to, &hue.both())
    }

    /// So much of it.
    pub fn with_alpha(self, alpha: f32) -> Self {
        let less = |colour: gdk::RGBA| colour.with_alpha(colour.alpha() * alpha);
        match self {
            Self::One(colour) => Self::One(less(colour)),
            Self::Through(from, to, colours) => {
                Self::Through(from, to, colours.into_iter().map(|(at, colour)| (at, less(colour))).collect())
            }
        }
    }

    /// On all of that.
    pub fn fill(&self, snapshot: &gtk::Snapshot, area: &graphene::Rect) {
        match self {
            Self::One(colour) => snapshot.append_color(colour, area),
            Self::Through(from, to, colours) => {
                let stops: Vec<_> = colours.iter().map(|(at, colour)| gsk::ColorStop::new(*at, *colour)).collect();
                snapshot.append_linear_gradient(area, &point(*from), &point(*to), &stops);
            }
        }
    }
}

/// All lines of a widget that move, in one frame.
#[derive(Default)]
pub struct Moving(Vec<Strokes>);

/// Lines with the same ink, with round ends.
struct Strokes {
    ways: Vec<Vec<Point>>,
    thick: f64,
    ink: Ink,
}

impl Moving {
    /// A line through these points.
    pub fn line(&mut self, points: Vec<Point>, thick: f64, ink: Ink) {
        self.0.push(Strokes { ways: vec![points], thick, ink });
    }

    /// The same as dashes. Their round ends come on top of how long they are
    /// and take from the gaps between them; those that are 0 long are dots.
    pub fn dashes(&mut self, points: &[Point], (dash, gap): (f64, f64), thick: f64, ink: Ink) {
        self.0.push(Strokes { ways: dashes(points, dash, gap), thick, ink });
    }

    /// The dots round somebody who isn't there yet. There are as many on the
    /// way there as at the end of it, where they go along `whole`, and the line
    /// would be as `thick` as the second of these.
    pub fn dots(&mut self, points: &[Point], whole: &[Point], thick: (f64, f64), ink: Ink) {
        let long =
            |way: &[Point]| way.windows(2).map(|two| length((two[1].0 - two[0].0, two[1].1 - two[0].1))).sum::<f64>();
        let gap = thick.1 * 2.2 * long(points) / long(whole).max(1.0);
        self.dashes(points, (0.0, gap), thick.0 * 0.8, ink.with_alpha(0.6));
    }

    pub fn show(self, widget: &impl IsA<gtk::Widget>, snapshot: &gtk::Snapshot) {
        let Some(grid) = Grid::of(widget.as_ref()) else { return };
        for cell in self.0.into_iter().filter_map(|strokes| Cell::new(strokes, &grid)) {
            snapshot.append_texture(&cell.painted(), &grid.place(cell.at, (cell.wide, cell.high)));
        }
    }
}

/// The parts of a way that are `dash` long, `gap` from one to the next. On a
/// way that ends where it began, the gaps are changed a little so that they
/// come out even.
fn dashes(points: &[Point], dash: f64, gap: f64) -> Vec<Vec<Point>> {
    let far = |a: Point, b: Point| length((b.0 - a.0, b.1 - a.1));
    let (mut gap, mut most) = (gap.max(0.5), usize::MAX);
    if let [first, .., last] = points
        && far(*first, *last) < 0.01
    {
        let all: f64 = points.windows(2).map(|two| far(two[0], two[1])).sum();
        let count = (all / (dash + gap)).round().max(1.0);
        (gap, most) = ((all / count - dash).max(0.5), count as usize);
    }
    let mut ways = Vec::new();
    let mut now = points.first().map(|first| vec![*first]);
    let mut left = dash;
    for two in points.windows(2) {
        let (mut from, to) = (two[0], two[1]);
        let mut rest = far(from, to);
        while rest > left {
            from = (mix(from.0, to.0, left / rest), mix(from.1, to.1, left / rest));
            rest -= left;
            match &mut now {
                Some(way) => {
                    way.push(from);
                    ways.extend(now.take());
                    left = gap;
                }
                None => {
                    now = Some(vec![from]);
                    left = dash;
                }
            }
        }
        left -= rest;
        if let Some(way) = &mut now {
            way.push(to);
        }
    }
    ways.extend(now);
    ways.truncate(most);
    ways
}

/// Points along a curve, so close together that it looks round.
pub fn along([a, b, c, d]: [Point; 4]) -> Vec<Point> {
    let far = |a: Point, b: Point| length((b.0 - a.0, b.1 - a.1));
    let count = ((far(a, b) + far(b, c) + far(c, d)) / 5.0).clamp(8.0, 200.0) as usize;
    let on = |u: f64| {
        let v = 1.0 - u;
        let on =
            |a: f64, b: f64, c: f64, d: f64| v * v * v * a + 3.0 * v * v * u * b + 3.0 * v * u * u * c + u * u * u * d;
        (on(a.0, b.0, c.0, d.0), on(a.1, b.1, c.1, d.1))
    };
    (0..=count).map(|step| on(step as f64 / count as f64)).collect()
}

/// Once around something with round corners, if it has any size.
pub fn around((x, y): Point, (wide, high): Point, round: f64) -> Vec<Point> {
    if wide <= 0.0 || high <= 0.0 {
        return Vec::new();
    }
    let round = round.min(wide / 2.0).min(high / 2.0).max(0.0);
    let corners = [
        (x + wide - round, y + round),
        (x + wide - round, y + high - round),
        (x + round, y + high - round),
        (x + round, y + round),
    ];
    let turns = corners.into_iter().enumerate().flat_map(|(corner, middle)| turn(middle, round, corner));
    iter::once((x + round, y)).chain(turns).collect()
}

/// Round the first corner of that, which is the upper right one, or the
/// second, and so on.
pub fn turn(middle: Point, round: f64, corner: usize) -> Vec<Point> {
    let steps = (round / 3.0).clamp(4.0, 60.0) as usize;
    let on = (0..=steps).map(|step| (corner as f64 - 1.0 + step as f64 / steps as f64) * TAU / 4.0);
    on.map(|angle| (middle.0 + angle.cos() * round, middle.1 + angle.sin() * round)).collect()
}

/// That part of such a way, from where it's met going out of its `middle` to
/// that `side`: both ways round, until the two ends meet.
pub fn part_around(around: &[Point], middle: Point, side: f64, part: f64) -> Vec<Point> {
    let (sin, cos) = side.sin_cos();
    let met = around.windows(2).enumerate().find_map(|(at, pair)| {
        let beside = |point: Point| (point.1 - middle.1) * cos - (point.0 - middle.0) * sin;
        let (one, two) = (beside(pair[0]), beside(pair[1]));
        let on = one / (one - two);
        let met = (mix(pair[0].0, pair[1].0, on), mix(pair[0].1, pair[1].1, on));
        let ahead = (met.0 - middle.0) * cos + (met.1 - middle.1) * sin > 0.0;
        ((0.0..=1.0).contains(&on) && ahead).then_some((at, met))
    });
    let (Some((at, met)), [_, points @ ..]) = (met, around) else { return Vec::new() };
    let far = |a: Point, b: Point| length((b.0 - a.0, b.1 - a.1));
    let half = around.windows(2).map(|two| far(two[0], two[1])).sum::<f64>() * part / 2.0;
    let go = |points: &mut dyn Iterator<Item = &Point>| {
        let (mut way, mut from, mut left) = (Vec::new(), met, half);
        for to in points {
            let next = far(from, *to);
            if next >= left {
                let on = left / next.max(f64::MIN_POSITIVE);
                way.push((mix(from.0, to.0, on), mix(from.1, to.1, on)));
                break;
            }
            way.push(*to);
            (from, left) = (*to, left - next);
        }
        way
    };
    // The first point is the last one, too.
    let ahead = go(&mut points.iter().cycle().skip(at).take(points.len()));
    let back = go(&mut points.iter().rev().cycle().skip(points.len() - at).take(points.len()));
    back.into_iter().rev().chain([met]).chain(ahead).collect()
}

/// Where the pixels of the screen are, seen from a widget.
struct Grid {
    scale: f64,
    /// The widget's corner in its window.
    corner: Point,
    /// How many pixels the window has across and down.
    window: Point,
}

impl Grid {
    fn of(widget: &gtk::Widget) -> Option<Self> {
        let native = widget.native()?;
        let surface = native.surface()?;
        let at = widget.compute_point(&native, &graphene::Point::zero())?;
        let ((x, y), scale) = (native.surface_transform(), surface.scale());
        Some(Self {
            scale,
            corner: (x + f64::from(at.x()), y + f64::from(at.y())),
            window: (f64::from(surface.width()) * scale, f64::from(surface.height()) * scale),
        })
    }

    /// Where a point of the widget is among the pixels.
    fn pixel(&self, (x, y): Point) -> Point {
        ((self.corner.0 + x) * self.scale, (self.corner.1 + y) * self.scale)
    }

    /// Where pixels are in the widget.
    fn place(&self, (x, y): Point, (wide, high): (usize, usize)) -> graphene::Rect {
        let [x, y, wide, high] = [x, y, wide as f64, high as f64].map(|pixels| pixels / self.scale);
        graphene::Rect::new((x - self.corner.0) as f32, (y - self.corner.1) as f32, wide as f32, high as f32)
    }
}

/// Lines with the same ink, and all pixels of the window they touch.
struct Cell {
    /// Its corner among the window's pixels: whole ones.
    at: Point,
    wide: usize,
    high: usize,
    /// As seen from there, in pixels.
    strokes: Strokes,
}

/// So many pixels are dyed at once.
const GROUP: usize = 8;

impl Cell {
    fn new(mut strokes: Strokes, grid: &Grid) -> Option<Self> {
        strokes.thick *= grid.scale;
        let mut points = strokes.ways.iter_mut().flatten();
        let first = points.next()?;
        *first = grid.pixel(*first);
        let (mut least, mut most) = (*first, *first);
        for place in points {
            *place = grid.pixel(*place);
            least = (least.0.min(place.0), least.1.min(place.1));
            most = (most.0.max(place.0), most.1.max(place.1));
        }
        let reach = strokes.thick / 2.0 + 1.0;
        let at = ((least.0 - reach).floor().max(0.0), (least.1 - reach).floor().max(0.0));
        let end = ((most.0 + reach).ceil().min(grid.window.0), (most.1 + reach).ceil().min(grid.window.1));
        let seen = end.0 > at.0 && end.1 > at.1;
        if !seen {
            return None;
        }
        let here = |(x, y): Point| (x - at.0, y - at.1);
        strokes.ways.iter_mut().flatten().for_each(|place| *place = here(*place));
        if let Ink::Through(from, to, _) = &mut strokes.ink {
            (*from, *to) = (here(grid.pixel(*from)), here(grid.pixel(*to)));
        }
        let (wide, high) = ((end.0 - at.0).ceil() as usize, (end.1 - at.1).ceil() as usize);
        Some(Self { at, wide: wide.next_multiple_of(GROUP), high, strokes })
    }

    fn painted(&self) -> gdk::MemoryTexture {
        let mut cover = Cover::new(self.wide, self.high);
        self.strokes.ways.iter().for_each(|way| cover.line(way, self.strokes.thick));
        let pixels = glib::Bytes::from_owned(cover.dyed(&self.strokes.ink));
        let format = gdk::MemoryFormat::B8g8r8a8Premultiplied;
        gdk::MemoryTexture::new(self.wide as i32, self.high as i32, format, &pixels, self.wide * 4)
    }
}

/// How much of each pixel of a cell is covered: 1 for all of it, or more.
struct Cover {
    wide: usize,
    pixels: Vec<f32>,
    /// Where there's something in each row.
    rows: Vec<Range<usize>>,
}

// Without those of the standard library's rules that would take longer.
fn more(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

fn less(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

impl Cover {
    /// `wide` is made of whole groups.
    fn new(wide: usize, high: usize) -> Self {
        Self { wide, pixels: vec![0.0; wide * high], rows: vec![wide..0; high] }
    }

    /// What's in the middle of the line is covered, and what's right at its
    /// edge is half covered.
    fn line(&mut self, points: &[Point], thick: f64) {
        let reach = (thick / 2.0) as f32 + 0.5;
        for two in points.windows(2) {
            let [(ax, ay), (bx, by)] = [two[0], two[1]].map(|(x, y)| (x as f32, y as f32));
            let (dx, dy) = (bx - ax, by - ay);
            let part = 1.0 / more(dx * dx + dy * dy, 1e-6);
            let across = (less(ax, bx) - reach) as usize..((more(ax, bx) + reach) as usize + 1).min(self.wide);
            let down = (less(ay, by) - reach) as usize..((more(ay, by) + reach) as usize + 1).min(self.rows.len());
            if across.is_empty() {
                continue;
            }
            let first = across.start as f32 + 0.5 - ax;
            for y in down {
                let touched = &mut self.rows[y];
                *touched = touched.start.min(across.start)..touched.end.max(across.end);
                let py = y as f32 + 0.5 - ay;
                let row = &mut self.pixels[y * self.wide..][across.clone()];
                for (at, pixel) in row.iter_mut().enumerate() {
                    let px = first + at as i32 as f32;
                    // To the nearest point of this piece.
                    let nearest = less(more((px * dx + py * dy) * part, 0.0), 1.0);
                    let (x, y) = (px - nearest * dx, py - nearest * dy);
                    *pixel = more(reach - (x * x + y * y).sqrt(), *pixel);
                }
            }
        }
    }

    /// The pixels in their colours: blue, green, red and how much of it.
    fn dyed(&self, ink: &Ink) -> Vec<u8> {
        let dyes = Dyes::new(ink);
        let mut dyed = vec![0; self.pixels.len() * 4];
        for (y, touched) in self.rows.iter().enumerate().filter(|(_, touched)| !touched.is_empty()) {
            let groups = touched.start / GROUP..touched.end.div_ceil(GROUP);
            let here = y * self.wide + groups.start * GROUP..y * self.wide + groups.end * GROUP;
            let pixels = dyed[here.start * 4..here.end * 4].as_chunks_mut::<{ GROUP * 4 }>().0;
            let covered = self.pixels[here].as_chunks::<GROUP>().0;
            for ((group, covered), pixels) in groups.zip(covered).zip(pixels) {
                if covered.iter().fold(0.0, |most, covered| more(most, *covered)) <= 0.0 {
                    continue;
                }
                let (one, step) = dyes.along((group * GROUP) as f32, y as f32);
                let colours: [u32; GROUP] = std::array::from_fn(|at| {
                    let alpha = less(covered[at], 1.0) * 255.0;
                    let on = at as i32 as f32;
                    // The last bits of a number this large count in ones.
                    let byte = |part: usize| ((one[part] + step[part] * on) * alpha + 8_388_608.0).to_bits() & 255;
                    byte(0) | byte(1) << 8 | byte(2) << 16 | byte(3) << 24
                });
                for (pixel, colour) in pixels.as_chunks_mut().0.iter_mut().zip(colours) {
                    *pixel = colour.to_le_bytes();
                }
            }
        }
        dyed
    }
}

/// The colours along an ink, so close to each other that nobody sees steps, and
/// how far along it is a pixel further to the right, or down.
struct Dyes {
    /// Blue, green, red and how much of it.
    dyes: Vec<[f32; 4]>,
    start: f32,
    right: f32,
    down: f32,
}

impl Dyes {
    const MANY: usize = 256;

    fn new(ink: &Ink) -> Self {
        let mixed = |colour: gdk::RGBA| {
            let alpha = colour.alpha();
            [colour.blue() * alpha, colour.green() * alpha, colour.red() * alpha, alpha]
        };
        let (from, to, colours) = match ink {
            Ink::One(colour) => return Self { dyes: vec![mixed(*colour)], start: 0.0, right: 0.0, down: 0.0 },
            Ink::Through(from, to, colours) => (from, to, colours),
        };
        let mut next = 0;
        let dyes = (0..Self::MANY).map(|at| {
            let along = at as f32 / (Self::MANY - 1) as f32;
            while colours.get(next).is_some_and(|(there, _)| *there < along) {
                next += 1;
            }
            let after = colours.get(next).or(colours.last());
            let before = next.checked_sub(1).and_then(|before| colours.get(before)).or(after);
            let (Some((from, one)), Some((to, other))) = (before, after) else { return [0.0; 4] };
            let part = if to > from { ((along - from) / (to - from)).clamp(0.0, 1.0) } else { 1.0 };
            let (one, other) = (mixed(*one), mixed(*other));
            std::array::from_fn(|at| one[at] + (other[at] - one[at]) * part)
        });
        let dyes = dyes.collect();
        let way = ((to.0 - from.0) as f32, (to.1 - from.1) as f32);
        let long = more(way.0 * way.0 + way.1 * way.1, 1e-6);
        let (right, down) = (way.0 / long, way.1 / long);
        // What counts is the middle of a pixel.
        let start = (0.5 - from.0 as f32) * right + (0.5 - from.1 as f32) * down;
        Self { dyes, start, right, down }
    }

    fn at(&self, along: f32) -> [f32; 4] {
        let along = less(more(along, 0.0), 1.0) * (self.dyes.len() - 1) as f32;
        let before = along as usize;
        let (one, other) = (self.dyes[before], self.dyes[(before + 1).min(self.dyes.len() - 1)]);
        let part = along - before as f32;
        std::array::from_fn(|at| one[at] + (other[at] - one[at]) * part)
    }

    /// What the first pixel of a group gets, and how much more the next one
    /// does. Within so few it's as good as even.
    fn along(&self, x: f32, y: f32) -> ([f32; 4], [f32; 4]) {
        let start = self.start + x * self.right + y * self.down;
        let (one, other) = (self.at(start), self.at(start + (GROUP - 1) as f32 * self.right));
        (one, std::array::from_fn(|at| (other[at] - one[at]) / (GROUP - 1) as f32))
    }
}

/// How fine the screen is that a widget is on, and how far past a whole pixel
/// of it its left edge is: a line that stays looks the same as long as this
/// does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fine {
    scale: f64,
    past: f64,
}

impl Fine {
    pub fn of(widget: &impl IsA<gtk::Widget>) -> Option<Self> {
        let Grid { scale, corner, .. } = Grid::of(widget.as_ref())?;
        // Steps nobody sees.
        let past = ((corner.0 * scale).rem_euclid(1.0) * 16.0).round() / 16.0;
        Some(Self { scale, past: past % 1.0 })
    }
}

/// A line that stays where it is in its widget: it's only painted once.
pub struct Lasting {
    picture: gdk::MemoryTexture,
    area: graphene::Rect,
}

impl Lasting {
    pub fn new(points: Vec<Point>, thick: f64, ink: Ink, Fine { scale, past }: Fine) -> Option<Self> {
        let grid = Grid { scale, corner: (past / scale, 0.0), window: (f64::MAX, f64::MAX) };
        let cell = Cell::new(Strokes { ways: vec![points], thick, ink }, &grid)?;
        Some(Self { picture: cell.painted(), area: grid.place(cell.at, (cell.wide, cell.high)) })
    }

    pub fn show(&self, snapshot: &gtk::Snapshot) {
        snapshot.append_texture(&self.picture, &self.area);
    }
}

/// How many pixels a widget has for one of its own.
pub fn scale_of(widget: &impl IsA<gtk::Widget>) -> f64 {
    widget.native().and_then(|native| native.surface()).map_or(1.0, |surface| surface.scale())
}

/// A picture of something that only turns or goes elsewhere.
pub struct Still {
    picture: gdk::Texture,
    area: graphene::Rect,
}

/// So much finer than the screen it is: then it stays as sharp as if it were
/// painted anew, however it's turned.
const FINER: f64 = 1.5;

impl Still {
    /// Something within `area`, for a widget of that scale.
    pub fn new(
        area: &graphene::Rect,
        scale: f64,
        paint: impl FnOnce(&cairo::Context) -> Result<(), cairo::Error>,
    ) -> Result<Self, cairo::Error> {
        let fine = scale * FINER;
        // Nothing of it at the very edge, or that wouldn't be smooth.
        let area = area.inset_r(-1.0, -1.0);
        let [wide, high] = [area.width(), area.height()].map(|long| (f64::from(long) * fine).ceil());
        let sheet = cairo::ImageSurface::create(cairo::Format::ARgb32, wide as i32, high as i32)?;
        {
            let cairo = cairo::Context::new(&sheet)?;
            cairo.scale(fine, fine);
            cairo.translate(f64::from(-area.x()), f64::from(-area.y()));
            paint(&cairo)?;
        }
        let row = sheet.stride() as usize;
        let sheet = glib::Bytes::from_owned(sheet.take_data().map_err(|_| cairo::Error::SurfaceFinished)?);
        let format = gdk::MemoryFormat::B8g8r8a8Premultiplied;
        let picture = gdk::MemoryTexture::new(wide as i32, high as i32, format, &sheet, row).upcast();
        let area = graphene::Rect::new(area.x(), area.y(), (wide / fine) as f32, (high / fine) as f32);
        Ok(Self { picture, area })
    }

    /// With what was at 0 0 at a point, turned by an angle.
    pub fn show(&self, snapshot: &gtk::Snapshot, at: Point, angle: f64, size: f64) {
        snapshot.save();
        snapshot.translate(&point(at));
        snapshot.rotate(angle.to_degrees() as f32);
        snapshot.scale(size as f32, size as f32);
        snapshot.append_texture(&self.picture, &self.area);
        snapshot.restore();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: gdk::RGBA = gdk::RGBA::RED;
    const GREEN: gdk::RGBA = gdk::RGBA::new(0.0, 1.0, 0.0, 1.0);
    const BLUE: gdk::RGBA = gdk::RGBA::BLUE;

    /// How much each pixel of a cell is covered by a line.
    fn covered(points: &[Point], thick: f64, (wide, high): (usize, usize)) -> Vec<Vec<f32>> {
        let mut cover = Cover::new(wide, high);
        cover.line(points, thick);
        cover.pixels.chunks(wide).map(|row| row.iter().map(|part| part.min(1.0)).collect()).collect()
    }

    fn strokes(points: Vec<Point>, thick: f64) -> Strokes {
        Strokes { ways: vec![points], thick, ink: Ink::One(RED) }
    }

    #[test]
    fn covers_what_a_line_lies_on() {
        // Four pixels thick, on whole pixels and then on halves.
        let whole = covered(&[(10.0, 10.0), (30.0, 10.0)], 4.0, (40, 20));
        let half = covered(&[(10.0, 10.5), (30.0, 10.5)], 4.0, (40, 20));
        for x in 10..30 {
            for y in 0..20 {
                assert_eq!(whole[y][x], if (8..12).contains(&y) { 1.0 } else { 0.0 }, "{x} {y}");
                let part = match y {
                    8 | 12 => 0.5,
                    9..12 => 1.0,
                    _ => 0.0,
                };
                assert_eq!(half[y][x], part, "{x} {y}");
            }
        }
        // With round ends, and nothing further out.
        assert!(whole[10][8] > 0.9 && whole[10][31] > 0.9 && whole[8][8] < 0.5 && whole[11][31] < 0.5);
        assert!(whole.iter().all(|row| row[..7].iter().chain(&row[33..]).all(|part| *part == 0.0)));
    }

    #[test]
    fn a_row_can_have_several_parts() {
        for ways in [[4.0, 60.0, 30.0], [60.0, 4.0, 30.0]] {
            let mut cover = Cover::new(80, 8);
            ways.iter().for_each(|x| cover.line(&[(*x, 4.0), (x + 8.0, 4.0)], 4.0));
            let row = &cover.dyed(&Ink::One(RED))[4 * 80 * 4..][..80 * 4];
            for (x, pixel) in row.as_chunks::<4>().0.iter().enumerate() {
                let filled = pixel[3] == 255;
                let on = |from: usize| (from..from + 8).contains(&x);
                let near = |from: usize| (from - 3..from + 11).contains(&x);
                assert!(filled || !(on(4) || on(30) || on(60)), "{x}");
                assert!(!filled || near(4) || near(30) || near(60), "{x}");
            }
        }
    }

    #[test]
    fn is_as_smooth_as_a_much_finer_one() {
        for (to, thick) in [((90.0, 31.0), 7.5), ((21.3, 88.0), 3.3), ((70.0, 74.0), 5.0), ((14.0, 12.5), 6.0)] {
            let from = (12.7, 11.2);
            let ours = covered(&[from, to], thick, (104, 104));
            let way = (to.0 - from.0, to.1 - from.1);
            let long = way.0 * way.0 + way.1 * way.1;
            let (mut most, mut all) = (0.0f64, (0.0, 0.0));
            for (y, row) in ours.iter().enumerate() {
                for (x, part) in row.iter().enumerate() {
                    let fine = (0..256).filter(|at| {
                        let (px, py) = (
                            x as f64 + (at % 16) as f64 / 16.0 + 1.0 / 32.0 - from.0,
                            y as f64 + (at / 16) as f64 / 16.0 + 1.0 / 32.0 - from.1,
                        );
                        let nearest = ((px * way.0 + py * way.1) / long).clamp(0.0, 1.0);
                        length((px - nearest * way.0, py - nearest * way.1)) <= thick / 2.0
                    });
                    let (ours, truly) = (f64::from(*part), fine.count() as f64 / 256.0);
                    most = most.max((ours - truly).abs());
                    all = (all.0 + ours, all.1 + truly);
                }
            }
            assert!(most < 0.07, "a pixel is off by {most}");
            assert!((all.0 / all.1 - 1.0).abs() < 0.02, "{} instead of {}", all.0, all.1);
        }
    }

    #[test]
    fn a_part_of_an_outline_begins_at_a_side_and_goes_both_ways() {
        let far = |a: Point, b: Point| length((b.0 - a.0, b.1 - a.1));
        let long = |way: &[Point]| way.windows(2).map(|two| far(two[0], two[1])).sum::<f64>();
        // A ring, a tile, and two that are neither.
        for (wide, high, round) in
            [(100.0, 100.0, 50.0), (900.0, 500.0, 16.0), (300.0, 120.0, 60.0), (80.0, 200.0, 5.0)]
        {
            let (middle, all) = ((20.0 + wide / 2.0, 30.0 + high / 2.0), around((20.0, 30.0), (wide, high), round));
            for side in [0.0, 1.0, TAU / 4.0, TAU / 2.0, -TAU / 2.0, -2.0, 4.0] {
                for part in [0.01, 0.3, 0.5, 0.99, 1.0] {
                    let some = part_around(&all, middle, side, part);
                    let what = format!("{part} of {wide}x{high} from {side}");
                    assert!((long(&some) - long(&all) * part).abs() < 0.01, "{what}: {} long", long(&some));
                    assert!(some.iter().all(|point| all.windows(2).any(|two| {
                        (far(two[0], *point) + far(*point, two[1]) - far(two[0], two[1])).abs() < 0.001
                    })));
                    // As much to one side as to the other.
                    let (sin, cos) = side.sin_cos();
                    let met = some.iter().position(|(x, y)| {
                        let (x, y) = (x - middle.0, y - middle.1);
                        (y * cos - x * sin).abs() < 0.001 && x * cos + y * sin > 0.0
                    });
                    let met = met.unwrap_or_else(|| panic!("{what}: it isn't met"));
                    assert!((long(&some[..=met]) - long(&some[met..])).abs() < 0.01, "{what}");
                }
            }
            let whole = part_around(&all, middle, 1.0, 1.0);
            assert!(far(whole[0], whole[whole.len() - 1]) < 0.01);
        }
        assert!(part_around(&[], (0.0, 0.0), 1.0, 0.5).is_empty());
    }

    #[test]
    fn colours_go_over_from_one_point_to_the_other() {
        let mut cover = Cover::new(48, 9);
        cover.line(&[(4.5, 4.5), (44.5, 4.5)], 3.0);
        let row = |ink| -> Vec<[u8; 4]> { cover.dyed(&ink)[4 * 48 * 4..][..48 * 4].as_chunks().0.to_vec() };
        let near = |one: [u8; 4], other: [u8; 4]| {
            assert!(one.iter().zip(other).all(|(one, other)| one.abs_diff(other) <= 2), "{one:?} {other:?}");
        };
        // Blue, green, red and how much of it.
        assert_eq!(row(Ink::One(RED))[20], [0, 0, 255, 255]);
        assert_eq!(row(Ink::One(RED.with_alpha(0.4)))[20], [0, 0, 102, 102]);
        let both = row(Ink::evenly((8.5, 0.0), (39.5, 0.0), &[RED, BLUE]));
        near(both[4], [0, 0, 255, 255]);
        near(both[8], [0, 0, 255, 255]);
        near(both[39], [255, 0, 0, 255]);
        near(both[44], [255, 0, 0, 255]);
        near(both[16], [66, 0, 189, 255]);
        near(both[31], [189, 0, 66, 255]);
        assert_eq!((both[0], both[47]), ([0; 4], [0; 4]));
        // Through a third one, and as little of it as they said.
        let three = row(Ink::evenly((4.5, 0.0), (44.5, 0.0), &[RED, GREEN, BLUE]).with_alpha(0.5));
        near(three[14], [0, 64, 64, 128]);
        near(three[24], [0, 128, 0, 128]);
        near(three[34], [64, 64, 0, 128]);
        // At once, where two are at the same place.
        let sharp = row(Ink::Through((4.5, 0.0), (44.5, 0.0), vec![(0.0, RED), (0.5, RED), (0.5, BLUE), (1.0, BLUE)]));
        near(sharp[15], [0, 0, 255, 255]);
        near(sharp[32], [255, 0, 0, 255]);
        // Down as well as across.
        let slanted = row(Ink::evenly((0.0, 0.5), (8.0, 8.5), &[RED, BLUE]));
        near(slanted[4], [135, 0, 120, 255]);
        near(slanted[7], [183, 0, 72, 255]);
        // At its edge.
        let mut cover = Cover::new(24, 8);
        cover.line(&[(4.0, 3.5), (20.0, 3.5)], 4.0);
        assert_eq!(cover.dyed(&Ink::One(RED))[(24 + 12) * 4..][..4], [0, 0, 128, 128]);
        assert!(matches!(Ink::evenly((0.0, 0.0), (9.0, 0.0), &[RED]), Ink::One(colour) if colour == RED));
    }

    #[test]
    fn cells_lie_on_whole_pixels_of_the_window() {
        let grid = Grid { scale: 1.5, corner: (10.3, 20.9), window: (1500.0, 900.0) };
        let (from, to) = ((100.0, 50.0), (140.2, 61.7));
        let ink = Ink::evenly(from, to, &[RED, BLUE]);
        let cell = Cell::new(Strokes { ink, ..strokes(vec![from, to], 5.0) }, &grid).expect("it's in the window");
        assert_eq!((cell.at.0.fract(), cell.at.1.fract(), cell.wide % GROUP), (0.0, 0.0, 0));
        // All of it has room, and not much more.
        let reach = 7.5 / 2.0 + 0.5;
        for (x, y) in &cell.strokes.ways[0] {
            assert!(*x >= reach && *y >= reach && x + reach <= cell.wide as f64 && y + reach <= cell.high as f64);
        }
        assert!(cell.wide < 80 && cell.high < 30, "{} {}", cell.wide, cell.high);
        // Its colours go with it.
        let Ink::Through(from, to, _) = cell.strokes.ink else { panic!("two colours") };
        assert_eq!(vec![from, to], cell.strokes.ways[0]);
        // The first point is where it was.
        let place = grid.place(cell.at, (cell.wide, cell.high));
        let (x, y) = cell.strokes.ways[0][0];
        assert!((f64::from(place.x()) + x / 1.5 - 100.0).abs() < 0.001);
        assert!((f64::from(place.y()) + y / 1.5 - 50.0).abs() < 0.001);
        assert_eq!(f64::from(place.width()) * 1.5, cell.wide as f64);
    }

    #[test]
    fn only_paints_what_is_in_the_window() {
        let grid = Grid { scale: 1.0, corner: (0.0, 0.0), window: (300.0, 200.0) };
        let paint = |points: Vec<Point>| {
            let cell = Cell::new(strokes(points, 5.0), &grid)?;
            assert!(cell.at.0 >= 0.0 && cell.at.1 >= 0.0);
            assert!(cell.at.0 as usize + cell.wide <= 300 + GROUP && cell.at.1 as usize + cell.high <= 200);
            let mut cover = Cover::new(cell.wide, cell.high);
            cover.line(&cell.strokes.ways[0], cell.strokes.thick);
            Some(cover.dyed(&cell.strokes.ink).iter().any(|byte| *byte > 0))
        };
        // Out at every side, also with some pieces of it only.
        assert_eq!(
            paint(vec![(-900.0, 90.0), (-500.0, -400.0), (50.0, 90.0), (4000.0, 95.0), (4100.0, 900.0)]),
            Some(true)
        );
        assert_eq!(paint(vec![(150.0, -900.0), (150.0, 100.0), (150.0, 7000.0)]), Some(true));
        assert_eq!(paint(vec![(1e9, 1e9), (150.0, 100.0), (-1e9, 1e9)]), Some(true));
        for away in [(-50.0, 50.0), (350.0, 50.0), (50.0, -50.0), (50.0, 250.0)] {
            assert_eq!(paint(vec![away, (away.0 + 1.0, away.1 + 1.0)]), None, "{away:?}");
        }
        assert_eq!(paint(vec![]), None);
        assert_ne!(paint(vec![(f64::NAN, 10.0), (20.0, f64::NAN)]), Some(true));
    }

    #[test]
    fn dashes_are_as_long_as_said() {
        let way = [(0.0, 0.0), (7.0, 0.0), (7.0, 0.0), (30.0, 0.0)];
        let ends = |ways: Vec<Vec<Point>>| -> Vec<(f64, f64)> {
            ways.iter().map(|way| (way[0].0, way[way.len() - 1].0)).collect()
        };
        assert_eq!(ends(dashes(&way, 6.0, 4.0)), [(0.0, 6.0), (10.0, 16.0), (20.0, 26.0)]);
        assert_eq!(ends(dashes(&way, 0.0, 8.0)), [(0.0, 0.0), (8.0, 8.0), (16.0, 16.0), (24.0, 24.0)]);
        // Around a corner they have a bend.
        let bent = dashes(&[(0.0, 0.0), (5.0, 0.0), (5.0, 20.0)], 8.0, 100.0);
        assert_eq!(bent, [vec![(0.0, 0.0), (5.0, 0.0), (5.0, 3.0)]]);
        assert!(dashes(&[], 3.0, 3.0).is_empty());
        // Once around, they come out even.
        for (dash, gap) in [(0.0, 11.0), (4.0, 7.0), (6.0, 95.0)] {
            let circle = around((10.0, 20.0), (80.0, 80.0), 40.0);
            let ways = dashes(&circle, dash, gap);
            let angle = |(x, y): Point| (y - 60.0).atan2(x - 50.0).rem_euclid(TAU);
            let gaps: Vec<_> = (0..ways.len())
                .map(|at| {
                    let (this, next) = (&ways[at], &ways[(at + 1) % ways.len()]);
                    (angle(next[0]) - angle(this[this.len() - 1])).rem_euclid(TAU) * 40.0
                })
                .collect();
            let (least, most) =
                gaps.iter().fold((f64::MAX, 0.0f64), |(least, most), gap| (least.min(*gap), most.max(*gap)));
            assert!(gaps.len() >= 2 && most - least < 0.2 && (gap * 0.8..gap * 1.35).contains(&most), "{gaps:?}");
        }
        // No gap at all would never end.
        assert!(dashes(&way, 0.0, 0.0).len() < 100);
        assert!(dashes(&[(0.0, 0.0), (f64::NAN, 0.0), (9.0, 0.0)], 3.0, 3.0).len() < 100);
    }

    #[test]
    fn goes_once_around() {
        let near = |a: f64, b: f64| assert!((a - b).abs() < 0.001, "{a} and {b}");
        let circle = around((10.0, 20.0), (60.0, 60.0), 30.0);
        circle.iter().for_each(|(x, y)| near(length((x - 40.0, y - 50.0)), 30.0));
        let (first, last) = (circle[0], circle[circle.len() - 1]);
        near(first.0, last.0);
        near(first.1, last.1);
        // Rounder than it can be, or not round at all.
        assert_eq!(around((10.0, 20.0), (60.0, 60.0), 99.0).len(), circle.len());
        let long = |points: &[Point]| {
            points.windows(2).map(|two| length((two[1].0 - two[0].0, two[1].1 - two[0].1))).sum::<f64>()
        };
        near(long(&around((0.0, 0.0), (80.0, 40.0), 0.0)), 240.0);
        assert!((long(&circle) / (60.0 * TAU / 2.0) - 1.0).abs() < 0.002);
        let tile = around((0.0, 0.0), (200.0, 100.0), 10.0);
        assert!((long(&tile) / (600.0 - 80.0 + 10.0 * TAU) - 1.0).abs() < 0.002);
        assert!(tile.iter().all(|(x, y)| (0.0..=200.0).contains(x) && (0.0..=100.0).contains(y)));
        // Whatever has no size yet has no edge.
        for size in [(0.0, 0.0), (-3.0, -3.0), (0.0, 9.0)] {
            assert_eq!(around((10.0, 20.0), size, 30.0), []);
        }
    }

    #[test]
    fn follows_a_curve() {
        let curve = along([(0.0, 0.0), (0.0, 40.0), (100.0, 40.0), (100.0, 0.0)]);
        assert_eq!((curve[0], curve[curve.len() - 1]), ((0.0, 0.0), (100.0, 0.0)));
        assert_eq!(curve[curve.len() / 2], (50.0, 30.0));
        assert!(curve.windows(2).all(|two| length((two[1].0 - two[0].0, two[1].1 - two[0].1)) < 6.0));
    }
}
