//! Everybody has a colour: their name, the ring round their picture and their
//! piece of the line that ties everybody together wear it. It's their picture's
//! main colour, toned so that it works on dark grounds whatever it is. Whoever
//! has no picture, or one without a clear colour, gets one of a few for names.

use std::collections::HashMap;

use rusqlite::Connection;

use crate::{Client, error::Result};

/// The colours for names come first (as angles, in OKLCH): red, orange, indigo,
/// green, teal, cyan, blue, violet and pink. …
const NAMES: [f64; 9] = [18.0, 52.0, 273.0, 148.0, 178.0, 212.0, 246.0, 300.0, 345.0];
/// … Then come the pictures', in so many steps around the circle, …
const STEPS: usize = 24;
const STEP: f64 = 360.0 / STEPS as f64;
/// … each as strong as in calm pictures, in most, and in vivid ones.
const STRENGTHS: [f64; 3] = [0.72, 1.0, 1.12];

/// How many colours there are.
pub const HUES: u8 = (NAMES.len() + STEPS * STRENGTHS.len()) as u8;

/// Where a device keeps who was given which: "id=hue id=hue", …
const GIVEN: &str = "colours";
/// … and what the pictures have, each with which one it is; no hue if it has no
/// clear one: "id=which:hue id=which:".
const SEEN: &str = "picture-colours";
/// How pictures are looked at. With another number here, each is looked at
/// again, and keeps the colour it had until then.
const LOOK: u8 = 2;

/// What a colour looks like, as eyes see it (OKLCH).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tone {
    /// Lines and names: how light, from 0 to 1, how strong, from grey at 0 to
    /// about 0.3, and of which kind, as an angle.
    pub light: f64,
    pub strong: f64,
    pub angle: f64,
    /// Dark grounds with a touch of it: of which kind they are, …
    pub ground: f64,
    /// … and how much of a touch, 1 being usual.
    pub touch: f64,
}

/// The one with this number.
pub fn tone(hue: u8) -> Tone {
    let hue = usize::from(hue % HUES);
    let (angle, strength) = match hue.checked_sub(NAMES.len()) {
        Some(hue) => (greener((hue / STRENGTHS.len()) as f64 * STEP), STRENGTHS[hue % STRENGTHS.len()]),
        None => (NAMES[hue], 1.0),
    };
    // Yellow is only yellow when it's light: darker it's mustard, and olive
    // when it's darkest. So it's lighter, on a warm brown.
    let yellow = |width: f64| (-((angle - 97.0) / width).powi(2) / 2.0).exp();
    Tone {
        light: 0.8 + 0.075 * yellow(17.0),
        strong: (0.095 + 0.012 * yellow(17.0)) * strength,
        angle,
        ground: angle - 24.0 * yellow(15.0),
        touch: (1.0 - 0.25 * yellow(17.0)) * strength.min(1.05),
    }
}

/// Nobody wears the yellowish green between yellow (105) and green: a picture
/// that has it, as every lawn does, gives a real green, and those that follow
/// make room for it.
fn greener(angle: f64) -> f64 {
    const LEAST: f64 = 141.0;
    const NEXT: f64 = 165.0;
    let part = (NEXT - angle) / (NEXT - 105.0 - STEP);
    if (0.0..=1.0).contains(&part) { NEXT - part * (NEXT - LEAST) } else { angle }
}

/// The one that goes with a name, the same on all devices.
pub fn hue(name: &str) -> u8 {
    // Both halves have a say: the end of this hash alone changes little from
    // one short name to the next.
    let hash = name.bytes().fold(5381u32, |hash, byte| hash.wrapping_mul(33) ^ u32::from(byte));
    ((hash ^ (hash >> 15)) % NAMES.len() as u32) as u8
}

/// The main colour of a picture, or none if it hasn't got a clear one, as in
/// black and white. It's given as the RGBA bytes of a square (premultiplied,
/// where one can see through), and looked at in the circle it's shown in.
pub fn hue_of_picture(rgba: &[u8]) -> Option<u8> {
    /// This many points across are enough, …
    const POINTS: usize = 48;
    /// … and their colours are counted by angle, in so many bins …
    const BINS: usize = 72;
    const BIN: f64 = 360.0 / BINS as f64;
    /// … to find the one with most of it up to this far around.
    const AROUND: f64 = 25.0;
    /// Weaker than this it's grey, …
    const GREY: f64 = 0.03;
    /// … and stronger than this makes no difference.
    const FULL: f64 = 0.23;
    /// That much a point must have of it on average: little, as fair hair in
    /// front of a white wall is a colour to go by, too.
    const CLEAR: f64 = 0.0035;

    let side = (rgba.len() / 4).isqrt();
    if side < POINTS || side * side * 4 != rgba.len() {
        return None;
    }
    let mut points = Vec::with_capacity(POINTS * POINTS);
    let edge = |point: usize| point * side / POINTS;
    for (row, column) in (0..POINTS).flat_map(|row| (0..POINTS).map(move |column| (row, column))) {
        let middle = |at: usize| at as f64 + 0.5 - POINTS as f64 / 2.0;
        if middle(row).hypot(middle(column)) >= POINTS as f64 / 2.0 {
            continue;
        }
        let mut sums = [0u32; 4];
        for y in edge(row)..edge(row + 1) {
            let line = &rgba[(y * side + edge(column)) * 4..(y * side + edge(column + 1)) * 4];
            for pixel in line.as_chunks::<4>().0 {
                sums.iter_mut().zip(pixel).for_each(|(sum, part)| *sum += u32::from(*part));
            }
        }
        let many = f64::from(((edge(row + 1) - edge(row)) * (edge(column + 1) - edge(column))) as u32);
        let [red, green, blue, _] = sums.map(|sum| f64::from(sum) / many / 255.0);
        let (strong, angle) = strong_and_angle(red, green, blue);
        let mut weight = (strong.min(FULL) - GREY).max(0.0);
        // Skin and wood are in nearly every photo, and say little about it.
        if strong < 0.1 && (35.0..85.0).contains(&angle) {
            weight *= 0.6;
        }
        points.push((angle, strong, weight));
    }
    let mut bins = [0.0; BINS];
    for (angle, _, weight) in &points {
        let (bin, part) = ((angle / BIN) as usize, (angle / BIN).fract());
        bins[bin % BINS] += weight * (1.0 - part);
        bins[(bin + 1) % BINS] += weight * part;
    }
    let near = |bin: usize| -> f64 {
        (0..=18).map(|at| bins[(bin + BINS + at - 9) % BINS] * (-((at as f64 - 9.0) / 3.0).powi(2) / 2.0).exp()).sum()
    };
    let most = (0..BINS).max_by(|a, b| near(*a).total_cmp(&near(*b)))? as f64 * BIN;
    let apart = |angle: f64| (angle - most + 540.0) % 360.0 - 180.0;
    let (mut all, mut turned, mut strong) = (0.0, 0.0, 0.0);
    for (angle, strength, weight) in points.iter().filter(|(angle, ..)| apart(*angle).abs() < AROUND) {
        all += weight;
        turned += weight * apart(*angle);
        strong += weight * strength;
    }
    if all / (points.len() as f64) < CLEAR {
        return None;
    }
    let step = ((most + turned / all) / STEP).round() as usize % STEPS;
    let strength = match strong / all {
        ..0.07 => 0,
        ..0.105 => 1,
        _ => 2,
    };
    Some((NAMES.len() + step * STRENGTHS.len() + strength) as u8)
}

/// Of a colour as screens have it, from 0 to 1 each.
fn strong_and_angle(red: f64, green: f64, blue: f64) -> (f64, f64) {
    let linear = |part: f64| if part <= 0.040_45 { part / 12.92 } else { ((part + 0.055) / 1.055).powf(2.4) };
    let (red, green, blue) = (linear(red), linear(green), linear(blue));
    let long = (0.412_221_470_8 * red + 0.536_332_536_3 * green + 0.051_445_992_9 * blue).cbrt();
    let middle = (0.211_903_498_2 * red + 0.680_699_545_1 * green + 0.107_396_956_6 * blue).cbrt();
    let short = (0.088_302_461_9 * red + 0.281_718_837_6 * green + 0.629_978_700_5 * blue).cbrt();
    let a = 1.977_998_495_1 * long - 2.428_592_205 * middle + 0.450_593_709_9 * short;
    let b = 0.025_904_037_1 * long + 0.782_771_766_2 * middle - 0.808_675_766 * short;
    (a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.0))
}

/// Who has which.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hues {
    /// By name.
    pub of: HashMap<String, u8>,
    /// Whose picture hasn't been looked at yet, by id: `look_at_picture`, and
    /// ask again. Until then they have one for their name.
    pub unseen: Vec<String>,
}

impl Client {
    /// The colours of you and these people, by name, and of those of the groups
    /// that have one of their own. Both are given as names by id. The people
    /// know each other: nobody without a picture has one that somebody else
    /// has, while there are enough; and whoever was given one keeps it.
    pub fn hues(&self, people: HashMap<String, String>, groups: HashMap<String, String>) -> Result<Hues> {
        let given = self.kept(GIVEN)?.unwrap_or_default();
        let mut given: HashMap<String, u8> =
            pairs(&given).filter_map(|(id, hue)| Some((id.to_owned(), hue.parse().ok()?))).collect();
        let me = self.account().user_id;
        // The same order each time, whoever wrote last.
        let mut others: Vec<(String, String)> = people.into_iter().filter(|(id, _)| *id != me).collect();
        others.sort();
        let all: Vec<_> = [(me, self.username())].into_iter().chain(others).collect();

        let kept = self.kept(SEEN)?.unwrap_or_default();
        let seen = seen(&kept);
        let (mut worn, mut unseen) = (HashMap::new(), Vec::new());
        let mut pictures: Vec<_> = pictures(&self.db())?.into_iter().collect();
        pictures.sort();
        for (id, which) in pictures {
            if !groups.contains_key(&id) && !all.iter().any(|(person, _)| *person == id) {
                continue;
            }
            let last = seen.get(id.as_str());
            // Until a new one has been looked at, the last one's stays.
            if let Some((_, Some(hue))) = last {
                worn.insert(id.clone(), *hue);
            }
            if last.is_none_or(|(looked_at, _)| *looked_at != which) {
                unseen.push(id);
            }
        }
        if give_out(&all, &worn, &mut given) {
            let given: Vec<String> = given.iter().map(|(id, hue)| format!("{id}={hue}")).collect();
            self.keep(GIVEN, &given.join(" "))?;
        }
        let groups = groups.into_iter().filter_map(|(id, name)| Some((name, *worn.get(&id)?)));
        let people = all.into_iter().filter_map(|(id, name)| Some((name, *worn.get(&id).or_else(|| given.get(&id))?)));
        Ok(Hues { of: groups.chain(people).collect(), unseen })
    }

    /// `rgba` is what somebody's (or a group's) picture is made of, as
    /// `hue_of_picture` takes it: from now on they wear its colour. Empty if it
    /// can't be read.
    pub fn look_at_picture(&self, id: &str, rgba: &[u8]) -> Result<()> {
        let pictures = pictures(&self.db())?;
        let Some(which) = pictures.get(id) else { return Ok(()) };
        let kept = self.kept(SEEN)?.unwrap_or_default();
        let mut seen = seen(&kept);
        seen.retain(|id, _| pictures.contains_key(*id));
        seen.insert(id, (which, hue_of_picture(rgba)));
        let seen: Vec<String> = seen
            .iter()
            .map(|(id, (which, hue))| format!("{id}={which}:{}", hue.map(|hue| hue.to_string()).unwrap_or_default()))
            .collect();
        self.keep(SEEN, &seen.join(" "))
    }
}

/// Whose pictures are here, by id, and which ones: from when, how long, and
/// how they're looked at. A new one's time comes first, and the last one stays
/// until it's here itself.
fn pictures(connection: &Connection) -> Result<HashMap<String, String>> {
    let mut query = connection.prepare(
        "SELECT user_id, changed_at || '.' || length(image) || '/' || ?1 FROM pictures
         WHERE blob_id IS NOT NULL AND image IS NOT NULL",
    )?;
    let rows = query.query_map([LOOK], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn pairs(kept: &str) -> impl Iterator<Item = (&str, &str)> {
    kept.split_whitespace().filter_map(|pair| pair.rsplit_once('='))
}

/// What's kept about pictures: which one each is, and its colour.
fn seen(kept: &str) -> HashMap<&str, (&str, Option<u8>)> {
    pairs(kept)
        .filter_map(|(id, seen)| {
            let (which, hue) = seen.split_once(':')?;
            Some((id, (which, hue.parse().ok().filter(|hue| *hue < HUES))))
        })
        .collect()
}

/// `worn` are the colours of pictures, and `given` those given out before, by
/// user id. Those change only where somebody without a picture's is new.
/// Returns whether they did.
fn give_out(people: &[(String, String)], worn: &HashMap<String, u8>, given: &mut HashMap<String, u8>) -> bool {
    let mut uses = [0u32; NAMES.len()];
    for (id, _) in people {
        let hue = worn.get(id).or_else(|| given.get(id)).map(|hue| tone(*hue).angle);
        let apart = |a: f64, b: f64| ((a - b + 540.0) % 360.0 - 180.0).abs();
        let nearest =
            hue.and_then(|hue| (0..NAMES.len()).min_by(|a, b| apart(NAMES[*a], hue).total_cmp(&apart(NAMES[*b], hue))));
        if let Some(nearest) = nearest {
            uses[nearest] += 1;
        }
    }
    let mut changed = false;
    for (id, name) in people {
        let has_one = given.get(id).is_some_and(|hue| usize::from(*hue) < NAMES.len());
        if has_one || worn.contains_key(id) {
            continue;
        }
        // Their name's, or else the next one that fewest have.
        let first = usize::from(hue(name));
        let fewest = uses.iter().min().copied().unwrap_or(0);
        let hue = (0..uses.len()).map(|step| (first + step * 4) % uses.len()).find(|hue| uses[*hue] == fewest);
        let hue = hue.unwrap_or(first);
        uses[hue] += 1;
        given.insert(id.clone(), hue as u8);
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(name: &str) -> (String, String) {
        (format!("id of {name}"), name.to_owned())
    }

    #[test]
    fn friends_have_different_colours() {
        let names = ["ada", "ben", "cleo", "dan", "eve", "finn", "gus", "hana", "ivo"];
        let people: Vec<_> = names.iter().map(|name| person(name)).collect();
        let (nobody, mut given) = (HashMap::new(), HashMap::new());
        assert!(give_out(&people, &nobody, &mut given));
        let mut hues: Vec<_> = given.values().copied().collect();
        hues.sort_unstable();
        assert_eq!(hues, [0, 1, 2, 3, 4, 5, 6, 7, 8]);
        // Somebody else comes, and all the others stay as they are.
        let old = given.clone();
        let more: Vec<_> = [person("jo")].into_iter().chain(people).collect();
        assert!(give_out(&more, &nobody, &mut given));
        assert!(old.iter().all(|(id, hue)| given[id] == *hue));
        assert!(!give_out(&more, &nobody, &mut given));
        // And nobody is left with one that no longer exists.
        given.insert("id of ada".into(), 200);
        assert!(give_out(&more, &nobody, &mut given));
        assert!(usize::from(given["id of ada"]) < NAMES.len());
    }

    #[test]
    fn nobody_gets_the_colour_of_somebodys_picture() {
        let blue = |x: usize, _| if x < 128 { [30, 110, 220] } else { [240, 240, 240] };
        let worn = HashMap::from([("id of ada".to_owned(), hue_of_picture(&square(blue)).unwrap())]);
        let names = ["ada", "ben", "cleo", "dan", "eve", "finn", "gus", "hana", "ivo"];
        let people: Vec<_> = names.iter().map(|name| person(name)).collect();
        let mut given = HashMap::new();
        give_out(&people, &worn, &mut given);
        assert!(!given.contains_key("id of ada"), "she wears her picture's");
        assert!(given.values().all(|hue| *hue != 6), "{given:?}");
    }

    #[test]
    fn a_name_has_the_same_colour_everywhere() {
        // They mustn't change: other devices may have an older version.
        for (name, expected) in [("", 8), ("alice", 5), ("bob", 0), ("noa", 6), ("Late shift", 6), ("Zoë", 1)] {
            assert_eq!(hue(name), expected, "{name}");
        }
    }

    /// A picture, 256 pixels across.
    fn square(colour: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
        (0..256usize)
            .flat_map(|y| (0..256).map(move |x| (x, y)))
            .flat_map(|(x, y)| {
                let [red, green, blue] = colour(x, y);
                [red, green, blue, 255]
            })
            .collect()
    }

    #[test]
    fn a_picture_gives_its_main_colour() {
        let looks = |picture: &[u8]| hue_of_picture(picture).map(tone).map(|tone| (tone.angle, tone.strong));
        let plain = |colour: [u8; 3]| square(move |_, _| colour);
        // Red as screens have it is at 29 degrees, green at 142 and blue at 264.
        for (colour, angle) in [([255, 0, 0], 30.0), ([0, 255, 0], 149.0), ([0, 0, 255], 270.0), ([250, 0, 60], 15.0)] {
            assert_eq!(looks(&plain(colour)).map(|(angle, _)| angle), Some(angle), "{colour:?}");
        }
        // Black, white, and a grey with a touch of blue have none.
        for colour in [[0, 0, 0], [255, 255, 255], [120, 122, 128]] {
            assert_eq!(hue_of_picture(&plain(colour)), None, "{colour:?}");
        }
        // A small blue sign on white has one, if it's not tiny.
        let sign = |across: usize| {
            square(
                move |x, y| if x.abs_diff(128).max(y.abs_diff(128)) < across / 2 { [30, 110, 220] } else { [255; 3] },
            )
        };
        assert_eq!(looks(&sign(80)).map(|(angle, _)| angle), Some(255.0));
        assert_eq!(hue_of_picture(&sign(20)), None);
        // A face in front of a lawn has the lawn's, although it takes more room.
        let lawn =
            square(
                |x, y| if (x as f64 - 128.0).hypot(y as f64 - 128.0) < 90.0 { [205, 160, 130] } else { [90, 140, 60] },
            );
        assert_eq!(looks(&lawn).map(|(angle, _)| angle), Some(149.0));
        // Fair hair in front of a white wall is enough, and calm.
        let fair = square(|x, _| if x < 128 { [222, 200, 172] } else { [240, 239, 237] });
        assert_eq!(looks(&fair).map(|(angle, strong)| (angle, strong < 0.075)), Some((75.0, true)));
        // What's outside of the circle isn't seen.
        let corners =
            square(|x, y| if (x as f64 - 128.0).hypot(y as f64 - 128.0) > 132.0 { [255, 0, 0] } else { [90, 90, 90] });
        assert_eq!(hue_of_picture(&corners), None);
        // Calm pictures have calm colours, and vivid ones none that glare.
        let strong = |colour| looks(&plain(colour)).unwrap().1;
        assert!(strong([200, 180, 150]) < 0.075, "{}", strong([200, 180, 150]));
        assert!(strong([255, 0, 0]) < 0.11, "{}", strong([255, 0, 0]));
        // Whatever comes instead of a square is no picture.
        assert_eq!(hue_of_picture(&[]), None);
        assert_eq!(hue_of_picture(&[200; 4099]), None);
    }

    #[test]
    fn no_colour_is_mustard() {
        for hue in 0..HUES {
            let tone = tone(hue);
            let yellow = (75.0..115.0).contains(&tone.angle);
            assert!(!yellow || usize::from(hue) >= NAMES.len(), "only pictures have yellow");
            assert!(!yellow || (tone.light > 0.83 && tone.ground < 95.0 && tone.touch < 0.95), "{tone:?}");
            assert!(tone.light >= 0.8 && tone.strong > 0.06 && tone.strong < 0.125, "{tone:?}");
            assert!(!(106.0..140.0).contains(&tone.angle), "nobody's is a yellowish green: {tone:?}");
        }
    }

    #[test]
    fn what_was_seen_comes_back() {
        let all = seen("a=17.900:12 b=18.70: c=nothing d=19.5:200 nonsense");
        assert_eq!(all, HashMap::from([("a", ("17.900", Some(12))), ("b", ("18.70", None)), ("d", ("19.5", None))]));
    }

    #[test]
    fn a_new_picture_is_another_one_once_its_here() {
        let connection = Connection::open_in_memory().unwrap();
        let change = |what: &str| {
            connection.execute_batch(what).unwrap();
            pictures(&connection).unwrap().remove("ada")
        };
        let table = "CREATE TABLE pictures (user_id TEXT, changed_at INTEGER, blob_id TEXT, image BLOB);";
        assert_eq!(change(table), None);
        assert_eq!(change("INSERT INTO pictures VALUES ('ada', 5, 'one', NULL)"), None, "it's still to come");
        let first = change("UPDATE pictures SET image = x'010203'");
        assert!(first.is_some());
        // Announced, but what's here is still the old one.
        let between = change("UPDATE pictures SET changed_at = 6, blob_id = 'two'");
        let second = change("UPDATE pictures SET image = x'01020304'");
        assert!(second.is_some() && second != between && second != first);
        assert_eq!(change("UPDATE pictures SET blob_id = NULL, image = NULL"), None);
    }
}
