//! A message's text, formatted: the part of Markdown that suits chat.
//!
//! Messages are sent as the text that was typed; formatting is only worked
//! out for showing, here, so every app shows it alike. Inline: `**bold**`,
//! `*italic*` or `_italic_`, `~~struck~~`, `` `code` ``, and links (found as
//! [`links`] finds them). Lines: ```` ``` ```` code blocks, `> ` quotes, and
//! `- `, `* ` or `1. ` list items. No headings, tables, pictures or HTML.
//!
//! It errs on the side of plain text: a marker only counts at the edge of a
//! word, and only when it's closed on the same line, so `snake_case`,
//! `2*3*4` and a lone `*` stay as typed. A backslash keeps a marker as it is.
//!
//! Anybody can write anything, so a text that's twice as long takes twice the
//! time and no more, whatever is in it, and none falls into more parts than an
//! app can show at once.
//!
//! Emoji that somebody made stand in it as `:their_name:`, and what they look
//! like is beside the text (see own.rs).

use std::{cell::Cell, ops::Range};

use crate::{emoji, link::links, payload::CustomEmoji};

/// So many stretches of a message can differ from the text around them,
const MOST_SPANS: usize = 1000;
/// so many of them can be emoji that somebody made (each is a picture),
const MOST_EMOJIS: usize = 200;
/// and so many blocks can it have. Whatever comes after that stays as typed.
const MOST_BLOCKS: usize = 300;

/// How many more of them a message can have.
struct Left {
    spans: Cell<usize>,
    emojis: Cell<usize>,
}

impl Left {
    fn all() -> Self {
        Self { spans: Cell::new(MOST_SPANS), emojis: Cell::new(MOST_EMOJIS) }
    }

    fn take(cell: &Cell<usize>, many: usize) {
        cell.set(cell.get() - many);
    }
}

/// A stretch of text with one style.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    /// The address, when it's a link.
    pub link: Option<String>,
    /// An `@username` of someone in the conversation.
    pub mention: bool,
    /// Which one it is, when it's the name of an emoji that somebody made.
    pub emoji: Option<String>,
}

impl Span {
    /// It's a part of the same stretch, if they're neighbours.
    fn looks_like(&self, other: &Self) -> bool {
        let Self { text: _, bold, italic, strike, code, link, mention, emoji } = self;
        (*bold, *italic, *strike, *code, *mention)
            == (other.bold, other.italic, other.strike, other.code, other.mention)
            && *link == other.link
            && emoji.is_none()
            && other.emoji.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// Ordinary lines (several, with their line breaks).
    Paragraph(Vec<Span>),
    /// A code block, as typed.
    Code(String),
    /// Quoted lines, without their `>`.
    Quote(Vec<Span>),
    /// A list item: `marker` is "•" or the number typed, like "3.".
    Item { marker: String, indent: u8, spans: Vec<Span> },
}

/// The text, formatted.
pub fn format(text: &str) -> Vec<Block> {
    blocks(text, &[], &Left::all())
}

fn blocks(text: &str, emojis: &[CustomEmoji], left: &Left) -> Vec<Block> {
    let inline = |text: &str| inline(text, emojis, left);
    let lines: Vec<&str> = text.split('\n').collect();
    let fenced = lines.iter().rposition(|line| line.trim_end().ends_with("```")).unwrap_or(0);
    let mut blocks = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut quote: Vec<&str> = Vec::new();
    let flush = |blocks: &mut Vec<Block>, paragraph: &mut Vec<&str>, quote: &mut Vec<&str>| {
        if !paragraph.is_empty() {
            blocks.push(Block::Paragraph(inline(&paragraph.join("\n"))));
            paragraph.clear();
        }
        if !quote.is_empty() {
            blocks.push(Block::Quote(inline(&quote.join("\n"))));
            quote.clear();
        }
    };
    let mut index = 0;
    while index < lines.len() {
        if blocks.len() >= MOST_BLOCKS {
            if !quote.is_empty() {
                flush(&mut blocks, &mut paragraph, &mut quote);
            }
            paragraph.extend(&lines[index..]);
            break;
        }
        let line = lines[index];
        if let Some((code, next)) = fence(&lines, index, fenced) {
            flush(&mut blocks, &mut paragraph, &mut quote);
            blocks.push(Block::Code(code));
            index = next;
            continue;
        }
        if let Some(rest) = quoted(line) {
            if !paragraph.is_empty() {
                flush(&mut blocks, &mut paragraph, &mut quote);
            }
            quote.push(rest);
        } else if let Some((marker, indent, rest)) = item(line) {
            flush(&mut blocks, &mut paragraph, &mut quote);
            blocks.push(Block::Item { marker, indent, spans: inline(rest) });
        } else {
            if !quote.is_empty() {
                flush(&mut blocks, &mut paragraph, &mut quote);
            }
            paragraph.push(line);
        }
        index += 1;
    }
    flush(&mut blocks, &mut paragraph, &mut quote);
    blocks
}

/// The text, formatted, with the `@username`s of these people marked, and the
/// emoji in it that somebody made.
pub fn format_for(text: &str, people: &[String], emojis: &[CustomEmoji]) -> Vec<Block> {
    let left = Left::all();
    let mut blocks = blocks(text, emojis, &left);
    if !people.is_empty() && text.contains('@') {
        for block in &mut blocks {
            match block {
                Block::Paragraph(spans) | Block::Quote(spans) | Block::Item { spans, .. } => {
                    *spans = std::mem::take(spans).into_iter().flat_map(|span| mark(span, people, &left)).collect();
                }
                Block::Code(_) => {}
            }
        }
    }
    blocks
}

/// One span, cut up where it mentions someone.
fn mark(span: Span, people: &[String], left: &Left) -> Vec<Span> {
    if span.code || span.link.is_some() {
        return vec![span];
    }
    let mut found: Vec<Range<usize>> = people.iter().flat_map(|name| mentions(&span.text, name)).collect();
    found.sort_by_key(|range| range.start);
    found.truncate(left.spans.get());
    if found.is_empty() {
        return vec![span];
    }
    Left::take(&left.spans, found.len());
    let mut spans = Vec::new();
    let mut done = 0;
    let mut push = |range: Range<usize>, mention: bool| {
        if !range.is_empty() {
            spans.push(Span { text: span.text[range].to_owned(), mention, ..span.clone() });
        }
    };
    for range in found {
        push(done..range.start, false);
        done = range.end;
        push(range, true);
    }
    push(done..span.text.len(), false);
    spans
}

/// Where `text` has `@username` in it, as a word of its own.
pub fn mentions(text: &str, username: &str) -> Vec<Range<usize>> {
    let part = |letter: char| letter.is_alphanumeric() || letter == '_';
    let length = username.len();
    text.match_indices('@')
        .filter_map(|(at, _)| {
            let found = at..at + 1 + length;
            // Usernames are plain ASCII, so a letter's case never changes its length.
            if !text.get(at + 1..found.end)?.eq_ignore_ascii_case(username) {
                return None;
            }
            // A dot belongs to a name too, but not at its end.
            let after = text[found.end..].trim_start_matches('.');
            let whole = !text[..at].chars().next_back().is_some_and(part) && !after.chars().next().is_some_and(part);
            whole.then_some(found)
        })
        .collect()
}

/// The text without its markers, for previews and notifications.
pub fn plain(text: &str) -> String {
    // As typed, like most messages: nothing to work out.
    if !text.contains(['*', '_', '~', '`', '\\'])
        && !text.split('\n').any(|line| quoted(line).is_some() || item(line).is_some())
    {
        return text.to_owned();
    }
    without_markers(text)
}

fn without_markers(text: &str) -> String {
    let words = |spans: &[Span]| spans.iter().map(|span| span.text.as_str()).collect::<String>();
    format(text)
        .iter()
        .map(|block| match block {
            Block::Paragraph(spans) | Block::Quote(spans) => words(spans),
            Block::Code(code) => code.clone(),
            Block::Item { marker, spans, .. } => format!("{marker} {}", words(spans)),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A code block starting at `lines[start]`: its text and the line after it.
/// Unclosed, it isn't one. `last`: the last line that could close it.
fn fence(lines: &[&str], start: usize, last: usize) -> Option<(String, usize)> {
    let opening = lines[start].trim_start().strip_prefix("```")?;
    // All on one line: ```like this```.
    if let Some(inside) = opening.strip_suffix("```")
        && !inside.trim().is_empty()
        && !inside.contains("```")
    {
        return Some((inside.to_owned(), start + 1));
    }
    if opening.contains("```") || last <= start {
        return None;
    }
    // A single word after the fence names the language; anything else is code.
    let mut code: Vec<&str> = Vec::new();
    let first = opening.trim();
    if !first.is_empty() && first.contains(char::is_whitespace) {
        code.push(opening);
    }
    for (index, line) in lines.iter().enumerate().skip(start + 1) {
        if let Some(before) = line.trim_end().strip_suffix("```") {
            if !before.trim().is_empty() {
                code.push(before);
            }
            return Some((code.join("\n"), index + 1));
        }
        code.push(line);
    }
    None
}

fn quoted(line: &str) -> Option<&str> {
    let rest = line.strip_prefix('>')?;
    if rest.is_empty() {
        return Some(rest);
    }
    rest.strip_prefix(' ')
}

fn item(line: &str) -> Option<(String, u8, &str)> {
    let rest = line.trim_start_matches(' ');
    let indent = ((line.len() - rest.len()) / 2).min(3) as u8;
    for bullet in ["- ", "* ", "• "] {
        if let Some(words) = rest.strip_prefix(bullet)
            && !words.trim().is_empty()
        {
            return Some(("•".into(), indent, words));
        }
    }
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=9).contains(&digits) {
        let after = &rest[digits..];
        for end in [". ", ") "] {
            if let Some(words) = after.strip_prefix(end)
                && !words.trim().is_empty()
            {
                return Some((format!("{}.", &rest[..digits]), indent, words));
            }
        }
    }
    None
}

/// What can't hold markers: code, links, and the names of emoji.
enum Kept {
    Code(Range<usize>, Range<usize>),
    Link(Range<usize>),
    Emoji(Range<usize>, String),
}

impl Kept {
    fn whole(&self) -> &Range<usize> {
        match self {
            Self::Code(whole, _) | Self::Link(whole) | Self::Emoji(whole, _) => whole,
        }
    }
}

fn inline(text: &str, emojis: &[CustomEmoji], left: &Left) -> Vec<Span> {
    let mut kept = kept(text, emojis, left);
    kept.truncate(left.spans.get());
    Left::take(&left.spans, kept.len());
    let mut spans = Vec::new();
    Inline { text, kept: &kept, left, unclosed: Default::default(), spans: &mut spans }
        .run(0..text.len(), &Span::default());
    // Neighbours alike are one, but for emoji.
    let mut merged: Vec<Span> = Vec::new();
    for span in spans.into_iter().filter(|span| !span.text.is_empty()) {
        match merged.last_mut() {
            Some(last) if last.looks_like(&span) => last.text += &span.text,
            _ => merged.push(span),
        }
    }
    merged
}

/// In order, and none within another.
fn kept(text: &str, emojis: &[CustomEmoji], left: &Left) -> Vec<Kept> {
    let mut kept = Vec::new();
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'\\' && at + 1 < bytes.len() && bytes[at + 1] == b'`' {
            at += 2;
            continue;
        }
        if bytes[at] != b'`' {
            at += 1;
            continue;
        }
        let run = bytes[at..].iter().take_while(|byte| **byte == b'`').count();
        // The same number of backticks closes it.
        let mut search = at + run;
        let mut closed = None;
        while search < bytes.len() {
            if bytes[search] == b'`' {
                let length = bytes[search..].iter().take_while(|byte| **byte == b'`').count();
                if length == run {
                    closed = Some(search);
                    break;
                }
                search += length;
            } else {
                search += 1;
            }
        }
        match closed {
            Some(end) if end > at + run => {
                let mut inside = at + run..end;
                // `` `x` `` : the spaces only keep the backticks apart.
                if text[inside.clone()].starts_with(' ') && text[inside.clone()].ends_with(' ') && inside.len() > 2 {
                    inside = inside.start + 1..inside.end - 1;
                }
                kept.push(Kept::Code(at..end + run, inside));
                at = end + run;
            }
            _ => at += run,
        }
    }
    let links: Vec<_> = links(text).into_iter().map(Kept::Link).filter(|link| is_free(&kept, link)).collect();
    kept.extend(links);
    kept.sort_by_key(|kept| kept.whole().start);
    if emojis.is_empty() {
        return kept;
    }
    let called = |name: &str| emojis.iter().find(|emoji| emoji.name.eq_ignore_ascii_case(name));
    let names: Vec<_> = emoji::names(text, |name| called(name).is_some())
        .into_iter()
        .filter_map(|name| {
            let id = called(&text[name.start + 1..name.end - 1])?.id();
            Some(Kept::Emoji(name, id)).filter(|name| is_free(&kept, name))
        })
        .take(left.emojis.get())
        .collect();
    Left::take(&left.emojis, names.len());
    kept.extend(names);
    kept.sort_by_key(|kept| kept.whole().start);
    kept
}

/// Whether nothing of what's `kept` is where that one is.
fn is_free(kept: &[Kept], one: &Kept) -> bool {
    let next = kept.partition_point(|other| other.whole().end <= one.whole().start);
    kept.get(next).is_none_or(|other| one.whole().end <= other.whole().start)
}

struct Inline<'a> {
    text: &'a str,
    /// In order.
    kept: &'a [Kept],
    left: &'a Left,
    /// Up to where nothing closes a marker: for each of `*`, `_` and `~`, by
    /// how long it is.
    unclosed: [[usize; 3]; 3],
    spans: &'a mut Vec<Span>,
}

impl<'a> Inline<'a> {
    fn kept_at(&self, at: usize) -> Option<&'a Kept> {
        self.kept.binary_search_by_key(&at, |kept| kept.whole().start).ok().map(|found| &self.kept[found])
    }

    fn push(&mut self, text: &str, style: &Span) {
        self.spans.push(Span { text: text.to_owned(), ..style.clone() });
    }

    fn run(&mut self, range: Range<usize>, style: &Span) {
        let text = self.text;
        let mut at = range.start;
        let mut plain = at;
        while at < range.end {
            if let Some(kept) = self.kept_at(at)
                && kept.whole().end <= range.end
            {
                self.push(&text[plain..at], style);
                match kept {
                    Kept::Code(whole, inside) => {
                        self.push(&text[inside.clone()], &Span { code: true, ..style.clone() });
                        at = whole.end;
                    }
                    Kept::Link(link) => {
                        let address = text[link.clone()].to_owned();
                        self.push(&address, &Span { link: Some(address.clone()), ..style.clone() });
                        at = link.end;
                    }
                    Kept::Emoji(name, id) => {
                        self.push(&text[name.clone()], &Span { emoji: Some(id.clone()), ..style.clone() });
                        at = name.end;
                    }
                }
                plain = at;
                continue;
            }
            let character = text[at..].chars().next().unwrap_or_default();
            if character == '\\'
                && let Some(next) = text[at + 1..range.end].chars().next()
                && next.is_ascii_punctuation()
            {
                // A shrug, ¯\_(ツ)_/¯, is typed without thinking of Markdown:
                // the backslash stays, and still keeps the marker as it is.
                if !text[..at].ends_with('¯') {
                    self.push(&text[plain..at], style);
                    plain = at + 1;
                }
                at += 1 + next.len_utf8();
                continue;
            }
            if matches!(character, '*' | '_' | '~')
                && self.left.spans.get() > 0
                && let Some((length, close)) = self.closing(at, range.end, character)
            {
                Left::take(&self.left.spans, 1);
                self.push(&text[plain..at], style);
                let mut inner = style.clone();
                match (character, length) {
                    ('~', _) => inner.strike = true,
                    (_, 1) => inner.italic = true,
                    (_, 2) => inner.bold = true,
                    _ => (inner.bold, inner.italic) = (true, true),
                }
                self.run(at + length..close, &inner);
                at = close + length;
                plain = at;
                continue;
            }
            if matches!(character, '*' | '_' | '~') {
                // Not a marker: the whole run stays as typed.
                at += text[at..range.end].chars().take_while(|c| *c == character).count();
                continue;
            }
            at += character.len_utf8();
        }
        self.push(&text[plain..range.end], style);
    }

    /// Whether the run of `marker` at `at` opens something closed before
    /// `end` on the same line: its length, and where the closing run starts.
    fn closing(&mut self, at: usize, end: usize, marker: char) -> Option<(usize, usize)> {
        let text = self.text;
        let length = text[at..end].chars().take_while(|c| *c == marker).count();
        let (kind, fits) = match marker {
            '*' => (0, length <= 3),
            '_' => (1, length <= 3),
            _ => (2, length <= 2),
        };
        let before = text[..at].chars().next_back();
        let after = text[at + length..end].chars().next();
        // At the start of a word, with something in it.
        if !fits || before.is_some_and(|c| c.is_alphanumeric() || c == marker) || after.is_none_or(char::is_whitespace)
        {
            return None;
        }
        // One before it has looked already.
        if at < self.unclosed[kind][length - 1] {
            return None;
        }
        let mut search = at + length;
        while search < end {
            if let Some(kept) = self.kept_at(search) {
                if kept.whole().end > end {
                    break;
                }
                search = kept.whole().end;
                continue;
            }
            let character = text[search..].chars().next()?;
            if character == '\n' {
                break;
            }
            if character == '\\' {
                search += 1 + text[search + 1..].chars().next().map_or(0, char::len_utf8);
                continue;
            }
            if character == marker {
                let run = text[search..end].chars().take_while(|c| *c == marker).count();
                let before = text[..search].chars().next_back();
                let after = text[search + run..].chars().next();
                // At the end of a word, closing the same kind.
                if run == length
                    && before.is_some_and(|c| !c.is_whitespace())
                    && after.is_none_or(|c| !c.is_alphanumeric())
                {
                    return Some((length, search));
                }
                search += run;
                continue;
            }
            search += character.len_utf8();
        }
        self.unclosed[kind][length - 1] = search;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_without_markers_stays_as_it_is() {
        for text in [
            "",
            " ",
            "hello",
            "two\nlines",
            "two\n\nparagraphs\n",
            "\n",
            "  led in",
            "trailing  ",
            "a > b",
            "1 - 2 - 3",
            "https://example.com/a-b?c=d",
            "3.5 km",
            "Ünïcödé 🎉",
            "tab\there",
            "\r\nfrom Windows\r\n",
            "#tag @bob",
        ] {
            assert_eq!(plain(text), without_markers(text), "{text:?}");
            assert_eq!(plain(text), text);
        }
        for text in ["> quoted", "- item", "1. first", "* item", "one\n> two", "*bold*", "a_b_c", "\\*", "`code`"] {
            assert_eq!(plain(text), without_markers(text), "{text:?}");
        }
    }

    #[test]
    fn a_name_counts_only_as_a_word() {
        for text in ["@bob", "hey @Bob, look", "(@bob)", "ok @bob.", "@bobby and @bob", "@bob... hm"] {
            assert!(!mentions(text, "bob").is_empty(), "{text}");
        }
        for text in ["bob", "@bobby", "me@bob", "@bob_2", "@bob.smith", "@ bob", "@bo", "é@"] {
            assert!(mentions(text, "bob").is_empty(), "{text}");
        }
    }

    #[test]
    fn people_are_marked() {
        let people = ["bob".to_owned(), "mia.k".to_owned()];
        let mention = |text: &str| Span { mention: true, ..span(text) };
        assert_eq!(
            format_for("hi @Bob and @mia.k, not @sam or `@bob`", &people, &[]),
            [Block::Paragraph(vec![
                span("hi "),
                mention("@Bob"),
                span(" and "),
                mention("@mia.k"),
                span(", not @sam or "),
                Span { code: true, ..span("@bob") },
            ])]
        );
        let Block::Paragraph(bold) = &format_for("**ask @bob**", &people, &[])[0] else { panic!() };
        assert_eq!(bold, &[Span { bold: true, ..span("ask ") }, Span { bold: true, ..mention("@bob") }]);
    }

    fn emoji(name: &str, hash: u8) -> CustomEmoji {
        CustomEmoji::called(name.into(), &hex::encode([hash; 32]))
    }

    #[test]
    fn emoji_that_somebody_made_are_marked() {
        let emojis = [emoji("toast", 1), emoji("bob_hat", 2), emoji("http", 3)];
        let marked = |text: &str| match format_for(text, &["bob".into()], &emojis).as_slice() {
            [Block::Paragraph(spans)] => spans.clone(),
            other => panic!("{other:?}"),
        };
        let toast = |text: &str| Span { emoji: Some("01".repeat(32)), ..span(text) };
        let hat = Span { emoji: Some("02".repeat(32)), ..span(":bob_hat:") };
        assert_eq!(
            marked("a :toast:, :Toast: and :fire:"),
            [span("a "), toast(":toast:"), span(", "), toast(":Toast:"), span(" and :fire:")]
        );
        // Each is one of its own, also next to each other.
        assert_eq!(marked(":toast::toast::bob_hat:"), [toast(":toast:"), toast(":toast:"), hat.clone()]);
        let code = |text: &str| Span { code: true, ..span(text) };
        assert_eq!(marked(":toast:`a`:toast:"), [toast(":toast:"), code("a"), toast(":toast:")]);
        assert_eq!(
            marked("**:toast: _:bob_hat:_**"),
            [
                Span { bold: true, ..toast(":toast:") },
                Span { bold: true, ..span(" ") },
                Span { bold: true, italic: true, ..hat }
            ]
        );
        // Not in code, nor in a link.
        assert_eq!(marked("`https://b.example :toast:`:toast:"), [code("https://b.example :toast:"), toast(":toast:")]);
        for text in ["`:toast:`", "https://example.com/:toast:/", "a:http://example.com", "\\:toast"] {
            assert!(marked(text).iter().all(|span| span.emoji.is_none()), "{text}");
        }
        for block in format_for("> :toast:\n- :toast:", &[], &emojis) {
            let (Block::Quote(spans) | Block::Item { spans, .. }) = block else { panic!("{block:?}") };
            assert_eq!(spans, [toast(":toast:")]);
        }
        assert_eq!(format("a :toast:"), [Block::Paragraph(vec![span("a :toast:")])]);
    }

    fn span(text: &str) -> Span {
        Span { text: text.into(), ..Default::default() }
    }

    fn one(text: &str) -> Vec<Span> {
        match format(text).as_slice() {
            [Block::Paragraph(spans)] => spans.clone(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn styles() {
        assert_eq!(
            one("a **b** *c* _d_ ~~e~~ `f`"),
            [
                span("a "),
                Span { bold: true, ..span("b") },
                span(" "),
                Span { italic: true, ..span("c") },
                span(" "),
                Span { italic: true, ..span("d") },
                span(" "),
                Span { strike: true, ..span("e") },
                span(" "),
                Span { code: true, ..span("f") },
            ]
        );
        assert_eq!(one("***x***"), [Span { bold: true, italic: true, ..span("x") }]);
        assert_eq!(
            one("**a _b_**"),
            [Span { bold: true, ..span("a ") }, Span { bold: true, italic: true, ..span("b") }]
        );
    }

    #[test]
    fn what_never_closes_keeps_nothing_else_from_it() {
        let italic = |text: &str| Span { italic: true, ..span(text) };
        for (text, spans) in [
            ("*a\n*b*", vec![span("*a\n"), italic("b")]),
            ("**a *b* c", vec![span("**a "), italic("b"), span(" c")]),
            ("_a *b* c", vec![span("_a "), italic("b"), span(" c")]),
            ("*a **b* **c**", vec![italic("a **b"), span(" "), Span { bold: true, ..span("c") }]),
            ("*a *b `c", vec![span("*a *b `c")]),
            ("~a ~~b c~", vec![Span { strike: true, ..span("a ~~b c") }]),
            ("_a *b_ *c_ d*", vec![italic("a *b"), span(" "), italic("c_ d")]),
        ] {
            assert_eq!(one(text), spans, "{text}");
        }
    }

    #[test]
    fn what_is_too_much_stays_as_typed() {
        let spans = one(&"*a* ".repeat(MOST_SPANS + 2));
        assert_eq!(spans.iter().filter(|span| span.italic).count(), MOST_SPANS);
        assert_eq!(spans.last(), Some(&span(" *a* *a* ")));
        // Whatever it is that looks different, all through a message.
        let text = "- https://a.example\n`b` @bob @bob\n".repeat(MOST_BLOCKS);
        let blocks = format_for(&text, &["bob".into()], &[]);
        let spans = blocks.iter().flat_map(|block| match block {
            Block::Paragraph(spans) | Block::Item { spans, .. } => spans.as_slice(),
            _ => panic!("{block:?}"),
        });
        let (mut links, mut codes, mut people) = (0, 0, 0);
        for span in spans {
            links += usize::from(span.link.is_some());
            codes += usize::from(span.code);
            people += usize::from(span.mention);
        }
        assert_eq!((links, codes, people), (MOST_BLOCKS, MOST_BLOCKS, MOST_SPANS - 2 * MOST_BLOCKS));

        for text in [":toast: ", "- :toast:\n", ":toast:", "`https://b.example :toast:` :toast: "] {
            let blocks = format_for(&text.repeat(MOST_EMOJIS + 2), &[], &[emoji("toast", 1)]);
            assert_eq!(format!("{blocks:?}").matches("emoji: Some").count(), MOST_EMOJIS, "{text}");
        }

        let mut blocks = format(&"- a\n".repeat(MOST_BLOCKS + 2));
        assert_eq!(blocks.pop(), Some(Block::Paragraph(vec![span("- a\n- a\n")])));
        assert_eq!(blocks.len(), MOST_BLOCKS);
        for text in ["a\n> b\n", "> a\nb\n", "- a\n> b\n", "```\na\n```\nb\n"] {
            let blocks = format(&text.repeat(MOST_BLOCKS));
            assert!(blocks.len() <= MOST_BLOCKS + 2, "{text:?}: {}", blocks.len());
            let words = |spans: &[Span]| spans.iter().map(|span| span.text.as_str()).collect::<String>();
            let all: String = blocks
                .iter()
                .map(|block| match block {
                    Block::Paragraph(spans) | Block::Quote(spans) | Block::Item { spans, .. } => words(spans),
                    Block::Code(text) => text.clone(),
                })
                .collect();
            assert_eq!((all.matches('a').count(), all.matches('b').count()), (MOST_BLOCKS, MOST_BLOCKS), "{text:?}");
        }
    }

    /// Whatever somebody writes: nobody's app is held up by it.
    #[test]
    fn the_longest_ones_take_no_time() {
        let full = |part: &str| part.repeat(crate::MAX_TEXT_SIZE / part.len());
        let began = std::time::Instant::now();
        for text in [
            full("*a "),
            full("***a **b *c ~~d ~e "),
            full("*a `b` "),
            full("*a https://b.example "),
            full("`a` https://b.example "),
            full("*a_"),
            full("\\*"),
            full("```a b\n"),
            full("@bob "),
            full("- *a\n"),
            full(":ab:"),
            full("*a :ab: "),
            full(":ab: https://b.example `:ab:` "),
            "*a ".repeat(10_000) + &"b* ".repeat(10_000),
            "https://a.example/".to_owned() + &")".repeat(65_000),
        ] {
            format_for(&text, &["bob".into()], &[emoji("ab", 1)]);
            emoji::few(&text, &["ab".into()]);
            plain(&text);
            // (Half a second for all of them here, but a computer may be busy.)
            assert!(began.elapsed() < std::time::Duration::from_secs(30), "{:.40}", text);
        }
    }

    #[test]
    fn leaves_ordinary_text_alone() {
        for text in [
            "snake_case_name",
            "2*3*4 = 24",
            "a * b * c",
            "so *not closed",
            "**",
            "_",
            "price: $5 ~ $6",
            "half_done_",
            "**across\nlines**",
            "C:\\Users\\me",
            "¯\\_(ツ)_/¯",
            "``",
        ] {
            assert_eq!(plain(text), text, "{text}");
        }
    }

    #[test]
    fn code_keeps_markers() {
        assert_eq!(one("`a*b*c`"), [Span { code: true, ..span("a*b*c") }]);
        assert_eq!(one("`` a`b ``"), [Span { code: true, ..span("a`b") }]);
        assert_eq!(one("\\`not code\\`"), [span("`not code`")]);
    }

    #[test]
    fn links_keep_their_underscores() {
        let link = "https://a.example/x_y_z";
        assert_eq!(one(&format!("see {link}")), [span("see "), Span { link: Some(link.into()), ..span(link) }]);
        assert_eq!(one(&format!("**{link}**")), [Span { bold: true, link: Some(link.into()), ..span(link) }]);
        assert_eq!(one("`https://a.example`"), [Span { code: true, ..span("https://a.example") }]);
        let code = |text: &str| Span { code: true, ..span(text) };
        assert_eq!(
            one(&format!("`a`{link}`b`")),
            [code("a"), Span { link: Some(link.into()), ..span(link) }, code("b")]
        );
    }

    #[test]
    fn escapes() {
        assert_eq!(one("\\*not\\*"), [span("*not*")]);
        assert_eq!(plain("\\- not a list"), "- not a list");
    }

    #[test]
    fn blocks() {
        let text = "hi\n> quoted\n> more\n- one\n  * two\n3. three\n```rust\nlet x = *y*;\n```\nbye";
        assert_eq!(
            format(text),
            [
                Block::Paragraph(vec![span("hi")]),
                Block::Quote(vec![span("quoted\nmore")]),
                Block::Item { marker: "•".into(), indent: 0, spans: vec![span("one")] },
                Block::Item { marker: "•".into(), indent: 1, spans: vec![span("two")] },
                Block::Item { marker: "3.".into(), indent: 0, spans: vec![span("three")] },
                Block::Code("let x = *y*;".into()),
                Block::Paragraph(vec![span("bye")]),
            ]
        );
        assert_eq!(format("```a b```"), [Block::Code("a b".into())]);
        assert_eq!(format("```\nunclosed"), [Block::Paragraph(vec![span("```\nunclosed")])]);
        assert_eq!(format("```\nx\ny```"), [Block::Code("x\ny".into())]);
    }

    #[test]
    fn plain_text() {
        assert_eq!(plain("**Hi** _there_\n- one\n> q"), "Hi there\n• one\nq");
        assert_eq!(plain("line one\n\nline three"), "line one\n\nline three");
    }
}
