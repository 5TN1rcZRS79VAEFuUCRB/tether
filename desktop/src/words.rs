//! A message's words as the conversation shows them: formatted, with links
//! and mentions, or big when they're only a few emoji.

use std::cell::Cell;

use gtk::glib::{self, Unichar};
use tether_core::markup::{Block, Span};

use crate::look;

/// What code is written in. Windows' own answer to "monospace" is the thin
/// Courier New.
const MONOSPACE: &str = if cfg!(windows) { "Consolas" } else { "monospace" };

/// Whether something new begins with this letter. Many a sign is several
/// characters: an emoji, or a letter with what stands above it.
fn begins(before: &str, letter: char) -> bool {
    let last = before.chars().next_back().unwrap_or(' ');
    let flag = |letter: &char| matches!(letter, '\u{1F1E6}'..='\u{1F1FF}');
    !(letter.is_mark()
        || letter.is_zero_width()
        || last == '\u{200D}'
        // What joins two letters, in Hindi for instance.
        || last.combining_class() == 9
        // A flag is two.
        || flag(&letter) && before.chars().rev().take_while(flag).count() % 2 == 1
        || matches!(letter, '\u{E33}' | '\u{EB3}' | '\u{1F3FB}'..='\u{1F3FF}'))
}

/// Where a line ends within a word, Pango often starts over with all that's
/// left of the paragraph, so a long one can take it minutes. It never looks
/// further than to where the text changes, though, and saying that the size is
/// what it is anyway counts as a change: every other piece of a long
/// paragraph says so.
#[derive(Default)]
struct Pieces {
    /// How much of this piece there is, in letters, and whether it says so.
    letters: Cell<usize>,
    says: Cell<bool>,
}

impl Pieces {
    /// So many letters are one, or some more if there's no blank to end it at.
    const LONG: usize = 500;
    const LONGEST: usize = 600;

    /// Whether there's anything to cut up. Nearly no message is that long.
    fn wanted(text: &str) -> bool {
        text.split('\n').any(|line| line.len() > Self::LONGEST)
    }

    /// The next of the text, as markup.
    fn escaped(&self, text: &str) -> String {
        let mut markup = String::new();
        let mut push = |piece: &str| {
            let piece = glib::markup_escape_text(piece);
            if self.says.get() { markup += &format!("<span size=\"100%\">{piece}</span>") } else { markup += &piece }
        };
        let (mut from, mut before) = (0, ' ');
        for (at, letter) in text.char_indices() {
            let letters = self.letters.get();
            let ends = letters >= Self::LONG && before.is_whitespace()
                || letters >= Self::LONGEST && begins(&text[..at], letter)
                || letters >= 2 * Self::LONGEST;
            if letter == '\n' || ends {
                push(&text[from..at]);
                from = at;
                self.says.set(letter != '\n' && !self.says.get());
                self.letters.set(0);
            }
            self.letters.update(|letters| letters + 1);
            before = letter;
        }
        push(&text[from..]);
        markup
    }
}

/// The text as markup, formatted (see the core's `markup`) with its links
/// clickable and mentions of `people` marked, unless it's plain. One label
/// for it all, so selecting and copying work across it.
pub fn formatted(text: &str, people: &[String]) -> Option<String> {
    if few_emoji(text) {
        return Some(format!("<span size=\"280%\" line_height=\"1\">{}</span>", glib::markup_escape_text(text.trim())));
    }
    let blocks = tether_core::markup::format_for(text, people);
    if let [Block::Paragraph(spans)] = blocks.as_slice()
        && spans.iter().all(|span| Span { text: String::new(), ..span.clone() } == Span::default())
        && !Pieces::wanted(text)
    {
        return None;
    }
    let pieces = Pieces::default();
    let shaded = format!("bgcolor=\"{}\"", look::hex(look::Shade::Higher.rgba()));
    let spans = |spans: &[Span]| {
        let mut markup = String::new();
        for span in spans {
            let mut piece = pieces.escaped(&span.text);
            if let Some(link) = &span.link {
                piece = format!("<a href=\"{}\">{piece}</a>", glib::markup_escape_text(link));
            }
            if span.code {
                piece = format!("<span font_family=\"{MONOSPACE}\" {shaded}>{piece}</span>");
            }
            if span.mention {
                // In their colour, as their name stands over what they write.
                let hue = look::hue_of(span.text.trim_start_matches('@'));
                let (words, ground) = (look::hex(hue.line()), look::hex(hue.ground()));
                piece = format!("<span weight=\"600\" color=\"{words}\" bgcolor=\"{ground}\">{piece}</span>");
            }
            for (on, tag) in [(span.strike, "s"), (span.italic, "i"), (span.bold, "b")] {
                if on {
                    piece = format!("<{tag}>{piece}</{tag}>");
                }
            }
            markup += &piece;
        }
        markup
    };
    let lines: Vec<String> = blocks
        .iter()
        .map(|block| match block {
            Block::Paragraph(parts) => spans(parts),
            Block::Code(code) => {
                format!("<span font_family=\"{MONOSPACE}\" {shaded}>{}</span>", pieces.escaped(code))
            }
            Block::Quote(parts) => {
                let bar = "<span fgalpha=\"40%\">▎</span> ";
                format!("<span fgalpha=\"75%\">{bar}{}</span>", spans(parts).replace('\n', &format!("\n{bar}")))
            }
            Block::Item { marker, indent, spans: parts } => {
                format!("{}<span fgalpha=\"75%\">{marker}</span> {}", "    ".repeat(usize::from(*indent)), spans(parts))
            }
        })
        .collect();
    Some(lines.join("\n"))
}

/// One to three emoji and nothing else.
fn few_emoji(text: &str) -> bool {
    const PICTURE: char = '\u{FE0F}';
    const JOINER: char = '\u{200D}';
    let flag = |letter: char| ('\u{1F1E6}'..='\u{1F1FF}').contains(&letter);
    let extends = |letter: char| {
        letter == PICTURE
            // Skin tones, and the marks that make up England's flag.
            || ('\u{1F3FB}'..='\u{1F3FF}').contains(&letter)
            || ('\u{E0020}'..='\u{E007F}').contains(&letter)
    };
    // The longest there are take a dozen.
    if text.chars().take(64).count() == 64 {
        return false;
    }
    let mut letters = text.chars().filter(|letter| !letter.is_whitespace()).peekable();
    let mut count = 0;
    while let Some(first) = letters.next() {
        count += 1;
        if count > 3 {
            return false;
        }
        if flag(first) {
            if !letters.next_if(|letter| flag(*letter)).is_some() {
                return false;
            }
            continue;
        }
        if matches!(first, '0'..='9' | '#' | '*') {
            // In a box, like 1️⃣.
            if letters.next_if_eq(&PICTURE).is_none() || letters.next_if_eq(&'\u{20E3}').is_none() {
                return false;
            }
            continue;
        }
        if !(is_emoji(first) || (first >= '\u{2000}' && letters.peek() == Some(&PICTURE))) {
            return false;
        }
        while letters.next_if(|letter| extends(*letter)).is_some() {}
        while letters.next_if_eq(&JOINER).is_some() {
            letters.next();
            while letters.next_if(|letter| extends(*letter)).is_some() {}
        }
    }
    count > 0
}

/// Shown as a picture on its own, rather than only with a mark after it.
fn is_emoji(letter: char) -> bool {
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

/// The username someone is writing after an `@`, up to the cursor: what to
/// offer the group's members for. Empty right after the `@`.
pub fn mention_before(text: &str) -> Option<&str> {
    let at = text.rfind('@')?;
    let begins = text[..at].chars().next_back().is_none_or(char::is_whitespace);
    let written = &text[at + 1..];
    let name = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '_' | '.');
    (begins && written.chars().all(name)).then_some(written)
}

/// The name of an emoji someone is writing after a `:`, up to the cursor. Not
/// after a letter or digit, as in "10:30" and "https:", nor just one letter,
/// as in ":D".
pub fn emoji_before(text: &str) -> Option<&str> {
    let at = text.rfind(':')?;
    let begins = text[..at].chars().next_back().is_none_or(|before| !before.is_alphanumeric() && before != ':');
    let written = &text[at + 1..];
    let name = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '_' | '+' | '-');
    (begins && written.len() > 1 && written.chars().all(name)).then_some(written)
}

/// The same once it's all there: ":fire:" at the end of `text`.
pub fn emoji_written(text: &str) -> Option<&str> {
    emoji_before(text.strip_suffix(':')?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_paragraph_is_in_pieces() {
        let shown = |markup: &str| gtk::pango::parse_markup(markup, '\0').unwrap().1;
        let of = |text: &str| Pieces::default().escaped(text);
        let pieces = |markup: &str| -> Vec<String> {
            let pieces = markup.split("<span size=\"100%\">").flat_map(|piece| piece.split("</span>"));
            pieces.map(|piece| shown(piece).into()).collect()
        };
        for text in [
            "aB<".repeat(5000),
            "a word ".repeat(2000),
            "漢字".repeat(2000),
            "﷽".repeat(2000),
            "a ".repeat(400) + &"b".repeat(5000),
        ] {
            let markup = of(&(text.clone() + "\n" + &text));
            assert_eq!(shown(&markup), text.clone() + "\n" + &text);
            // None is longer, and only every other one says so.
            assert!(!markup.contains("</span><span"), "{text:.9}");
            for piece in pieces(&markup) {
                assert!(piece.split('\n').all(|piece| piece.chars().count() <= Pieces::LONGEST));
            }
        }
        // What's several characters stays whole: an emoji, or a letter with
        // what stands above it. Unless it never ends.
        for whole in ["👨‍👩‍👧", "👍🏽", "❤️", "🇩🇪", "e\u{301}", "स्की", "น้ำ"] {
            // Wherever a piece would end.
            for more in 1..8 {
                for piece in pieces(&of(&("a".repeat(more) + &whole.repeat(1000)))) {
                    let piece = piece.trim_start_matches('a');
                    assert!(piece.chars().count() < 2 * Pieces::LONGEST);
                    assert_eq!(piece, whole.repeat(piece.len() / whole.len()));
                }
            }
        }
        let never = of(&("a".to_owned() + &"\u{301}".repeat(5000)));
        assert!(pieces(&never).iter().all(|piece| piece.chars().count() <= 2 * Pieces::LONGEST));
        // Across what's formatted, too.
        let links = formatted(&"https://example.com/a ".repeat(500), &[]).unwrap();
        assert!(links.matches("size=").count() > 8, "{}", links.matches("size=").count());

        // Not in what's shorter.
        for text in ["a word ".repeat(70), "a line\n".repeat(1000)] {
            assert_eq!(of(&text), text);
        }
        assert_eq!(formatted(&"a line\n".repeat(1000), &[]), None);
        assert!(formatted(&"a word ".repeat(100), &[]).is_some());
    }

    #[test]
    fn formatted_text_is_valid_markup() {
        assert_eq!(formatted("just text", &[]), None);
        let text = "**bold <b>** _it_ ~~gone~~ `a&b` https://a.example/x_y @bob\n> quote\n> two\n  - item\n```\nfn x() -> &'a T {}\n```";
        let markup = formatted(text, &["bob".into()]).unwrap();
        assert!(markup.contains("weight=\"600\""), "{markup}");
        // Links are GTK's own addition to Pango's markup.
        let opening = markup.find("<a ").unwrap();
        let closing = opening + markup[opening..].find('>').unwrap() + 1;
        let markup = format!("{}{}", &markup[..opening], &markup[closing..]).replace("</a>", "");
        let (_, shown, _) = gtk::pango::parse_markup(&markup, '\0').unwrap();
        assert_eq!(
            shown,
            "bold <b> it gone a&b https://a.example/x_y @bob\n▎ quote\n▎ two\n    • item\nfn x() -> &'a T {}"
        );
        gtk::pango::parse_markup(&formatted("👍🏽", &[]).unwrap(), '\0').unwrap();
    }

    #[test]
    fn a_few_emoji_are_shown_big() {
        for text in ["👍", "👍🏽 🎉", "❤️", "👨‍👩‍👧‍👦🏳️‍🌈🇳🇱", "1️⃣", "🥳 "]
        {
            assert!(few_emoji(text), "{text}");
        }
        for text in ["", " ", "1", "123", "ok 👍", "👍👍👍👍", "©", "🇳", "é", "→"] {
            assert!(!few_emoji(text), "{text}");
        }
    }

    #[test]
    fn mentions_are_offered_while_writing_them() {
        assert_eq!(mention_before("hi @ca"), Some("ca"));
        assert_eq!(mention_before("@"), Some(""));
        assert_eq!(mention_before("hi @carol "), None);
        assert_eq!(mention_before("mail me@home"), None);
        assert_eq!(mention_before("nobody"), None);
    }

    #[test]
    fn emoji_are_offered_while_writing_their_names() {
        assert_eq!(emoji_before("nice :fi"), Some("fi"));
        assert_eq!(emoji_before(":+1"), Some("+1"));
        assert_eq!(emoji_before("🎉:ta"), Some("ta"));
        for text in [":", ":D", "at 10:30", "https://a", "::ab", "so: this", ":fi re", "nothing"] {
            assert_eq!(emoji_before(text), None, "{text}");
        }
        assert_eq!(emoji_written("nice :fire:"), Some("fire"));
        assert_eq!(emoji_written("nice :fire"), None);
        assert_eq!(emoji_written("10:30:"), None);
    }
}
