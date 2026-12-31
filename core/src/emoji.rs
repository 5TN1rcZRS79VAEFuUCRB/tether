//! Emoji by name: what `:smi` could be while it's written, and `:fire:` once
//! it is. The names people know from other chat apps come first, then
//! whatever else an emoji has to do with. All of them, too, in the order and
//! the groups that emoji lists have them in.
//!
//! Those that people made themselves are in own.rs.

use std::{ops::Range, sync::OnceLock};

/// The usual ones, the most used first, each with its names.
const USUAL: &str = include_str!("../data/emoji-usual.txt");
/// Every one there is: see design/emoji/make.mjs, which writes it.
const ALL: &str = include_str!("../data/emoji.txt");

/// The mark for a picture, where the same character is a sign as well.
const PICTURE: char = '\u{FE0F}';
const JOINER: char = '\u{200D}';
/// From the lightest to the darkest.
const TONES: std::ops::RangeInclusive<char> = '\u{1F3FB}'..='\u{1F3FF}';

/// An emoji there is.
#[derive(Debug, Default)]
pub struct Emoji {
    pub text: &'static str,
    /// Which part of a list it's in (see [`GROUPS`]).
    pub group: u8,
    /// The version of Unicode's emoji it came with. Devices that are older
    /// than that only have a box for it.
    pub since: f32,
    /// It comes in skin tones (see [`toned`]).
    pub tones: bool,
    /// The first is the one that's shown.
    pub names: Vec<&'static str>,
    /// What else it has to do with.
    words: Vec<&'static str>,
    /// Its place among the usual ones, and how many of its names are the
    /// usual ones.
    usual: Option<usize>,
    known: usize,
}

impl Emoji {
    /// The name to show.
    pub fn name(&self) -> &'static str {
        self.names[0]
    }

    /// What most people call it.
    fn usually(&self) -> &[&'static str] {
        &self.names[..self.known]
    }
}

/// What the parts of a list are called, by the numbers they have.
pub const GROUPS: [(u8, &str); 9] = [
    (0, "Smileys & Emotion"),
    (1, "People & Body"),
    (3, "Animals & Nature"),
    (4, "Food & Drink"),
    (5, "Travel & Places"),
    (6, "Activities"),
    (7, "Objects"),
    (8, "Symbols"),
    (9, "Flags"),
];

/// To compare them: with or without the mark for a picture it's the same one.
fn bare(text: &str) -> String {
    text.chars().filter(|letter| *letter != PICTURE).collect()
}

/// All there are.
pub fn all() -> &'static [Emoji] {
    static GATHERED: OnceLock<Vec<Emoji>> = OnceLock::new();
    GATHERED.get_or_init(|| {
        let mut all: Vec<Emoji> = ALL.lines().filter_map(read).collect();
        let places: std::collections::HashMap<String, usize> =
            all.iter().enumerate().map(|(at, emoji)| (bare(emoji.text), at)).collect();
        for (place, line) in USUAL.lines().enumerate() {
            let mut words = line.split(' ');
            let Some(emoji) = words.next().and_then(|text| places.get(&bare(text))).map(|at| &mut all[*at]) else {
                continue;
            };
            let names: Vec<&str> = words.collect();
            (emoji.usual, emoji.known) = (Some(place), names.len());
            emoji.names.retain(|name| !names.contains(name));
            emoji.names.splice(0..0, names);
        }
        all
    })
}

fn read(line: &'static str) -> Option<Emoji> {
    let (head, words) = line.split_once(" | ").unwrap_or((line, ""));
    let mut head = head.split(' ');
    Some(Emoji {
        text: head.next()?,
        group: head.next()?.parse().ok()?,
        since: head.next()?.parse().ok()?,
        tones: head.next()? == "t",
        names: head.collect(),
        words: words.split(' ').filter(|word| !word.is_empty()).collect(),
        usual: None,
        known: 0,
    })
}

/// The emoji `written` could be the start of, the likeliest first, each with
/// its name: at most `most`. Those in `recent` were used last.
pub fn find(written: &str, recent: &[String], most: usize) -> Vec<(&'static Emoji, &'static str)> {
    let written = written.to_lowercase();
    if written.is_empty() {
        return Vec::new();
    }
    let recent: Vec<String> = recent.iter().map(|text| bare(&untoned(text))).collect();
    let starts = |word: &&str| word.starts_with(&written);
    let mut found: Vec<_> = all()
        .iter()
        .filter_map(|emoji| {
            let near = if emoji.usually().contains(&written.as_str()) {
                0
            } else if emoji.usually().iter().any(starts) {
                1
            } else if emoji.names.iter().any(starts) || emoji.words.contains(&written.as_str()) {
                2
            } else if emoji.words.iter().any(starts) {
                3
            } else {
                return None;
            };
            let used = recent.iter().position(|text| *text == bare(emoji.text)).unwrap_or(usize::MAX);
            Some(((near > 0, used, near, emoji.usual.unwrap_or(usize::MAX)), emoji))
        })
        .collect();
    found.sort_by_key(|(order, _)| *order);
    // The name that fits what's written.
    let name = |emoji: &Emoji| *emoji.names.iter().find(|name| starts(name)).unwrap_or(&emoji.names[0]);
    found.into_iter().take(most).map(|(_, emoji)| (emoji, name(emoji))).collect()
}

/// The emoji with exactly that name.
pub fn named(name: &str) -> Option<&'static Emoji> {
    let name = name.to_lowercase();
    let called = || all().iter().filter(|emoji| emoji.names.contains(&name.as_str()));
    called().find(|emoji| emoji.usually().contains(&name.as_str())).or_else(|| called().next())
}

/// What's known about one, in whichever skin tone.
pub fn about(text: &str) -> Option<&'static Emoji> {
    let text = bare(&untoned(text));
    all().iter().find(|emoji| bare(emoji.text) == text)
}

/// The same with a skin tone, from 0, the lightest, to 4. `None` for those
/// that don't come in any.
pub fn toned(text: &str, tone: u8) -> Option<String> {
    let tone = TONES.clone().nth(usize::from(tone))?;
    if !all().iter().any(|emoji| emoji.tones && emoji.text == text) {
        return None;
    }
    // As design/emoji/make.mjs has checked for each: after everybody in it.
    let mut done = String::new();
    for letter in text.chars() {
        if letter == PICTURE && done.ends_with(tone) {
            continue;
        }
        done.push(letter);
        if has_tones(letter) && (letter != '🤝' || text == "🤝") {
            done.push(tone);
        }
    }
    Some(done)
}

/// Something that can have a skin tone, by itself or as a part of others.
fn has_tones(letter: char) -> bool {
    static THEY: OnceLock<Vec<char>> = OnceLock::new();
    let they = THEY.get_or_init(|| {
        let one = |emoji: &Emoji| {
            let mut letters = emoji.text.chars().filter(|letter| *letter != PICTURE);
            letters.next().filter(|_| letters.next().is_none())
        };
        let mut they: Vec<char> = all().iter().filter(|emoji| emoji.tones).filter_map(one).collect();
        they.sort_unstable();
        they
    });
    they.binary_search(&letter).is_ok()
}

fn untoned(text: &str) -> String {
    text.chars().filter(|letter| !TONES.contains(letter)).collect()
}

/// What belongs to a name between two colons.
fn in_name(letter: char) -> bool {
    letter.is_ascii_alphanumeric() || matches!(letter, '_' | '+' | '-')
}

/// The emoji's name someone is writing after a `:`, up to the cursor. Two
/// letters at least, so that ":D" is left alone.
pub fn before(text: &str) -> Option<&str> {
    let at = text.rfind(':')?;
    let begins = text[..at].chars().next_back().is_none_or(|before| !before.is_alphanumeric() && before != ':');
    let written = &text[at + 1..];
    (begins && written.len() > 1 && written.chars().all(in_name)).then_some(written)
}

/// The same once it's all there: ":fire:" at the end of `text`.
pub fn written(text: &str) -> Option<&str> {
    before(text.strip_suffix(':')?)
}

/// Where `text` has a name between two colons that's `known`: with the colons.
pub fn names(text: &str, known: impl Fn(&str) -> bool) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = text[from..].find(':').map(|at| from + at)
        && let Some(end) = text[start + 1..].find(':').map(|at| start + 1 + at)
    {
        if known(&text[start + 1..end]) {
            found.push(start..end + 1);
            from = end + 1;
        } else {
            // It may be the first of the next one.
            from = end;
        }
    }
    found
}

/// The same places in letters, the way an app counts those: `letters` says how
/// many a piece of the text has.
pub fn counted(text: &str, places: &[Range<usize>], letters: impl Fn(&str) -> usize) -> Vec<Range<usize>> {
    // Each goes on from the last one: there can be thousands.
    let (mut at, mut count) = (0, 0);
    let mut up_to = |place: usize| {
        count += letters(&text[at..place]);
        at = place;
        count
    };
    places.iter().map(|place| up_to(place.start)..up_to(place.end)).collect()
}

/// One to three emoji and nothing else, which are shown big. `own`: the names
/// of those in it that somebody made.
pub fn few(text: &str, own: &[String]) -> bool {
    // One of theirs counts as one.
    let named = |text: &str| {
        let (name, _) = text.strip_prefix(':')?.split_once(':')?;
        own.iter().any(|own| own.eq_ignore_ascii_case(name)).then_some(name.len() + 2)
    };
    let mut rest = text.trim_start();
    for _ in 0..3 {
        let long = named(rest).unwrap_or_else(|| length(rest));
        rest = rest[long..].trim_start();
        if long == 0 || rest.is_empty() {
            return long > 0;
        }
    }
    false
}

/// Every emoji in a text, as they come.
pub(crate) fn inside(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(letter) = rest.chars().next() {
        let long = length(rest);
        if long > 0 {
            found.push(&rest[..long]);
        }
        rest = &rest[long.max(letter.len_utf8())..];
    }
    found
}

/// How long the emoji is that a text begins with: 0 if it's none.
fn length(text: &str) -> usize {
    let flag = |letter: char| ('\u{1F1E6}'..='\u{1F1FF}').contains(&letter);
    // Skin tones, and the marks that make up England's flag.
    let extends =
        |letter: char| letter == PICTURE || TONES.contains(&letter) || ('\u{E0020}'..='\u{E007F}').contains(&letter);
    let mut letters = text.chars().peekable();
    let Some(first) = letters.next() else { return 0 };
    let mut long = first.len_utf8();
    if flag(first) {
        return letters.next_if(|letter| flag(*letter)).map_or(0, |second| long + second.len_utf8());
    }
    if matches!(first, '0'..='9' | '#' | '*') {
        // In a box, like 1️⃣.
        let boxed = "\u{FE0F}\u{20E3}";
        return if text[long..].starts_with(boxed) { long + boxed.len() } else { 0 };
    }
    if !(is_picture(first) || (first >= '\u{2000}' && letters.peek() == Some(&PICTURE))) {
        return 0;
    }
    let mut marks = |letters: &mut std::iter::Peekable<std::str::Chars>| {
        while let Some(mark) = letters.next_if(|letter| extends(*letter)) {
            long += mark.len_utf8();
        }
        long
    };
    marks(&mut letters);
    // Several that are shown as one.
    while letters.next_if_eq(&JOINER).is_some() {
        let Some(next) = letters.next_if(|letter| !letter.is_whitespace()) else { break };
        long += JOINER.len_utf8() + next.len_utf8();
        while let Some(mark) = letters.next_if(|letter| extends(*letter)) {
            long += mark.len_utf8();
        }
    }
    long
}

/// Shown as a picture on its own, rather than only with a mark after it.
fn is_picture(letter: char) -> bool {
    matches!(letter,
        '\u{1F300}'..='\u{1F64F}' | '\u{1F680}'..='\u{1F6FC}' | '\u{1F7E0}'..='\u{1F7F0}' | '\u{1F90C}'..='\u{1FAFF}'
        | '\u{1F004}' | '\u{1F0CF}' | '\u{1F18E}' | '\u{1F191}'..='\u{1F19A}' | '\u{231A}' | '\u{231B}'
        | '\u{23E9}'..='\u{23EC}' | '\u{23F0}' | '\u{23F3}' | '\u{2614}' | '\u{2615}' | '\u{2648}'..='\u{2653}'
        | '\u{267F}' | '\u{2693}' | '\u{26A1}' | '\u{26AA}' | '\u{26AB}' | '\u{26BD}' | '\u{26BE}' | '\u{26C4}'
        | '\u{26C5}' | '\u{26CE}' | '\u{26D4}' | '\u{26EA}' | '\u{26F2}' | '\u{26F3}' | '\u{26F5}' | '\u{26FA}'
        | '\u{26FD}' | '\u{2705}' | '\u{270A}' | '\u{270B}' | '\u{2728}' | '\u{274C}' | '\u{274E}'
        | '\u{2753}'..='\u{2755}' | '\u{2757}' | '\u{2795}'..='\u{2797}' | '\u{27B0}' | '\u{27BF}' | '\u{2B1B}'
        | '\u{2B1C}' | '\u{2B50}' | '\u{2B55}')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(written: &str, most: usize) -> Vec<&'static str> {
        find(written, &[], most).into_iter().map(|(emoji, _)| emoji.text).collect()
    }

    #[test]
    fn the_usual_ones_come_first() {
        assert_eq!(first("smi", 3), ["🥰", "😄", "😃"], "by how much they're used");
        assert_eq!(first("smile", 1), ["😄"], "its very name");
        assert_eq!(first("joy", 1), ["😂"]);
        assert_eq!(first("fire", 2), ["🔥", "🧨"]);
        assert_eq!(first("nether", 1), ["🇳🇱"]);
        assert_eq!(first("SOB", 1), ["😭"]);
        assert_eq!(first("qqq", 1), [""; 0]);
        assert_eq!(first("", 1), [""; 0]);
        // In the ordinary colour, with the mark that makes it a picture, and
        // with the name that fits.
        assert_eq!(find("wav", &[], 1)[0].1, "wave");
        assert_eq!((find("heart", &[], 1)[0].0.text, find("heart", &[], 1)[0].1), ("❤\u{FE0F}", "heart"));
        assert_eq!(find("satis", &[], 1)[0].1, "satisfied");
        // By what it has to do with, rather than others with longer names.
        assert!(first("lol", 4).contains(&"😂"));
        assert!(first("carb", 9).contains(&"🍞"));
        assert_eq!(first("love", 2), ["❤\u{FE0F}", "😍"]);
    }

    #[test]
    fn those_used_last_come_before_others() {
        let recent = ["😊".to_owned(), "👎🏽".to_owned()];
        assert_eq!(find("smi", &recent, 1)[0].0.text, "😊");
        assert_eq!(first("thumbs", 1), ["👍"]);
        assert_eq!(find("thumbs", &recent, 1)[0].0.text, "👎", "in whichever colour that was");
        // But not before the one that's named so.
        assert_eq!(find("smile", &recent, 1)[0].0.text, "😄");
    }

    #[test]
    fn every_usual_one_is_an_emoji_with_names_of_its_own() {
        let mut names = std::collections::HashSet::new();
        for (place, line) in USUAL.lines().enumerate() {
            let (text, called) = line.split_once(' ').expect(line);
            assert!(few(text, &[]), "{text} is shown big on its own");
            assert!(all().iter().any(|emoji| emoji.usual == Some(place)), "{text} is one of all");
            for name in called.split(' ') {
                assert!(names.insert(name), "{name} twice");
                assert_eq!(before(&format!(":{name}")), (name.len() > 1).then_some(name));
                assert_eq!(named(name).map(|emoji| bare(emoji.text)), Some(bare(text)), "{name}");
            }
        }
    }

    #[test]
    fn all_of_them_are_there() {
        assert!(all().len() > 1900);
        assert_eq!(all().len(), ALL.lines().count());
        for emoji in all() {
            assert!(few(emoji.text, &[]) || emoji.group == 8, "{} is shown big on its own", emoji.text);
            assert!(GROUPS.iter().any(|(group, _)| *group == emoji.group), "{}", emoji.text);
            assert!(!emoji.names.is_empty(), "{}", emoji.text);
            for name in &emoji.names {
                assert!(name.chars().all(in_name), "{name}");
                assert!(named(name).is_some());
            }
        }
        assert_eq!(named("tada").map(|emoji| emoji.text), Some("🎉"));
        assert_eq!(named("Dog").map(|emoji| emoji.text), Some("🐶"));
        assert!(named("toast").is_none());
    }

    #[test]
    fn skin_tones_are_everybodys() {
        assert_eq!(toned("👋", 2).as_deref(), Some("👋🏽"));
        assert_eq!(toned("✌️", 0).as_deref(), Some("✌🏻"));
        assert_eq!(toned("🤝", 4).as_deref(), Some("🤝🏿"));
        assert_eq!(toned("🧑‍🤝‍🧑", 1).as_deref(), Some("🧑🏼‍🤝‍🧑🏼"));
        assert_eq!(toned("🏃‍♀️", 3).as_deref(), Some("🏃🏾‍♀️"));
        assert_eq!(toned("🔥", 1), None);
        assert_eq!(toned("👋", 5), None);
        assert_eq!(untoned("🧑🏼‍🤝‍🧑🏼"), "🧑‍🤝‍🧑");
    }

    #[test]
    fn emoji_are_offered_while_writing_their_names() {
        assert_eq!(before("nice :fi"), Some("fi"));
        assert_eq!(before(":+1"), Some("+1"));
        assert_eq!(before("🎉:ta"), Some("ta"));
        assert_eq!(before("At 10:30 :ta"), Some("ta"));
        for text in [":", ":D", "at 10:30", "https://a", "::ab", "so: this", ":fi re", "nothing"] {
            assert_eq!(before(text), None, "{text}");
        }
        assert_eq!(written("nice :fire:"), Some("fire"));
        assert_eq!(written("nice :fire"), None);
        assert_eq!(written("10:30:"), None);
    }

    #[test]
    fn names_are_found_wherever_they_stand() {
        let known = |name: &str| ["toast", "crab"].contains(&name);
        let found = |text| names(text, known).into_iter().map(|place| &text[place]).collect::<Vec<&str>>();
        assert_eq!(found("A :toast: at 10:30:crab: or :no:toast:"), [":toast:", ":crab:", ":toast:"]);
        assert_eq!(found(":toast::crab:"), [":toast:", ":crab:"]);
        assert_eq!(found(":toast:crab:"), [":toast:"], "each colon belongs to one");
        assert_eq!(found("toast: :crab"), [""; 0]);
    }

    #[test]
    fn places_are_counted_the_way_apps_do() {
        let text = "🔥é :crab::toast: :no:";
        let places = names(text, |name| name != "no");
        assert_eq!(counted(text, &places, |piece| piece.encode_utf16().count()), [4..10, 10..17]);
        assert_eq!(counted(text, &places, |piece| piece.chars().count()), [3..9, 9..16]);
        assert_eq!(counted(text, &places, str::len), places);
        // Nor does it take long when there's nothing but names.
        let text = ":a: ".repeat(16_000);
        let (places, began) = (names(&text, |_| true), std::time::Instant::now());
        let last = counted(&text, &places, |piece| piece.encode_utf16().count()).pop();
        assert_eq!((places.len(), last), (16_000, Some(63_996..63_999)));
        assert!(began.elapsed().as_secs() < 1, "{:?}", began.elapsed());
    }

    #[test]
    fn they_are_found_between_words() {
        assert_eq!(inside("a👍🏽b ❤️ 1 of 1️⃣, 🇳🇱🇳 👨‍👩‍👧‍👦!"), ["👍🏽", "❤️", "1️⃣", "🇳🇱", "👨‍👩‍👧‍👦"]);
        assert_eq!(inside("nothing, at 10:30 → é"), [""; 0]);
        assert_eq!(about("👋🏽").map(|emoji| emoji.names[0]), Some("wave"));
        assert_eq!(about("❤").map(|emoji| emoji.text), Some("❤️"));
        assert!(about("a").is_none());
        for emoji in all() {
            assert!(length(emoji.text) == emoji.text.len() || emoji.group == 8, "{}", emoji.text);
        }
    }

    #[test]
    fn a_few_are_shown_big() {
        for text in ["👍", "👍🏽 🎉", "❤️", "👨‍👩‍👧‍👦🏳️‍🌈🇳🇱", "1️⃣", " 🥳 ", "🏴󠁧󠁢󠁥󠁮󠁧󠁿 🇳🇱\n👋🏿"]
        {
            assert!(few(text, &[]), "{text}");
        }
        for text in [
            "",
            " ",
            "1",
            "123",
            "ok 👍",
            "👍 ok",
            "👍👍👍👍",
            "©",
            "🇳",
            "🇳🇱🇳",
            "é",
            "→",
            "👍\u{200D}",
            "👨\u{200D} 👩",
        ] {
            assert!(!few(text, &[]), "{text}");
        }
        let own = ["toast".to_owned(), "a_name_as_long_as_they_can_ever_be".to_owned()];
        for text in [":toast:", ":Toast::toast: 🔥", ":a_name_as_long_as_they_can_ever_be: :toast:"] {
            assert!(few(text, &own), "{text}");
            assert!(!few(text, &[]), "{text}");
        }
        for text in [":toast: yes", ":toast::toast::toast::toast:", ":toast"] {
            assert!(!few(text, &own), "{text}");
        }
    }
}
