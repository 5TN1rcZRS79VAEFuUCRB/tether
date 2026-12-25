//! What stands where someone has no profile picture: their initials, on a
//! colour that goes with the name. The same on all devices.

/// Colours are 0xRRGGBB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Face {
    pub initials: String,
    /// The background goes from this at the top…
    pub top: u32,
    /// …to this at the bottom.
    pub bottom: u32,
    pub letters: u32,
}

/// The top, the bottom and the letters of each, as libadwaita has them: on
/// computers it draws the ones in the window.
const COLOURS: [(u32, u32, u32); 14] = [
    (0x83b6ec, 0x337fdc, 0xcfe1f5),
    (0x7ad9f1, 0x0f9ac8, 0xcaeaf2),
    (0x8de6b1, 0x29ae74, 0xcef8d8),
    (0xb5e98a, 0x6ab85b, 0xe6f9d7),
    (0xf8e359, 0xd29d09, 0xf9f4e1),
    (0xffcb62, 0xd68400, 0xffead1),
    (0xffa95a, 0xed5b00, 0xffe5c5),
    (0xf78773, 0xe62d42, 0xf8d2ce),
    (0xe973ab, 0xe33b6a, 0xfac7de),
    (0xcb78d4, 0x9945b5, 0xe7c2e8),
    (0x9e91e8, 0x7a59ca, 0xd5d2f5),
    (0xe3cf9c, 0xb08952, 0xf2eade),
    (0xbe916d, 0x785336, 0xe5d6ca),
    (0xc0bfbc, 0x6e6d71, 0xd8d7d3),
];

pub fn face(name: &str) -> Face {
    // GLib's hash of a string, by which libadwaita picks.
    let hash = name.bytes().fold(5381u32, |hash, byte| hash.wrapping_mul(33).wrapping_add(byte as i8 as u32));
    let (top, bottom, letters) = COLOURS[hash as usize % COLOURS.len()];
    Face { initials: initials(name), top, bottom, letters }
}

/// The first letters of the first and the last word.
fn initials(name: &str) -> String {
    let mut words = name.split_whitespace();
    let first = words.next().map(first_letter);
    let last = words.next_back().map(first_letter);
    first.into_iter().chain(last).flat_map(str::chars).flat_map(char::to_uppercase).collect()
}

/// What a word starts with, as one sees it: flags and other emoji are made of
/// several characters.
fn first_letter(word: &str) -> &str {
    let flag = |letter: char| ('\u{1f1e6}'..='\u{1f1ff}').contains(&letter);
    let mut letters = word.char_indices().peekable();
    let Some((_, first)) = letters.next() else { return word };
    let mut before = first;
    while let Some(&(at, letter)) = letters.peek() {
        let goes_on = before == '\u{200d}'
            || matches!(letter, '\u{200d}' | '\u{fe00}'..='\u{fe0f}' | '\u{20e3}' | '\u{1f3fb}'..='\u{1f3ff}')
            || unicode_normalization::char::is_combining_mark(letter)
            || (at == first.len_utf8() && flag(first) && flag(letter));
        if !goes_on {
            return &word[..at];
        }
        before = letter;
        letters.next();
    }
    word
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initials_of_names() {
        for (name, expected) in [
            ("alice", "A"),
            ("Game nights", "GN"),
            ("The very best friends", "TF"),
            ("  spaces  around ", "SA"),
            ("élan", "É"),
            ("e\u{301}lan", "E\u{301}"),
            ("straße ß", "SSS"),
            ("🎮 Gaming", "🎮G"),
            ("🇩🇪 Berlin", "🇩🇪B"),
            ("🇩🇪🇫🇷", "🇩🇪"),
            ("👨‍👩‍👧 Family", "👨‍👩‍👧F"),
            ("👍🏽 Yes", "👍🏽Y"),
            ("❤️", "❤️"),
            ("1️⃣ one", "1️⃣O"),
            ("", ""),
            ("   ", ""),
        ] {
            assert_eq!(face(name).initials, expected, "{name}");
        }
    }

    #[test]
    fn colours_go_with_the_name() {
        // What GLib and libadwaita make of them.
        for (name, top) in [
            ("alice", 0xe3cf9c),
            ("bob", 0xf8e359),
            ("Game nights", 0xf8e359),
            ("Zoë", 0xbe916d),
            ("🎮 Gaming", 0xffcb62),
        ] {
            assert_eq!(face(name).top, top, "{name}");
        }
    }
}
