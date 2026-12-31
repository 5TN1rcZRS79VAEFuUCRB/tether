//! A message's words as the conversation shows them: formatted, with links
//! and mentions, or big when they're only a few emoji.

use std::{cell::Cell, ops::Range};

use gtk::glib::{self, Unichar};
use tether_core::{
    CustomEmoji, emoji,
    markup::{Block, Span},
};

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

/// A message's text as it's shown.
pub struct Formatted {
    pub markup: String,
    /// Where the name of an emoji that somebody made stands in what's shown,
    /// and which one it is (its id): its picture goes there.
    pub emojis: Vec<(Range<usize>, String)>,
    /// Only a few emoji, shown big.
    pub big: bool,
}

/// The text as markup, formatted (see the core's `markup`) with its links
/// clickable and mentions of `people` marked, unless it's plain. One label
/// for it all, so selecting and copying work across it. `emojis` came with it.
pub fn formatted(text: &str, people: &[String], emojis: &[CustomEmoji]) -> Option<Formatted> {
    let names: Vec<String> = emojis.iter().map(|emoji| emoji.name.clone()).collect();
    let big = emoji::few(text, &names);
    let blocks = tether_core::markup::format_for(if big { text.trim() } else { text }, people, emojis);
    if !big
        && let [Block::Paragraph(spans)] = blocks.as_slice()
        && spans.iter().all(|span| Span { text: String::new(), ..span.clone() } == Span::default())
        && !Pieces::wanted(text)
    {
        return None;
    }
    let shaded = format!("bgcolor=\"{}\"", look::hex(look::Shade::Higher.rgba()));
    let mut shown = Shown::default();
    if big {
        shown.tag("<span size=\"280%\" line_height=\"1\">");
    }
    for (at, block) in blocks.iter().enumerate() {
        if at > 0 {
            shown.text("\n");
        }
        match block {
            Block::Paragraph(spans) => shown.spans(spans, &shaded),
            Block::Code(code) => {
                shown.tag(&format!("<span font_family=\"{MONOSPACE}\" {shaded}>"));
                shown.text(code);
                shown.tag("</span>");
            }
            Block::Quote(spans) => {
                shown.tag("<span fgalpha=\"75%\">");
                shown.bar();
                shown.quoted = true;
                shown.spans(spans, &shaded);
                shown.quoted = false;
                shown.tag("</span>");
            }
            Block::Item { marker, indent, spans } => {
                shown.text(&"    ".repeat(usize::from(*indent)));
                shown.tag("<span fgalpha=\"75%\">");
                shown.text(marker);
                shown.tag("</span>");
                shown.text(" ");
                shown.spans(spans, &shaded);
            }
        }
    }
    if big {
        shown.tag("</span>");
    }
    Some(Formatted { markup: shown.markup, emojis: shown.emojis, big })
}

/// The markup while it's written, and how much of it is text.
#[derive(Default)]
struct Shown {
    markup: String,
    length: usize,
    pieces: Pieces,
    emojis: Vec<(Range<usize>, String)>,
    /// Every line gets the bar of a quote.
    quoted: bool,
}

impl Shown {
    fn tag(&mut self, tag: &str) {
        self.markup += tag;
    }

    fn text(&mut self, text: &str) {
        for (at, line) in text.split('\n').enumerate() {
            if at > 0 {
                self.markup += &self.pieces.escaped("\n");
                self.length += 1;
                if self.quoted {
                    self.bar();
                }
            }
            self.markup += &self.pieces.escaped(line);
            self.length += line.len();
        }
    }

    /// What a quote's lines begin with.
    fn bar(&mut self) {
        self.markup += "<span fgalpha=\"40%\">▎</span> ";
        self.length += "▎ ".len();
    }

    fn spans(&mut self, spans: &[Span], shaded: &str) {
        for span in spans {
            let mut tags = Vec::new();
            for (on, tag) in [(span.bold, "b"), (span.italic, "i"), (span.strike, "s")] {
                if on {
                    tags.push((format!("<{tag}>"), format!("</{tag}>")));
                }
            }
            if span.mention {
                // In their colour, as their name stands over what they write.
                let hue = look::hue_of(span.text.trim_start_matches('@'));
                let (words, ground) = (look::hex(hue.line()), look::hex(hue.ground()));
                let open = format!("<span weight=\"600\" color=\"{words}\" bgcolor=\"{ground}\">");
                tags.push((open, "</span>".into()));
            }
            if span.code {
                tags.push((format!("<span font_family=\"{MONOSPACE}\" {shaded}>"), "</span>".into()));
            }
            if let Some(link) = &span.link {
                tags.push((format!("<a href=\"{}\">", glib::markup_escape_text(link)), "</a>".into()));
            }
            for (open, _) in &tags {
                self.tag(open);
            }
            let start = self.length;
            self.text(&span.text);
            if let Some(emoji) = &span.emoji {
                self.emojis.push((start..self.length, emoji.clone()));
            }
            for (_, close) in tags.iter().rev() {
                self.tag(close);
            }
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// What Pango makes of it.
    fn shown(formatted: &Formatted) -> String {
        let mut markup = formatted.markup.replace("</a>", "");
        // Links are GTK's own addition to Pango's markup.
        while let Some(opening) = markup.find("<a ") {
            let closing = opening + markup[opening..].find('>').unwrap() + 1;
            markup.replace_range(opening..closing, "");
        }
        gtk::pango::parse_markup(&markup, '\0').unwrap().1.into()
    }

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
        let links = formatted(&"https://example.com/a ".repeat(500), &[], &[]).unwrap().markup;
        assert!(links.matches("size=").count() > 8, "{}", links.matches("size=").count());

        // Not in what's shorter.
        for text in ["a word ".repeat(70), "a line\n".repeat(1000)] {
            assert_eq!(of(&text), text);
        }
        assert!(formatted(&"a line\n".repeat(1000), &[], &[]).is_none());
        assert!(formatted(&"a word ".repeat(100), &[], &[]).is_some());
    }

    #[test]
    fn formatted_text_is_valid_markup() {
        assert!(formatted("just text", &[], &[]).is_none());
        let text = "**bold <b>** _it_ ~~gone~~ `a&b` https://a.example/x_y @bob\n> quote\n> two\n  - item\n```\nfn x() -> &'a T {}\n```";
        let formatted = formatted(text, &["bob".into()], &[]).unwrap();
        assert!(formatted.markup.contains("weight=\"600\""), "{}", formatted.markup);
        assert_eq!(
            shown(&formatted),
            "bold <b> it gone a&b https://a.example/x_y @bob\n▎ quote\n▎ two\n    • item\nfn x() -> &'a T {}"
        );
    }

    #[test]
    fn a_few_emoji_are_shown_big() {
        let big = formatted(" 👍🏽 ", &[], &[]).unwrap();
        assert!(big.big);
        assert_eq!(shown(&big), "👍🏽");
        assert!(formatted("👍 ok", &[], &[]).is_none());
    }

    #[test]
    fn pictures_go_where_the_names_are() {
        let emojis = [CustomEmoji::called("toast".into(), "01"), CustomEmoji::called("crab".into(), "02")];
        let there = |text: &str| {
            let formatted = formatted(text, &["bob".into()], &emojis).unwrap();
            let shown = shown(&formatted);
            let names = formatted.emojis.iter().map(|(place, id)| (shown[place.clone()].to_owned(), id.clone()));
            (names.collect::<Vec<_>>(), formatted.big)
        };
        let (toast, crab) = ((":toast:".to_owned(), "01".to_owned()), (":crab:".to_owned(), "02".to_owned()));
        assert_eq!(there(" :toast: :crab:"), (vec![toast.clone(), crab.clone()], true));
        assert_eq!(there("so <b>, **é :crab:** & @bob :toast:"), (vec![crab.clone(), toast.clone()], false));
        assert_eq!(
            there(
                "> one\n> **two\n> :toast:** x\n1. a\n   - :crab: https://a.example/?a&b :toast:\n```\n&\n```\n:crab:"
            ),
            (vec![toast.clone(), crab.clone(), toast.clone(), crab.clone()], false)
        );
        // Not in code.
        assert_eq!(there("`:toast:` :crab:"), (vec![crab], false));
        assert!(formatted("no :cat: here", &[], &emojis).is_none());
    }

    #[test]
    fn mentions_are_offered_while_writing_them() {
        assert_eq!(mention_before("hi @ca"), Some("ca"));
        assert_eq!(mention_before("@"), Some(""));
        assert_eq!(mention_before("hi @carol "), None);
        assert_eq!(mention_before("mail me@home"), None);
        assert_eq!(mention_before("nobody"), None);
    }
}
