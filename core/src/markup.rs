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

use std::ops::Range;

use crate::link::links;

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
    let lines: Vec<&str> = text.split('\n').collect();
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
        let line = lines[index];
        if let Some((code, next)) = fence(&lines, index) {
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

/// The text, formatted, with the `@username`s of these people marked.
pub fn format_for(text: &str, people: &[String]) -> Vec<Block> {
    let mut blocks = format(text);
    if !people.is_empty() && text.contains('@') {
        for block in &mut blocks {
            match block {
                Block::Paragraph(spans) | Block::Quote(spans) | Block::Item { spans, .. } => {
                    *spans = std::mem::take(spans).into_iter().flat_map(|span| mark(span, people)).collect();
                }
                Block::Code(_) => {}
            }
        }
    }
    blocks
}

/// One span, cut up where it mentions someone.
fn mark(span: Span, people: &[String]) -> Vec<Span> {
    if span.code || span.link.is_some() {
        return vec![span];
    }
    let mut found: Vec<Range<usize>> = people.iter().flat_map(|name| mentions(&span.text, name)).collect();
    if found.is_empty() {
        return vec![span];
    }
    found.sort_by_key(|range| range.start);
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
/// Unclosed, it isn't one.
fn fence(lines: &[&str], start: usize) -> Option<(String, usize)> {
    let opening = lines[start].trim_start().strip_prefix("```")?;
    // All on one line: ```like this```.
    if let Some(inside) = opening.strip_suffix("```")
        && !inside.trim().is_empty()
        && !inside.contains("```")
    {
        return Some((inside.to_owned(), start + 1));
    }
    if opening.contains("```") {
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

/// What can't hold markers: code and links.
enum Kept {
    Code(Range<usize>, Range<usize>),
    Link(Range<usize>),
}

impl Kept {
    fn whole(&self) -> &Range<usize> {
        match self {
            Self::Code(whole, _) | Self::Link(whole) => whole,
        }
    }
}

fn inline(text: &str) -> Vec<Span> {
    let kept = kept(text);
    let mut spans = Vec::new();
    Inline { text, kept: &kept, spans: &mut spans }.run(0..text.len(), &Span::default());
    // Neighbours alike are one.
    let mut merged: Vec<Span> = Vec::new();
    for span in spans.into_iter().filter(|span| !span.text.is_empty()) {
        match merged.last_mut() {
            Some(last)
                if Span { text: String::new(), ..last.clone() } == Span { text: String::new(), ..span.clone() } =>
            {
                last.text += &span.text
            }
            _ => merged.push(span),
        }
    }
    merged
}

fn kept(text: &str) -> Vec<Kept> {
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
    let code: Vec<Range<usize>> = kept.iter().map(|kept| kept.whole().clone()).collect();
    for link in links(text) {
        if !code.iter().any(|code| code.start < link.end && link.start < code.end) {
            kept.push(Kept::Link(link));
        }
    }
    kept.sort_by_key(|kept| kept.whole().start);
    kept
}

struct Inline<'a> {
    text: &'a str,
    kept: &'a [Kept],
    spans: &'a mut Vec<Span>,
}

impl<'a> Inline<'a> {
    fn kept_at(&self, at: usize) -> Option<&'a Kept> {
        self.kept.iter().find(|kept| kept.whole().start == at)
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
                && let Some((length, close)) = self.closing(at, range.end, character)
            {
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
    fn closing(&self, at: usize, end: usize, marker: char) -> Option<(usize, usize)> {
        let text = self.text;
        let length = text[at..end].chars().take_while(|c| *c == marker).count();
        let fits = match marker {
            '~' => length <= 2,
            _ => length <= 3,
        };
        let before = text[..at].chars().next_back();
        let after = text[at + length..end].chars().next();
        // At the start of a word, with something in it.
        if !fits || before.is_some_and(|c| c.is_alphanumeric() || c == marker) || after.is_none_or(char::is_whitespace)
        {
            return None;
        }
        let mut search = at + length;
        while search < end {
            if let Some(kept) = self.kept_at(search) {
                if kept.whole().end > end {
                    return None;
                }
                search = kept.whole().end;
                continue;
            }
            let character = text[search..].chars().next()?;
            if character == '\n' {
                return None;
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
            format_for("hi @Bob and @mia.k, not @sam or `@bob`", &people),
            [Block::Paragraph(vec![
                span("hi "),
                mention("@Bob"),
                span(" and "),
                mention("@mia.k"),
                span(", not @sam or "),
                Span { code: true, ..span("@bob") },
            ])]
        );
        let Block::Paragraph(bold) = &format_for("**ask @bob**", &people)[0] else { panic!() };
        assert_eq!(bold, &[Span { bold: true, ..span("ask ") }, Span { bold: true, ..mention("@bob") }]);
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
