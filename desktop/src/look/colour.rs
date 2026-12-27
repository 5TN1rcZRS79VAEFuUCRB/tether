//! The colours. They're given as eyes see them (OKLCH): how light, how strong
//! and of which kind, so everybody's stands out as much as anybody else's.

use std::{cell::RefCell, collections::HashMap, sync::LazyLock};

use gtk::gdk;
use tether_core::Tone;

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

/// Somebody's colour: their name, their piece of the line and whatever else
/// is theirs wear it. The core knows what each looks like.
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

    /// The colour itself, for lines and names.
    pub fn line(self) -> gdk::RGBA {
        let Tone { light, strong, angle, .. } = tether_core::tone(self.0);
        oklch(light, strong, angle)
    }

    /// Under letters in that colour.
    pub fn ground(self) -> gdk::RGBA {
        self.touch(0.36, 0.046)
    }

    /// A touch of it, on something this light.
    fn touch(self, light: f64, strong: f64) -> gdk::RGBA {
        let Tone { ground, touch, .. } = tether_core::tone(self.0);
        oklch(light, strong * touch, ground)
    }

    /// The names of its shades in the stylesheet, and what they are: itself,
    /// words on it, and three dark grounds with a touch of it.
    pub fn shades(self) -> [(&'static str, gdk::RGBA); 6] {
        [
            ("c", self.line()),
            ("on", self.touch(0.215, 0.035)),
            ("t1", self.touch(0.238, 0.02)),
            ("t2", self.touch(0.3, 0.034)),
            ("t3", self.ground()),
            // Smaller words on one of those.
            ("soft", self.touch(0.82, 0.027)),
        ]
    }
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
        // Somebody's orange: oklch(0.80226 0.09536 52).
        assert_eq!(hex(Hue(1).line()), "#f0ad85");
    }

    #[test]
    fn people_keep_the_colours_they_were_given() {
        assert_eq!(hue_of("noa"), Hue(tether_core::hue("noa")));
        know([("noa".to_owned(), 3), ("teo".to_owned(), 200)].into());
        assert_eq!(hue_of("noa"), Hue(3));
        // One that doesn't exist (yet).
        assert_eq!(hue_of("teo"), Hue(tether_core::hue("teo")));
        assert_eq!(Hue(12).class(), "hue-12");
        assert_eq!(Hue::all().last().map(Hue::class), Some("hue-80"));
    }
}
