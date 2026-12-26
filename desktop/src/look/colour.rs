//! The colours. They're given as eyes see them (OKLCH): how light, how strong
//! and of which kind, so everybody's stands out as much as anybody else's.

use std::{cell::RefCell, collections::HashMap};

use gtk::gdk;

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
        }
    }
}

/// Somebody's colour: their name, their piece of the line and whatever else
/// is theirs wear it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hue(u8);

/// Red, orange, gold, green, teal, cyan, blue, violet and pink.
const ANGLES: [f64; 9] = [18.0, 52.0, 88.0, 126.0, 172.0, 212.0, 246.0, 300.0, 345.0];

impl Hue {
    pub const COUNT: usize = ANGLES.len();

    pub fn all() -> impl Iterator<Item = Self> {
        (0..Self::COUNT as u8).map(Self)
    }

    /// The one that goes with a name, the same on all devices.
    fn of(name: &str) -> Self {
        // Both halves have a say: the end of this hash alone changes little
        // from one short name to the next.
        let hash = name.bytes().fold(5381u32, |hash, byte| hash.wrapping_mul(33) ^ u32::from(byte));
        Self(((hash ^ (hash >> 15)) % ANGLES.len() as u32) as u8)
    }

    fn angle(self) -> f64 {
        ANGLES[usize::from(self.0)]
    }

    /// The class for a widget that is somebody's: all in it can say
    /// `var(--c)` and so on.
    pub fn class(self) -> &'static str {
        const CLASSES: [&str; ANGLES.len()] =
            ["hue-0", "hue-1", "hue-2", "hue-3", "hue-4", "hue-5", "hue-6", "hue-7", "hue-8"];
        CLASSES[usize::from(self.0)]
    }

    /// The colour itself, for lines and names.
    pub fn line(self) -> gdk::RGBA {
        oklch(0.8, 0.095, self.angle())
    }

    /// Under letters in that colour.
    pub fn ground(self) -> gdk::RGBA {
        oklch(0.36, 0.046, self.angle())
    }

    /// The names of its shades in the stylesheet, and what they are: itself,
    /// words on it, and three dark grounds with a touch of it.
    pub fn shades(self) -> [(&'static str, gdk::RGBA); 6] {
        let angle = self.angle();
        [
            ("c", self.line()),
            ("on", oklch(0.215, 0.035, angle)),
            ("t1", oklch(0.238, 0.02, angle)),
            ("t2", oklch(0.3, 0.034, angle)),
            ("t3", self.ground()),
            // Smaller words on one of those.
            ("soft", oklch(0.82, 0.027, angle)),
        ]
    }
}

thread_local! {
    /// Who has which, by name: letter pictures and names only know that.
    static KNOWN: RefCell<HashMap<String, Hue>> = RefCell::default();
}

/// The colour of whoever has this name, be it a person or a group.
pub fn hue_of(name: &str) -> Hue {
    KNOWN.with_borrow(|known| known.get(name).copied()).unwrap_or_else(|| Hue::of(name))
}

/// These people know each other, so no two of them should have the same,
/// while there are enough. `kept` has what was given out before, by user id;
/// it changes only where somebody is new. Returns whether it did.
pub fn give_out(people: &[(String, String)], kept: &mut HashMap<String, u8>) -> bool {
    let before = kept.len();
    let mut uses = [0u32; ANGLES.len()];
    for (id, _) in people {
        if let Some(hue) = kept.get(id).filter(|hue| usize::from(**hue) < ANGLES.len()) {
            uses[usize::from(*hue)] += 1;
        }
    }
    for (id, name) in people {
        if kept.get(id).is_some_and(|hue| usize::from(*hue) < ANGLES.len()) {
            continue;
        }
        // Their name's, or else the next one that fewest have.
        let first = usize::from(Hue::of(name).0);
        let fewest = uses.iter().min().copied().unwrap_or(0);
        let hue = (0..ANGLES.len()).map(|step| (first + step * 4) % ANGLES.len()).find(|hue| uses[*hue] == fewest);
        let hue = hue.unwrap_or(first);
        uses[hue] += 1;
        kept.insert(id.clone(), hue as u8);
    }
    KNOWN.with_borrow_mut(|known| {
        *known = people.iter().filter_map(|(id, name)| Some((name.clone(), Hue(*kept.get(id)?)))).collect();
    });
    kept.len() != before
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
        assert_eq!(hex(Shade::Ground.rgba()), "#16181d");
        assert_eq!(hex(Shade::Ink.rgba()), "#f3ead9");
    }

    #[test]
    fn friends_have_different_colours() {
        let person = |name: &str| (format!("id of {name}"), name.to_owned());
        let names = ["ada", "ben", "cleo", "dan", "eve", "finn", "gus", "hana", "ivo"];
        let people: Vec<_> = names.iter().map(|name| person(name)).collect();
        let mut kept = HashMap::new();
        assert!(give_out(&people, &mut kept));
        let mut hues: Vec<_> = kept.values().copied().collect();
        hues.sort_unstable();
        assert_eq!(hues, [0, 1, 2, 3, 4, 5, 6, 7, 8]);
        // Somebody else comes, and all the others stay as they are.
        let old = kept.clone();
        let more: Vec<_> = [person("jo")].into_iter().chain(people).collect();
        assert!(give_out(&more, &mut kept));
        assert!(old.iter().all(|(id, hue)| kept[id] == *hue));
        assert_eq!(hue_of("jo"), Hue(kept["id of jo"]));
        assert!(!give_out(&more, &mut kept));
        // And nobody is lost with one that no longer exists.
        kept.insert("id of ada".into(), 200);
        give_out(&more, &mut kept);
        assert!(kept["id of ada"] < 9);
    }
}
