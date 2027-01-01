//! The colours. They're given as eyes see them (OKLCH): how light, how strong
//! and of which kind, so everybody's stands out as much as anybody else's.

use std::{cell::RefCell, collections::HashMap, sync::LazyLock};

use gtk::{gdk, pango};
use tether_core::{Colours, Tone};

use super::line::{Point, mix};

/// `light` goes from 0 to 1, `strong` from grey at 0 to about 0.3, and `hue`
/// is an angle.
fn oklch(light: f64, strong: f64, hue: f64) -> gdk::RGBA {
    let (sin, cos) = hue.to_radians().sin_cos();
    let (a, b) = (strong * cos, strong * sin);
    let long = (light + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
    let middle = (light - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
    let short = (light - 0.089_484_177_5 * a - 1.291_485_548 * b).powi(3);
    let part = |linear: f64| {
        let linear = linear.clamp(0.0, 1.0);
        (if linear <= 0.003_130_8 { 12.92 * linear } else { 1.055 * linear.powf(1.0 / 2.4) - 0.055 }) as f32
    };
    gdk::RGBA::new(
        part(4.076_741_662_1 * long - 3.307_711_591_3 * middle + 0.230_969_929_2 * short),
        part(-1.268_438_004_6 * long + 2.609_757_401_1 * middle - 0.341_319_396_5 * short),
        part(-0.004_196_086_3 * long - 0.703_418_614_7 * middle + 1.707_614_701 * short),
        1.0,
    )
}

/// What isn't anybody's: grounds, from the darkest up, and inks.
#[derive(Debug, Clone, Copy)]
pub enum Shade {
    /// Under the list of chats.
    Side,
    /// Under what's open.
    Ground,
    /// What lies on that: fields, cards.
    Up,
    /// What lies on those: menus, buttons.
    Higher,
    /// The same under the pointer.
    Highest,
    Ink,
    /// Words that matter less.
    Dim,
    /// And those that matter least.
    Faint,
    /// Thin lines between things.
    Rule,
    /// What went wrong, or can't be undone.
    Bad,
    /// Leaving, and hanging up.
    Leave,
    /// Switches that are on.
    On,
    /// What's worth a look.
    Warned,
    /// Behind what explains a button, and behind short messages.
    Paper,
    /// Words on that.
    Print,
    /// What leads out of Tether, whoever wrote it.
    Link,
}

impl Shade {
    pub fn rgba(self) -> gdk::RGBA {
        match self {
            Self::Side => oklch(0.176, 0.007, 275.0),
            Self::Ground => oklch(0.207, 0.01, 273.0),
            Self::Up => oklch(0.249, 0.013, 275.0),
            Self::Higher => oklch(0.294, 0.017, 277.0),
            Self::Highest => oklch(0.346, 0.02, 275.0),
            Self::Ink => oklch(0.94, 0.024, 84.0),
            Self::Dim => oklch(0.765, 0.014, 84.0),
            Self::Faint => oklch(0.66, 0.012, 84.0),
            Self::Rule => oklch(0.28, 0.014, 275.0),
            Self::Bad => oklch(0.7, 0.13, 22.0),
            Self::Leave => oklch(0.62, 0.15, 24.0),
            Self::On => oklch(0.62, 0.1, 165.0),
            Self::Warned => oklch(0.84, 0.1, 88.0),
            Self::Paper => oklch(0.94, 0.012, 75.0),
            Self::Print => oklch(0.22, 0.015, 275.0),
            Self::Link => oklch(0.76, 0.11, 250.0),
        }
    }
}

/// Somebody's two colours: their name, the ring round their picture and their
/// piece of the line go from one to the other. What's small or there to be
/// clicked only wears the first. The core knows what each looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hue(u8);

impl Hue {
    pub fn all() -> impl Iterator<Item = Self> {
        (0..tether_core::HUES).map(Self)
    }

    /// The class for a widget that is somebody's: all in it can say
    /// `var(--c)` and so on.
    pub fn class(self) -> &'static str {
        static CLASSES: LazyLock<Vec<String>> =
            LazyLock::new(|| Hue::all().map(|hue| format!("{}{}", Hue::CLASS, hue.0)).collect());
        &CLASSES[usize::from(self.0)]
    }

    /// What those classes begin with.
    pub const CLASS: &str = "hue-";

    /// The first of them.
    pub fn line(self) -> gdk::RGBA {
        self.at(0.0)
    }

    /// What's between them: 0 is the first, and 1 the second.
    pub fn at(self, part: f64) -> gdk::RGBA {
        seen(self.tone(part.clamp(0.0, 1.0)))
    }

    /// From one to the other.
    pub fn both(self) -> [gdk::RGBA; 3] {
        BOTH.map(|part| self.at(part))
    }

    fn tone(self, part: f64) -> Tone {
        let Colours { first, second, .. } = tether_core::colours(self.0);
        Tone {
            light: mix(first.light, second.light, part),
            strong: mix(first.strong, second.strong, part),
            angle: first.angle + turn(first, second) * part,
        }
    }

    /// The same for names beside pictures, where they're lighter.
    fn paler(self, part: f64) -> gdk::RGBA {
        let Tone { strong, angle, .. } = self.tone(part);
        oklch(0.87, strong * 0.8, angle)
    }

    /// Under the letters that stand for a picture, from the upper left to the
    /// lower right, and those.
    pub fn face(self) -> ([gdk::RGBA; 2], gdk::RGBA) {
        let Colours { upper, lower, .. } = tether_core::colours(self.0);
        ([upper, lower].map(seen), self.touch(0.965, 0.03))
    }

    /// Under something else in the first of them.
    pub fn ground(self) -> gdk::RGBA {
        self.touch(0.365, 0.073)
    }

    /// Under what's on top of a chat with them.
    pub fn top(self) -> gdk::RGBA {
        self.touch(0.243, 0.036)
    }

    /// A touch of the first, on something this light.
    fn touch(self, light: f64, strong: f64) -> gdk::RGBA {
        oklch(light, strong, tether_core::colours(self.0).first.angle)
    }

    /// The names of its shades in the stylesheet, and what they are: the first
    /// of both, words on it, and three dark grounds with a touch of it.
    pub fn shades(self) -> [(&'static str, gdk::RGBA); 10] {
        let ([upper, lower], letters) = self.face();
        [
            ("c", self.line()),
            ("on", self.touch(0.215, 0.045)),
            ("t1", self.top()),
            ("t2", self.touch(0.305, 0.057)),
            ("t3", self.ground()),
            // Smaller words on one of those.
            ("soft", self.touch(0.82, 0.035)),
            // Letters instead of a picture, and what's under them.
            ("upper", upper),
            ("lower", lower),
            ("letters", letters),
            // Signs after a name that's beside a picture.
            ("after", self.paler(1.0)),
        ]
    }
}

/// So far from one to the other of somebody's colours a gradient says them.
const BOTH: [f64; 3] = [0.0, 0.5, 1.0];

fn seen(Tone { light, strong, angle }: Tone) -> gdk::RGBA {
    oklch(light, strong, angle)
}

/// How far it is from the kind of one to that of the other, and which way:
/// 180 degrees at most.
fn turn(one: Tone, other: Tone) -> f64 {
    (other.angle - one.angle + 540.0).rem_euclid(360.0) - 180.0
}

/// So far between somebody's colours.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot(pub Hue, pub f64);

impl Spot {
    fn tone(self) -> Tone {
        self.0.tone(self.1.clamp(0.0, 1.0))
    }

    /// How different two are, in degrees round the circle of all kinds.
    pub fn apart(self, other: Self) -> f64 {
        turn(self.tone(), other.tone()).abs()
    }
}

/// From somebody's colours to somebody else's, straight over; with `lingers` it
/// stays with each of them for a while.
pub fn way(from: Spot, to: Spot, lingers: bool) -> Vec<gdk::RGBA> {
    tether_core::way(from.tone(), to.tone(), lingers).into_iter().map(seen).collect()
}

/// That part of the way from one colour to the other.
pub fn between(one: gdk::RGBA, other: gdk::RGBA, part: f64) -> gdk::RGBA {
    let mixed = |one: f32, other: f32| mix(f64::from(one), f64::from(other), part) as f32;
    gdk::RGBA::new(
        mixed(one.red(), other.red()),
        mixed(one.green(), other.green()),
        mixed(one.blue(), other.blue()),
        mixed(one.alpha(), other.alpha()),
    )
}

/// From the middle of something that size to where the second colour of whoever
/// it is is reached: to the right, and a little down.
pub fn tilt((wide, high): Point) -> Point {
    (wide * 0.45, high * 0.215)
}

/// Which part of the way from their first to their second colour is there,
/// seen from the middle of something that size.
pub fn part_at((x, y): Point, size: Point) -> f64 {
    let (right, down) = tilt(size);
    let far = (right * right + down * down).max(f64::MIN_POSITIVE);
    (0.5 + (x * right + y * down) / far / 2.0).clamp(0.0, 1.0)
}

/// What somebody's ring is like right under it.
pub fn under(hue: Hue) -> gdk::RGBA {
    hue.at(part_at((0.0, 0.5), (1.0, 1.0)))
}

/// These words go from one of somebody's colours to the other; `beside` a
/// picture they're lighter.
pub fn dye(label: &gtk::Label, hue: Hue, beside: bool) {
    let words = label.text();
    let count = words.chars().count() as f64;
    let all = pango::AttrList::new();
    for (at, (start, letter)) in words.char_indices().enumerate() {
        let part = (at as f64 + 0.5) / count;
        let colour = if beside { hue.paler(part) } else { hue.at(part) };
        let [red, green, blue] =
            [colour.red(), colour.green(), colour.blue()].map(|part| (part * f32::from(u16::MAX)).round() as u16);
        let mut dyed = pango::AttrColor::new_foreground(red, green, blue);
        dyed.set_start_index(start as u32);
        dyed.set_end_index((start + letter.len_utf8()) as u32);
        all.insert(dyed);
    }
    label.set_attributes(Some(&all));
}

thread_local! {
    /// Who has which, by name: letter pictures and names only know that.
    static KNOWN: RefCell<HashMap<String, Hue>> = RefCell::default();
}

/// The colour of whoever has this name, be it a person or a group.
pub fn hue_of(name: &str) -> Hue {
    KNOWN.with_borrow(|known| known.get(name).copied()).unwrap_or_else(|| Hue(tether_core::hue(name)))
}

/// Who has which, by name: from now on `hue_of` goes by that.
pub fn know(hues: HashMap<String, u8>) {
    let hues = hues.into_iter().filter(|(_, hue)| *hue < tether_core::HUES);
    KNOWN.set(hues.map(|(name, hue)| (name, Hue(hue))).collect());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(colour: gdk::RGBA) -> String {
        let part = |part: f32| (part * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", part(colour.red()), part(colour.green()), part(colour.blue()))
    }

    #[test]
    fn colours_are_what_browsers_make_of_them() {
        assert_eq!(hex(oklch(1.0, 0.0, 0.0)), "#ffffff");
        assert_eq!(hex(oklch(0.0, 0.0, 0.0)), "#000000");
        // Pure red is oklch(0.62796 0.25768 29.234).
        assert_eq!(hex(oklch(0.627_96, 0.257_68, 29.234)), "#ff0000");
        assert_eq!(hex(Shade::Ground.rgba()), "#16171c");
        assert_eq!(hex(Shade::Ink.rgba()), "#f3eada");
        assert_eq!(hex(Shade::Link.rgba()), "#79b6f4");
        // Somebody's green: oklch(0.8 0.138 165).
        assert_eq!(hex(Hue(1).line()), "#54d9a7");
    }

    #[test]
    fn a_ring_goes_from_one_colour_to_the_other() {
        let size = (80.0, 80.0);
        let (right, down) = tilt(size);
        assert!((part_at((right, down), size) - 1.0).abs() < 1e-9);
        assert!(part_at((-right, -down), size) < 1e-9);
        assert_eq!(part_at((0.0, 0.0), size), 0.5);
        // The same on every ring, however large it is.
        assert!((part_at((0.0, 40.0), size) - part_at((0.0, 9.0), (18.0, 18.0))).abs() < 1e-9);
        let [first, middle, second] = Hue(3).both();
        assert_eq!((first, middle, second), (Hue(3).line(), Hue(3).at(0.5), Hue(3).at(1.0)));
        assert_ne!(first, second);
    }

    #[test]
    fn the_way_to_somebody_begins_and_ends_in_what_they_wear() {
        for (one, other) in Hue::all().flat_map(|one| Hue::all().map(move |other| (one, other))) {
            for lingers in [false, true] {
                let way = way(Spot(one, 0.7), Spot(other, 0.2), lingers);
                let ends = [way[0], way[way.len() - 1]].map(hex);
                assert_eq!(ends, [one.at(0.7), other.at(0.2)].map(hex), "{one:?} {other:?}");
            }
        }
        // Somebody's second is 46 degrees from their first.
        assert!(Hue::all().all(|hue| (Spot(hue, 0.0).apart(Spot(hue, 1.0)) - 46.0).abs() < 1e-6));
    }

    #[test]
    fn people_keep_the_colours_they_were_given() {
        assert_eq!(hue_of("noa"), Hue(tether_core::hue("noa")));
        know([("noa".to_owned(), 3), ("teo".to_owned(), 200)].into());
        assert_eq!(hue_of("noa"), Hue(3));
        // One that doesn't exist (yet).
        assert_eq!(hue_of("teo"), Hue(tether_core::hue("teo")));
        assert_eq!(Hue(12).class(), "hue-12");
        assert_eq!(Hue::all().last().map(Hue::class), Some("hue-19"));
    }
}
