//! Selecting text across messages. GTK's labels can each select only their
//! own text, so the conversation keeps the selection itself and colours it
//! in on each label.

use gtk::pango;

use crate::emojis::Said;

/// A place in the conversation: a message, and how far into its text (bytes).
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub message: String,
    pub at: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Selection {
    /// Where it started.
    pub anchor: Spot,
    /// Where the pointer is.
    pub head: Spot,
}

/// One message's share of what's copied.
pub struct Piece {
    pub name: String,
    pub time: String,
    /// The first of a run from one person.
    pub heading: bool,
    pub text: String,
}

/// What lands on the clipboard: just the text from a single message, or who
/// said what and when from several.
pub fn copied(pieces: &[Piece]) -> String {
    if let [piece] = pieces {
        return piece.text.clone();
    }
    let mut lines: Vec<String> = Vec::new();
    for (index, piece) in pieces.iter().enumerate() {
        if index == 0 || piece.heading {
            if index > 0 {
                lines.push(String::new());
            }
            lines.push(if piece.name.is_empty() {
                piece.time.clone()
            } else {
                format!("{}, {}", piece.name, piece.time)
            });
        }
        lines.push(piece.text.clone());
    }
    lines.join("\n")
}

/// The nearest place at or before `at` that's between two characters.
pub fn boundary(text: &str, at: usize) -> usize {
    let at = at.min(text.len());
    (0..=at).rev().find(|at| text.is_char_boundary(*at)).unwrap_or(0)
}

/// How far into a label's text a point (in the label's coordinates) is.
pub fn index_at(label: &gtk::Label, x: f64, y: f64) -> usize {
    let layout = label.layout();
    let (left, top) = label.layout_offsets();
    let (x, y) = (x - f64::from(left), y - f64::from(top));
    let text = layout.text();
    if y < 0.0 {
        return 0;
    }
    if y >= f64::from(layout.pixel_size().1) {
        return text.len();
    }
    let scale = f64::from(pango::SCALE);
    let (_, index, trailing) = layout.xy_to_index((x * scale) as i32, (y * scale) as i32);
    let index = boundary(&text, index.max(0) as usize);
    index + text[index..].chars().take(trailing.max(0) as usize).map(char::len_utf8).sum::<usize>()
}

/// The link under a point (in the label's coordinates).
pub fn link_at(label: &gtk::Label, x: f64, y: f64) -> Option<String> {
    let layout = label.layout();
    let (left, top) = label.layout_offsets();
    let scale = f64::from(pango::SCALE);
    let (inside, index, _) =
        layout.xy_to_index(((x - f64::from(left)) * scale) as i32, ((y - f64::from(top)) * scale) as i32);
    let text = layout.text();
    let link = tether_core::links(&text).into_iter().find(|link| inside && link.contains(&(index.max(0) as usize)))?;
    Some(text[link].to_owned())
}

/// The word around `at`, or the single character there.
pub fn word(text: &str, at: usize) -> (usize, usize) {
    let at = boundary(text, at);
    let inside = |character: char| character.is_alphanumeric() || matches!(character, '_' | '\'' | '’');
    let start = text[..at].char_indices().rev().take_while(|(_, c)| inside(*c)).last().map_or(at, |(index, _)| index);
    let end = at + text[at..].chars().take_while(|c| inside(*c)).map(char::len_utf8).sum::<usize>();
    if start == end { (at, at + text[at..].chars().next().map_or(0, char::len_utf8)) } else { (start, end) }
}

/// Take a label's attributes away. GTK mixes them into a formatted label's own
/// styling, where taking them away doesn't reach: start again from the markup.
pub fn plain_again(label: &gtk::Label) {
    let formatted = label.uses_markup() && label.attributes().is_some();
    label.set_attributes(None);
    if formatted {
        let markup = label.label();
        label.set_label("");
        label.set_markup(&markup);
    }
}

/// Colour in part of a label, or nothing.
pub fn highlight(label: &gtk::Label, part: Option<(usize, usize)>) {
    let said = Said::of(label);
    let Some((start, end)) = part.filter(|(start, end)| start < end) else {
        return said.map_or_else(|| plain_again(label), |said| said.mark(None));
    };
    let color = crate::look::mine().line();
    let channel = |value: f32| (value * 65535.0) as u16;
    let attributes = pango::AttrList::new();
    let add = |mut attribute: pango::Attribute| {
        attribute.set_start_index(start as u32);
        attribute.set_end_index(end as u32);
        attributes.insert(attribute);
    };
    add(pango::AttrColor::new_background(channel(color.red()), channel(color.green()), channel(color.blue())).into());
    add(pango::AttrInt::new_background_alpha(channel(0.35)).into());
    if let Some(said) = said {
        return said.mark(Some(attributes));
    }
    plain_again(label);
    label.set_attributes(Some(&attributes));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(name: &str, heading: bool, text: &str) -> Piece {
        Piece { name: name.into(), time: "8:21 PM".into(), heading, text: text.into() }
    }

    #[test]
    fn copies_who_said_what() {
        assert_eq!(copied(&[piece("ann", true, "hey")]), "hey");
        assert_eq!(
            copied(&[piece("ann", false, "hey"), piece("ann", false, "you"), piece("bob", true, "hi")]),
            "ann, 8:21 PM\nhey\nyou\n\nbob, 8:21 PM\nhi"
        );
    }

    #[test]
    fn words() {
        assert_eq!(word("say héllo, ok", 6), (4, 10));
        assert_eq!(word("a, b", 1), (0, 1));
        assert_eq!(word("", 0), (0, 0));
        assert_eq!(word("😀 x", 2), (0, 4));
    }
}
