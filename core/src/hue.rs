//! Everybody has two colours, one going over into the other: their name, the
//! ring round their picture and their piece of the line that ties everybody
//! together wear them. Where there's a picture, its main colour is among them,
//! at its best on dark grounds whatever the picture is like. Whoever has none,
//! or one without a clear colour, gets those that go with their name. People
//! whom one knows look clearly different while there's room.

use std::collections::HashMap;

use rusqlite::Connection;

use crate::{Client, error::Result};

/// The first colour of each pair, as an angle (in OKLCH): from green over blue,
/// violet, pink and red to orange, each as different from the next as eyes see
/// it. Yellow is only ever a second one, as it's mustard on signs and olive on
/// dark grounds, and nobody wears the yellowish green after it.
const FIRSTS: [f64; 20] = [
    150.0, 165.0, 181.0, 197.0, 211.0, 225.0, 239.0, 252.0, 265.0, 279.0, 292.0, 305.0, 318.0, 331.0, 344.0, 357.0,
    370.0, 382.0, 393.0, 404.0,
];
/// So much further round is the second. They all go the same way, as gold and
/// orange would look like orange and gold.
const FURTHER: f64 = 46.0;

/// How many pairs there are.
pub const HUES: u8 = FIRSTS.len() as u8;

/// How light and how strong each kind looks best on dark grounds: orange as
/// light as yellow would be beige.
const BEST: [[f64; 3]; 17] = [
    [0.0, 0.735, 0.165],
    [22.0, 0.715, 0.165],
    [45.0, 0.755, 0.15],
    [60.0, 0.79, 0.145],
    [78.0, 0.835, 0.15],
    [95.0, 0.885, 0.15],
    [150.0, 0.795, 0.16],
    [165.0, 0.8, 0.138],
    [180.0, 0.81, 0.125],
    [205.0, 0.805, 0.12],
    [230.0, 0.775, 0.12],
    [248.0, 0.74, 0.135],
    [268.0, 0.695, 0.15],
    [285.0, 0.695, 0.155],
    [300.0, 0.72, 0.155],
    [325.0, 0.745, 0.165],
    [360.0, 0.735, 0.165],
];

/// So many steps from each other, two are clearly different.
const ENOUGH: f64 = 4.0;
/// How much it speaks against one that it's a step further from a picture's
/// own colour: as much as being so much nearer to somebody else's.
const ASIDE: f64 = 0.15;

/// Where a device keeps who was given which, and what their picture had then
/// (nothing if it was for their name): "id=hue.hue:hue id=:hue", …
const GIVEN: &str = "colours";
/// … and what the pictures have, each with which one it is; nothing if it has
/// no clear colour: "id=which:hue.hue id=which:".
const SEEN: &str = "picture-colours";
/// How pictures are looked at. With another number here, each is looked at
/// again, and people keep the colours they had until then.
const LOOK: u8 = 4;

/// A colour as eyes see it (OKLCH).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tone {
    /// How light, from 0 to 1, …
    pub light: f64,
    /// … how strong, from grey at 0 to about 0.3, …
    pub strong: f64,
    /// … and of which kind, as an angle.
    pub angle: f64,
}

/// What somebody's colours look like.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colours {
    /// Lines and names go from this one …
    pub first: Tone,
    /// … to this one.
    pub second: Tone,
    /// Under the letters that stand for a picture it's darker, from this one …
    pub upper: Tone,
    /// … to this one.
    pub lower: Tone,
}

/// Those with this number.
pub fn colours(hue: u8) -> Colours {
    let angle = FIRSTS[usize::from(hue % HUES)];
    let (first, second) = (best(angle), best(angle + FURTHER));
    let darker =
        |tone: Tone, light, strong, angle| Tone { light: tone.light * light, strong: tone.strong * strong, angle };
    // Yellow is olive when it's dark: that's brown instead.
    let yellow = (-((second.angle - 92.0) / 18.0).powi(2) / 2.0).exp();
    Colours {
        first,
        second,
        upper: darker(first, 0.7, 0.86, first.angle),
        lower: darker(second, 0.52, 0.78, second.angle - 25.0 * yellow),
    }
}

/// From one colour to another, both included: straight over, so halfway it's a
/// softer mix of both. Round the circle of all kinds it would go through all
/// those between them, like a rainbow. With `lingers` it stays with each of
/// them for a while first, where there's nothing else on a piece of the line.
pub fn way(from: Tone, to: Tone, lingers: bool) -> Vec<Tone> {
    /// An odd number: right in the middle between two opposite ones it could
    /// be of any kind.
    const PIECES: u32 = 11;
    /// At least so much is left there of how strong both are, or it'd be grey.
    const LEAST: f64 = 0.4;
    /// Which part of the way it stays with each.
    const STAYS: f64 = 0.2;
    let flat =
        |Tone { strong, angle, .. }: Tone| (strong * angle.to_radians().cos(), strong * angle.to_radians().sin());
    let (one, other) = (flat(from), flat(to));
    (0..=PIECES)
        .map(|at| {
            let part = f64::from(at) / f64::from(PIECES);
            let part = if lingers {
                let part = ((part - STAYS) / (1.0 - 2.0 * STAYS)).clamp(0.0, 1.0);
                part * part * (3.0 - 2.0 * part)
            } else {
                part
            };
            let between = |from: f64, to: f64| from + (to - from) * part;
            let (across, up) = (between(one.0, other.0), between(one.1, other.1));
            Tone {
                light: between(from.light, to.light),
                strong: across.hypot(up).max(between(from.strong, to.strong) * LEAST),
                angle: up.atan2(across).to_degrees().rem_euclid(360.0),
            }
        })
        .collect()
}

fn best(angle: f64) -> Tone {
    let angle = angle.rem_euclid(360.0);
    let next = BEST.iter().position(|[known, ..]| *known > angle).unwrap_or(BEST.len() - 1);
    let ([from, light, strong], [to, next_light, next_strong]) = (BEST[next - 1], BEST[next]);
    let part = (angle - from) / (to - from);
    Tone { light: light + (next_light - light) * part, strong: strong + (next_strong - strong) * part, angle }
}

/// The pair for a picture's colour. Red, orange and gold are in so many of them
/// that they go to the few warm ones, and a yellowish green, as every lawn has
/// it, gives a real green.
fn with(angle: f64) -> u8 {
    let first = match angle.rem_euclid(360.0) {
        red @ 0.0..45.0 => 360.0 + red * 25.0 / 45.0,
        gold @ 45.0..112.0 => 385.0 + (gold - 45.0) * 19.0 / 67.0,
        112.0..150.0 => 150.0,
        other => other,
    };
    let off = |hue: &usize| (FIRSTS[*hue] - first).abs();
    (0..FIRSTS.len()).min_by(|a, b| off(a).total_cmp(&off(b))).unwrap_or(0) as u8
}

/// How many steps two are from each other.
fn apart(one: u8, other: u8) -> f64 {
    f64::from(one.abs_diff(other))
}

fn degrees(one: f64, other: f64) -> f64 {
    ((one - other + 540.0) % 360.0 - 180.0).abs()
}

/// The pair that goes with a name, the same on all devices.
pub fn hue(name: &str) -> u8 {
    // Both halves have a say: the end of this hash alone changes little from
    // one short name to the next.
    let hash = name.bytes().fold(5381u32, |hash, byte| hash.wrapping_mul(33) ^ u32::from(byte));
    ((hash ^ (hash >> 15)) % u32::from(HUES)) as u8
}

/// The pair for a picture's main colour, and perhaps one for a second, quite
/// different one; or none if it hasn't got a clear one, as in black and white. It's given as the
/// RGBA bytes of a square (premultiplied, where one can see through), and
/// looked at in the circle it's shown in.
pub fn hues_of_picture(rgba: &[u8]) -> Vec<u8> {
    /// This many points across are enough.
    const POINTS: usize = 48;
    /// Weaker than this it's grey, …
    const GREY: f64 = 0.03;
    /// … and stronger than this makes no difference.
    const FULL: f64 = 0.2;
    /// That much a point must have of a colour on average: little, as a small
    /// sign on a white wall is one to go by, too.
    const CLEAR: f64 = 0.0016;
    /// So far from the main one it's another colour, …
    const OTHER: f64 = 42.0;
    /// … and counts if there's at least this part as much of it.
    const PART: f64 = 0.16;

    let side = (rgba.len() / 4).isqrt();
    if side < POINTS || side * side * 4 != rgba.len() {
        return Vec::new();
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
        let Tone { light, strong, angle } = seen_as(red, green, blue);
        let mut weight = (strong.min(FULL) - GREY).max(0.0).powf(1.25);
        // Skin, wood and sand are in nearly every photo, and say little about
        // it, …
        if strong < 0.125 && (30.0..88.0).contains(&angle) {
            weight *= 0.35;
        }
        // … like what's almost black, or blown out.
        weight *= ((light - 0.12) / 0.2).clamp(0.0, 1.0) * ((1.01 - light) / 0.06).clamp(0.0, 1.0);
        points.push((angle, weight));
    }
    let Some((main, clear)) = most(&points).filter(|(_, clear)| *clear >= CLEAR) else { return Vec::new() };
    points.iter_mut().filter(|(angle, _)| degrees(*angle, main) <= OTHER).for_each(|(_, weight)| *weight = 0.0);
    let second = most(&points).filter(|(_, much)| *much >= (clear * PART).max(CLEAR / 2.0));
    let mut hues = vec![with(main)];
    hues.extend(second.map(|(angle, _)| with(angle)).filter(|hue| *hue != hues[0]));
    hues
}

/// The angle that there's most of around it among points with an angle and a
/// weight each, and how much a point has of that on average.
fn most(points: &[(f64, f64)]) -> Option<(f64, f64)> {
    /// They're counted in so many bins …
    const BINS: usize = 72;
    const BIN: f64 = 360.0 / BINS as f64;
    /// … to find the one with most of it up to this far around.
    const AROUND: f64 = 25.0;

    let mut bins = [0.0; BINS];
    for (angle, weight) in points {
        let (bin, part) = ((angle / BIN) as usize, (angle / BIN).fract());
        bins[bin % BINS] += weight * (1.0 - part);
        bins[(bin + 1) % BINS] += weight * part;
    }
    let near = |bin: usize| -> f64 {
        (0..=18).map(|at| bins[(bin + BINS + at - 9) % BINS] * (-((at as f64 - 9.0) / 3.0).powi(2) / 2.0).exp()).sum()
    };
    let most = (0..BINS).max_by(|a, b| near(*a).total_cmp(&near(*b)))? as f64 * BIN;
    let off = |angle: f64| (angle - most + 540.0) % 360.0 - 180.0;
    let (mut all, mut turned) = (0.0, 0.0);
    for (angle, weight) in points.iter().filter(|(angle, _)| off(*angle).abs() < AROUND) {
        all += weight;
        turned += weight * off(*angle);
    }
    (all > 0.0).then(|| ((most + turned / all).rem_euclid(360.0), all / points.len() as f64))
}

/// A colour as screens have it, from 0 to 1 each, the way eyes see it.
fn seen_as(red: f64, green: f64, blue: f64) -> Tone {
    let linear = |part: f64| if part <= 0.040_45 { part / 12.92 } else { ((part + 0.055) / 1.055).powf(2.4) };
    let (red, green, blue) = (linear(red), linear(green), linear(blue));
    let long = (0.412_221_470_8 * red + 0.536_332_536_3 * green + 0.051_445_992_9 * blue).cbrt();
    let middle = (0.211_903_498_2 * red + 0.680_699_545_1 * green + 0.107_396_956_6 * blue).cbrt();
    let short = (0.088_302_461_9 * red + 0.281_718_837_6 * green + 0.629_978_700_5 * blue).cbrt();
    let a = 1.977_998_495_1 * long - 2.428_592_205 * middle + 0.450_593_709_9 * short;
    let b = 0.025_904_037_1 * long + 0.782_771_766_2 * middle - 0.808_675_766 * short;
    Tone {
        light: 0.210_454_255_3 * long + 0.793_617_785 * middle - 0.004_072_046_8 * short,
        strong: a.hypot(b),
        angle: b.atan2(a).to_degrees().rem_euclid(360.0),
    }
}

/// Who has which.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hues {
    /// By name.
    pub of: HashMap<String, u8>,
    /// Whose picture hasn't been looked at yet, by id: `look_at_picture`, and
    /// ask again. Until then they keep the one they had.
    pub unseen: Vec<String>,
}

impl Client {
    /// The colours of you and these people, by name, and of those of the groups
    /// that have one of their own. Both are given as names by id. Whoever was
    /// given one keeps it while their picture stays the same.
    pub fn hues(&self, people: HashMap<String, String>, groups: HashMap<String, String>) -> Result<Hues> {
        let seen = read(&self.kept(SEEN)?.unwrap_or_default());
        let pictures = pictures(&self.db())?;
        let of_picture = |id: &str| match pictures.get(id) {
            None => Some(Vec::new()),
            Some(which) => seen.get(id).filter(|(seen, _)| Some(seen) == which.as_ref()).map(|(_, hues)| hues.clone()),
        };
        let person = |(id, name): (String, String)| Person { picture: of_picture(&id), id, name };
        let me = self.account().user_id;
        let mut others: Vec<Person> = people.into_iter().filter(|(id, _)| *id != me).map(person).collect();
        // The same order on all devices.
        others.sort_by(|a, b| a.id.cmp(&b.id));
        let all: Vec<Person> = [person((me, self.username()))].into_iter().chain(others).collect();

        let asked = all.iter().map(|person| &person.id).chain(groups.keys());
        let is_here = |id: &&String| pictures.get(*id).is_some_and(Option::is_some);
        let mut unseen: Vec<String> = asked.filter(is_here).filter(|id| of_picture(id).is_none()).cloned().collect();
        unseen.sort();
        let mut given = read(&self.kept(GIVEN)?.unwrap_or_default());
        // Only once all pictures have been looked at: whoever has none goes by
        // what's left.
        if give_out(&all, &mut given) && unseen.is_empty() {
            self.keep(GIVEN, &written(&given))?;
        }
        let groups = groups.into_iter().filter_map(|(id, name)| Some((name, *of_picture(&id)?.first()?)));
        let people = all.into_iter().filter_map(|person| Some((person.name, *given.get(&person.id)?.1.first()?)));
        Ok(Hues { of: groups.chain(people).collect(), unseen })
    }

    /// `rgba` is what somebody's (or a group's) picture is made of, as
    /// `hues_of_picture` takes it: from now on they wear its colour. Empty if it
    /// can't be read.
    pub fn look_at_picture(&self, id: &str, rgba: &[u8]) -> Result<()> {
        let pictures = pictures(&self.db())?;
        let Some(Some(which)) = pictures.get(id) else { return Ok(()) };
        let mut seen = read(&self.kept(SEEN)?.unwrap_or_default());
        seen.retain(|id, _| pictures.contains_key(id));
        seen.insert(id.to_owned(), (which.clone(), hues_of_picture(rgba)));
        self.keep(SEEN, &written(&seen))
    }

    /// Which ones this device has given out, for another one of yours.
    pub(crate) fn colours_given(&self) -> Result<String> {
        Ok(self.kept(GIVEN)?.unwrap_or_default())
    }

    /// Those of another device of yours: if it has given out more of them, as
    /// when this one is new, people get the same ones here.
    pub(crate) fn take_colours(&self, theirs: &str) -> Result<()> {
        match taken_over(&self.colours_given()?, theirs) {
            Some(all) => self.keep(GIVEN, &all),
            None => Ok(()),
        }
    }
}

/// Whose pictures there are, by id, and which ones: from when, how long, and
/// how they're looked at. None while it's still to come. A new one's time comes
/// first, and the last one stays until it's here itself.
fn pictures(connection: &Connection) -> Result<HashMap<String, Option<String>>> {
    let mut query = connection.prepare(
        "SELECT user_id, changed_at || '.' || length(image) || '/' || ?1 FROM pictures WHERE blob_id IS NOT NULL",
    )?;
    let rows = query.query_map([LOOK], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// What's kept about people: a word, and colours, by id.
type Kept = HashMap<String, (String, Vec<u8>)>;

fn read(kept: &str) -> Kept {
    let one = |pair: &str| {
        let (id, (word, hues)) = pair.split_once('=').and_then(|(id, rest)| Some((id, rest.split_once(':')?)))?;
        let hues = hues.split_terminator('.').map(|hue| hue.parse().ok().filter(|hue| *hue < HUES));
        Some((id.to_owned(), (word.to_owned(), hues.collect::<Option<_>>()?)))
    };
    kept.split_whitespace().filter_map(one).collect()
}

fn written(kept: &Kept) -> String {
    let all: Vec<String> = kept.iter().map(|(id, (word, hues))| format!("{id}={word}:{}", listed(hues))).collect();
    all.join(" ")
}

fn listed(hues: &[u8]) -> String {
    hues.iter().map(u8::to_string).collect::<Vec<_>>().join(".")
}

/// What this device has given out together with what another one has, if those
/// are more.
fn taken_over(ours: &str, theirs: &str) -> Option<String> {
    let (mut ours, theirs) = (read(ours), read(theirs));
    (theirs.len() > ours.len()).then(|| {
        ours.extend(theirs);
        written(&ours)
    })
}

/// Somebody who's to have a colour.
struct Person {
    id: String,
    name: String,
    /// What their picture has: nothing if there's none, or none that's clear,
    /// and `None` while that isn't known.
    picture: Option<Vec<u8>>,
}

impl Person {
    /// Whether they keep the one they were given: unless they've changed their
    /// picture.
    fn is_content(&self, given: &Kept) -> bool {
        given.get(&self.id).is_some_and(|(had, hues)| {
            hues.len() == 1 && self.picture.as_ref().is_none_or(|picture| listed(picture) == *had)
        })
    }

    /// The best pair for them among people who have these: far from those, and
    /// near to what their picture has.
    fn best(&self, taken: &[u8]) -> u8 {
        // And how much speaks against each.
        let mut choice: Vec<(u8, f64)> = if let Some([own, others @ ..]) = self.picture.as_deref() {
            // What else the picture has is as good as one not far from its own.
            let aside = |hue| if others.contains(&hue) { 3.0 } else { apart(*own, hue) };
            (0..HUES).map(|hue| (hue, aside(hue) * ASIDE)).collect()
        } else {
            (0..HUES).map(|step| ((hue(&self.name) + step * 7) % HUES, 0.0)).collect()
        };
        choice.sort_by(|(_, one), (_, other)| one.total_cmp(other));
        let good =
            |(hue, against): (u8, f64)| taken.iter().map(|other| apart(*other, hue)).fold(ENOUGH, f64::min) - against;
        choice
            .into_iter()
            .reduce(|best, next| if good(next) > good(best) { next } else { best })
            .map_or(0, |best| best.0)
    }
}

/// Gives one to whoever is new or has a new picture; all others keep theirs.
/// The first of these people is you. Returns whether anybody got one.
fn give_out(people: &[Person], given: &mut Kept) -> bool {
    let Some((you, others)) = people.split_first() else { return false };
    let give = |person: &Person, hue: u8, given: &mut Kept| {
        let had = listed(person.picture.as_deref().unwrap_or_default());
        given.insert(person.id.clone(), (had, vec![hue]));
    };
    let mut changed = false;
    if !you.is_content(given) {
        // Yours is always your picture's own, and whoever has nearly the same
        // makes room.
        let yours = you.best(&[]);
        given.retain(|_, (_, hues)| hues.iter().all(|hue| apart(*hue, yours) >= ENOUGH));
        give(you, yours, given);
        changed = true;
    }
    let (content, mut new): (Vec<&Person>, Vec<&Person>) = others.iter().partition(|person| person.is_content(given));
    let mut taken: Vec<u8> =
        content.iter().chain([&you]).filter_map(|person| given.get(&person.id)?.1.first().copied()).collect();
    // Those with a picture first, as they have less to choose from.
    new.sort_by_key(|person| person.picture.as_ref().is_none_or(Vec::is_empty));
    for person in new {
        let hue = person.best(&taken);
        taken.push(hue);
        give(person, hue, given);
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORANGE: u8 = 18;
    const GREEN: u8 = 1;
    const BLUE: u8 = 7;

    fn person(name: &str, picture: &[u8]) -> Person {
        Person { id: format!("id of {name}"), name: name.to_owned(), picture: Some(picture.to_vec()) }
    }

    /// Theirs, in this order.
    fn hues(people: &[Person], given: &mut Kept) -> Vec<u8> {
        give_out(people, given);
        people.iter().map(|person| given[&person.id].1[0]).collect()
    }

    /// How many steps those two are from each other that look most alike.
    fn nearest(hues: &[u8]) -> f64 {
        let pairs = hues.iter().enumerate().flat_map(|(at, one)| hues[..at].iter().map(|other| apart(*one, *other)));
        pairs.fold(f64::from(HUES), f64::min)
    }

    #[test]
    fn friends_have_different_colours() {
        let names = ["ada", "ben", "cleo", "dan", "eve", "finn", "gus", "hana", "ivo"];
        let mut people: Vec<_> = names.iter().map(|name| person(name, &[])).collect();
        let mut given = Kept::new();
        let old = hues(&people, &mut given);
        assert!(nearest(&old[..4]) >= ENOUGH && nearest(&old) >= 2.0, "{old:?}");
        assert!(!give_out(&people, &mut given), "nobody is new");
        // Somebody else comes, and all the others stay as they are.
        people.push(person("jo", &[ORANGE]));
        assert_eq!(hues(&people, &mut given)[..9], old);
        // And nobody is left with one that no longer exists.
        let mut given = read("idofada=:3 idofben=:200");
        people.truncate(2);
        people.iter_mut().for_each(|person| person.id.retain(|letter| letter != ' '));
        assert_eq!(hues(&people, &mut given)[0], 3);
    }

    #[test]
    fn pictures_that_look_alike_give_different_colours() {
        let mut people: Vec<_> = ["you", "ada", "ben"].map(|name| person(name, &[ORANGE])).into();
        people.push(person("dan", &[ORANGE, BLUE]));
        people.push(person("eve", &[]));
        let mut given = Kept::new();
        let all = hues(&people, &mut given);
        assert!(nearest(&all) >= 3.0, "{all:?}");
        assert_eq!((all[0], all[3]), (ORANGE, BLUE), "your own, and the other one that a picture has");
        assert!(apart(all[1], ORANGE) <= ENOUGH, "near to what the picture has: {all:?}");
        // Whoever comes, and whatever somebody else changes to, they keep them.
        people.insert(1, person("abe", &[GREEN]));
        people[2].picture = Some(vec![GREEN]);
        let later = hues(&people, &mut given);
        assert_eq!((later[0], &later[3..]), (all[0], &all[2..]));
        assert!(apart(later[1], GREEN) <= 3.0 && nearest(&later) >= 3.0, "{later:?}");
        // While a new picture is on its way, too.
        people[2].picture = None;
        assert_eq!(hues(&people, &mut given), later);
    }

    #[test]
    fn you_wear_your_own_pictures_colour() {
        let mut people = vec![person("you", &[GREEN]), person("ada", &[BLUE]), person("ben", &[ORANGE])];
        let mut given = Kept::new();
        assert_eq!(hues(&people, &mut given), [GREEN, BLUE, ORANGE]);
        people[0].picture = Some(vec![BLUE, GREEN]);
        let now = hues(&people, &mut given);
        assert_eq!((now[0], now[2]), (BLUE, ORANGE));
        assert!(apart(now[1], BLUE) == ENOUGH && nearest(&now) >= ENOUGH, "{now:?}");
    }

    #[test]
    fn nobody_moves_for_nothing() {
        // When there are that many, what their picture has is better than being
        // a little further from the next one.
        let mut people: Vec<_> = (0..HUES).map(|hue| person(&hue.to_string(), &[hue])).collect();
        let mut given = people
            .iter()
            .map(|person| {
                (person.id.clone(), (listed(person.picture.as_ref().unwrap()), person.picture.clone().unwrap()))
            })
            .collect();
        people.push(person("ada", &[BLUE]));
        assert_eq!(hues(&people, &mut given).last(), Some(&BLUE));
    }

    #[test]
    fn a_name_has_the_same_colour_everywhere() {
        // They mustn't change any more: other devices may have an older version.
        for (name, expected) in [("", 1), ("alice", 18), ("bob", 0), ("noa", 11), ("Late shift", 17), ("Zoë", 15)] {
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
    fn a_picture_gives_its_main_colours() {
        let plain = |colour: [u8; 3]| square(move |_, _| colour);
        // Red, orange, skin, teal, blue as screens have it, violet, crimson.
        let clear =
            [[255, 0, 0], [250, 130, 20], [205, 130, 90], [0, 160, 150], [0, 0, 255], [150, 70, 230], [250, 0, 60]];
        for colour in clear {
            let hues = hues_of_picture(&plain(colour));
            let [red, green, blue] = colour.map(|part| f64::from(part) / 255.0);
            let from_first = (seen_as(red, green, blue).angle - FIRSTS[usize::from(hues[0])]).rem_euclid(360.0);
            assert!(hues.len() == 1 && (from_first < FURTHER || from_first > 352.0), "{colour:?}: {hues:?}");
        }
        for green in [[0, 255, 0], [90, 140, 60], [150, 190, 40]] {
            assert_eq!(hues_of_picture(&plain(green)), [0], "{green:?}");
        }
        // Black, white, and a grey with a touch of blue have none.
        for colour in [[0, 0, 0], [255, 255, 255], [120, 122, 128]] {
            assert!(hues_of_picture(&plain(colour)).is_empty(), "{colour:?}");
        }
        // A small blue sign on white has one, if it's not tiny.
        let sign = |across: usize| {
            hues_of_picture(&square(move |x, y| {
                if x.abs_diff(128).max(y.abs_diff(128)) < across / 2 { [40, 130, 220] } else { [255; 3] }
            }))
        };
        assert_eq!((sign(80), sign(12)), (vec![BLUE], vec![]));
        // A face in front of a lawn has the lawn's, although it takes more room.
        let round = |x: usize, y: usize| (x as f64 - 128.0).hypot(y as f64 - 128.0);
        let lawn = square(|x, y| if round(x, y) < 90.0 { [205, 160, 130] } else { [90, 140, 60] });
        assert_eq!(hues_of_picture(&lawn)[0], 0);
        // Red with some blue has both, and with a little of it only the red.
        let flag = |blue| hues_of_picture(&square(move |x, _| if x < blue { [40, 130, 220] } else { [210, 40, 40] }));
        assert_eq!((&flag(110)[1..], flag(20).len()), (&[BLUE][..], 1));
        // What's outside of the circle isn't seen.
        let corners = square(|x, y| if round(x, y) > 132.0 { [255, 0, 0] } else { [90, 90, 90] });
        assert!(hues_of_picture(&corners).is_empty());
        // Whatever comes instead of a square is no picture.
        assert!(hues_of_picture(&[]).is_empty() && hues_of_picture(&[200; 4099]).is_empty());
    }

    #[test]
    fn no_colour_is_mustard() {
        for hue in 0..HUES {
            let Colours { first, second, upper, lower } = colours(hue);
            for tone in [first, second] {
                assert!(tone.light >= 0.69 && (0.11..0.17).contains(&tone.strong), "{tone:?}");
            }
            assert!(!(45.0..149.0).contains(&first.angle), "gold is only a second one: {first:?}");
            assert!(!(91.0..149.0).contains(&second.angle), "nobody's is a yellowish green: {second:?}");
            assert!((degrees(first.angle, second.angle) - FURTHER).abs() < 0.001, "{first:?} {second:?}");
            // White letters can be read on these.
            assert!(upper.light < 0.58 && lower.light < 0.46 && !(70.0..149.0).contains(&lower.angle), "{lower:?}");
        }
    }

    #[test]
    fn every_pair_is_as_different_from_the_next() {
        let place = |tone: Tone| {
            let (sin, cos) = tone.angle.to_radians().sin_cos();
            [tone.light, tone.strong * cos, tone.strong * sin]
        };
        let differ = |one: Tone, other: Tone| {
            place(one).iter().zip(place(other)).map(|(one, other)| (one - other).powi(2)).sum::<f64>().sqrt()
        };
        for hue in 1..HUES {
            let (one, other) = (colours(hue - 1), colours(hue));
            let both = (differ(one.first, other.first) + differ(one.second, other.second)) / 2.0;
            assert!((0.033..0.045).contains(&both), "{hue}: {both}");
        }
    }

    /// Where it is among all those that are as light: the further apart two
    /// are, the more different they look.
    fn spot(tone: Tone) -> (f64, f64) {
        let (sin, cos) = tone.angle.to_radians().sin_cos();
        (tone.strong * cos, tone.strong * sin)
    }

    #[test]
    fn between_two_colours_it_is_a_mix_of_both() {
        let all: Vec<Colours> = (0..HUES).map(colours).collect();
        for (from, to) in all.iter().flat_map(|one| all.iter().map(|other| (one.second, other.first))) {
            for lingers in [false, true] {
                let way = way(from, to, lingers);
                let (one, other) = (spot(from), spot(to));
                for (tone, end) in [(way[0], from), (way[way.len() - 1], to)] {
                    assert!(
                        degrees(tone.angle, end.angle) < 0.001 && (tone.light - end.light).abs() < 0.001,
                        "{way:?}"
                    );
                    assert!((tone.strong - end.strong).abs() < 0.001, "{way:?}");
                }
                for tone in &way {
                    // Never grey, and no colour stands out that neither of them has.
                    assert!(tone.strong > 0.04, "{way:?}");
                    let (x, y) = spot(*tone);
                    let (along, up) = (other.0 - one.0, other.1 - one.1);
                    let part = ((x - one.0) * along + (y - one.1) * up) / (along * along + up * up).max(1e-9);
                    let off = (one.0 + along * part.clamp(0.0, 1.0) - x).hypot(one.1 + up * part.clamp(0.0, 1.0) - y);
                    assert!(off < 0.07, "{off} in {way:?}");
                }
            }
        }
    }

    #[test]
    fn it_can_stay_with_each_of_them_for_a_while() {
        let (from, to) = (colours(3).second, colours(12).first);
        let (evenly, lingers) = (way(from, to, false), way(from, to, true));
        let off = |one: Tone, other: Tone| (spot(one).0 - spot(other).0).hypot(spot(one).1 - spot(other).1);
        assert!(off(lingers[2], from) < 1e-9 && off(lingers[9], to) < 1e-9 && off(lingers[3], from) > 0.001);
        assert!(off(evenly[1], from) > 0.01 && off(evenly[10], to) > 0.01);
        // Over, it's there as quickly as it left.
        assert!((off(lingers[4], from) - off(lingers[7], to)).abs() < 0.02);
    }

    #[test]
    fn what_was_kept_comes_back() {
        // Together with what older versions wrote.
        let all = read("a=17.900/3:12.19 b=18.70/3: c=nothing d=19.5/3:200 e=:4 f=5 nonsense");
        let expected = [("a", "17.900/3", vec![12, 19]), ("b", "18.70/3", vec![]), ("e", "", vec![4])];
        assert_eq!(all, expected.map(|(id, word, hues)| (id.to_owned(), (word.to_owned(), hues))).into());
        assert_eq!(read(&written(&all)), all);
    }

    #[test]
    fn a_device_takes_over_what_one_that_knows_more_has_given_out() {
        let taken = |ours| taken_over(ours, "a=:1 b=:2 c=:3").map(|all| read(&all));
        assert_eq!(taken(""), Some(read("a=:1 b=:2 c=:3")));
        assert_eq!(taken("a=:7 d=:4"), Some(read("a=:1 b=:2 c=:3 d=:4")), "whom only this one knows stays");
        assert_eq!(taken("a=:7 d=:4 e=:5"), None, "it knows as many itself");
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
        assert_eq!(change("INSERT INTO pictures VALUES ('ada', 5, 'one', NULL)"), Some(None), "it's still to come");
        let first = change("UPDATE pictures SET image = x'010203'").unwrap();
        assert!(first.is_some());
        // Announced, but what's here is still the old one.
        let between = change("UPDATE pictures SET changed_at = 6, blob_id = 'two'").unwrap();
        let second = change("UPDATE pictures SET image = x'01020304'").unwrap();
        assert!(second.is_some() && second != between && second != first);
        assert_eq!(change("UPDATE pictures SET blob_id = NULL, image = NULL"), None);
    }
}
