//! Emoji by name: what `:smi` could be while it's written, and `:fire:` once
//! it is. The names people know from other chat apps come first, then
//! everything GTK knows for its own emoji chooser.

use std::sync::OnceLock;

use gtk::{gio, glib, glib::clone, prelude::*};

use crate::dialogs;

/// The usual ones, the most used first, each with its names.
const USUAL: &str = include_str!("../../data/emoji.txt");
/// GTK's own, in English whatever the language: that's what the names are in.
const KNOWN: &str = "/org/gtk/libgtk/emoji/en.data";
/// Where GTK's chooser keeps the ones used last; those chosen here join them.
const RECENT: (&str, &str) = ("org.gtk.gtk4.Settings.EmojiChooser", "recently-used-emoji");
/// As many as GTK keeps.
const KEPT: usize = 21;

/// An emoji as GTK writes it down: its characters, name, the name and
/// keywords in English and translated, and what group it's in.
type Known = (Vec<u32>, String, String, Vec<String>, Vec<String>, u32);

#[derive(Default)]
struct Emoji {
    text: String,
    /// The first is the one that's shown.
    names: Vec<String>,
    /// Its place among the usual ones.
    usual: Option<usize>,
    /// What it's called and what it has to do with.
    words: Vec<String>,
    keywords: Vec<String>,
    known: Option<Known>,
}

/// GTK's chooser on that button, for what's written there.
pub fn chooser_for(input: &gtk::TextView, button: &gtk::Button) -> gtk::EmojiChooser {
    let chooser = gtk::EmojiChooser::new();
    chooser.set_position(gtk::PositionType::Top);
    chooser.set_halign(gtk::Align::End);
    chooser.connect_emoji_picked(clone!(
        #[weak]
        input,
        move |_, emoji| {
            let text = input.buffer();
            text.begin_user_action();
            text.delete_selection(true, true);
            text.insert_interactive_at_cursor(emoji, true);
            text.end_user_action();
        }
    ));
    chooser.connect_closed(clone!(
        #[weak]
        input,
        move |_| {
            // Once GTK has given the button its turn.
            glib::idle_add_local_once(move || {
                input.grab_focus();
            });
        }
    ));
    chooser.set_parent(button);
    button.connect_destroy(clone!(
        #[weak]
        chooser,
        move |_| chooser.unparent()
    ));
    chooser
}

/// GTK's chooser marks its last tab as it opens, since nothing in it has a
/// place yet. Have it look again once everything does.
pub fn mark_tab(chooser: &gtk::EmojiChooser) {
    for list in dialogs::viewports(chooser.upcast_ref()) {
        list.add_tick_callback(|list, _| {
            let Some(scrolled) = list.vadjustment() else { return glib::ControlFlow::Break };
            if list.is_mapped() && scrolled.upper() <= scrolled.page_size() {
                return glib::ControlFlow::Continue;
            }
            scrolled.emit_by_name::<()>("value-changed", &[]);
            glib::ControlFlow::Break
        });
    }
}

/// The characters, in the ordinary colour. GTK leaves places for skin colours
/// (the lightest, or 0).
fn text_of(characters: &[u32]) -> String {
    let characters = characters.iter().filter(|character| **character != 0x1F3FB);
    characters.filter_map(|character| char::from_u32(if *character == 0 { 0xFE0F } else { *character })).collect()
}

/// To compare them: with or without the mark for a picture it's the same one.
fn bare(text: &str) -> String {
    text.chars().filter(|letter| *letter != '\u{FE0F}').collect()
}

fn all() -> &'static [Emoji] {
    static ALL: OnceLock<Vec<Emoji>> = OnceLock::new();
    ALL.get_or_init(|| {
        let known = gio::resources_lookup_data(KNOWN, gio::ResourceLookupFlags::NONE)
            .ok()
            .map(|bytes| glib::Variant::from_bytes::<Vec<Known>>(&bytes))
            .filter(|known| known.is_normal_form())
            .and_then(|known| known.get::<Vec<Known>>())
            .unwrap_or_default();
        gather(USUAL, known)
    })
}

fn gather(usual: &str, known: Vec<Known>) -> Vec<Emoji> {
    let mut all: Vec<Emoji> = known
        .into_iter()
        .map(|known| {
            let name = known.1.to_lowercase();
            Emoji {
                text: text_of(&known.0),
                names: vec![name.replace([' ', '-'], "_").replace([':', '’', '\'', ','], "")],
                usual: None,
                words: name.split([' ', '-', ':']).map(str::to_owned).collect(),
                keywords: known.3.iter().map(|word| word.to_lowercase()).collect(),
                known: Some(known),
            }
        })
        .collect();
    for (place, line) in usual.lines().enumerate() {
        let mut words = line.split_whitespace();
        let Some(text) = words.next() else { continue };
        let names: Vec<String> = words.map(str::to_owned).collect();
        match all.iter_mut().find(|emoji| bare(&emoji.text) == bare(text)) {
            Some(emoji) => {
                emoji.usual = Some(place);
                emoji.names.splice(0..0, names);
            }
            None => all.push(Emoji { text: text.to_owned(), names, usual: Some(place), ..Emoji::default() }),
        }
    }
    all
}

/// The emoji `written` could be the start of, the likeliest first, each with
/// its name: at most `most`.
pub fn find(written: &str, most: usize) -> Vec<(String, String)> {
    among(all(), written, &recent(), most)
}

fn among(all: &[Emoji], written: &str, recent: &[String], most: usize) -> Vec<(String, String)> {
    let written = written.to_lowercase();
    let starts = |word: &String| word.starts_with(&written);
    let mut found: Vec<_> = all
        .iter()
        .filter_map(|emoji| {
            let usual = emoji.usual.is_some();
            let near = if usual && emoji.names.contains(&written) {
                0
            } else if usual && emoji.names.iter().any(starts) {
                1
            } else if emoji.names.iter().any(starts) || emoji.keywords.contains(&written) {
                2
            } else if emoji.words.iter().any(starts) {
                3
            } else if emoji.keywords.iter().any(starts) {
                4
            } else {
                return None;
            };
            let used = recent.iter().position(|text| *text == bare(&emoji.text)).unwrap_or(usize::MAX);
            Some(((near > 0, used, near, emoji.usual.unwrap_or(usize::MAX)), emoji))
        })
        .collect();
    found.sort_by_key(|(order, _)| *order);
    // The name that fits what's written.
    let name = |emoji: &Emoji| emoji.names.iter().find(|name| starts(name)).unwrap_or(&emoji.names[0]).clone();
    found.into_iter().take(most).map(|(_, emoji)| (emoji.text.clone(), name(emoji))).collect()
}

/// The emoji with exactly that name.
pub fn named(name: &str) -> Option<String> {
    let name = name.to_lowercase();
    let mut called = all().iter().filter(|emoji| emoji.names.contains(&name));
    let first = called.next()?;
    Some(called.find(|emoji| emoji.usual.is_some()).filter(|_| first.usual.is_none()).unwrap_or(first).text.clone())
}

fn settings() -> Option<gio::Settings> {
    let schema = gio::SettingsSchemaSource::default()?.lookup(RECENT.0, true)?;
    // Older versions of GTK keep them differently.
    let kept =
        schema.has_key(RECENT.1) && schema.key(RECENT.1).value_type() == Vec::<(Known, u32)>::static_variant_type();
    kept.then(|| gio::Settings::new(RECENT.0))
}

/// The ones used last, without marks (see [`bare`]).
fn recent() -> Vec<String> {
    let kept = settings().and_then(|settings| settings.value(RECENT.1).get::<Vec<(Known, u32)>>());
    kept.unwrap_or_default().iter().map(|(known, _)| bare(&text_of(&known.0))).collect()
}

/// It was used just now.
pub fn used(text: &str) {
    let known = all().iter().find(|emoji| emoji.text == text).and_then(|emoji| emoji.known.clone());
    let (Some(known), Some(settings)) = (known, settings()) else { return };
    let mut kept = settings.value(RECENT.1).get::<Vec<(Known, u32)>>().unwrap_or_default();
    kept.retain(|(other, _)| other.0 != known.0);
    kept.insert(0, (known, 0));
    kept.truncate(KEPT);
    if let Err(error) = settings.set_value(RECENT.1, &kept.to_variant()) {
        tracing::info!("couldn't remember an emoji: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(characters: &[u32], name: &str, keywords: &[&str]) -> Known {
        let keywords: Vec<String> = keywords.iter().map(|word| (*word).to_owned()).collect();
        (characters.to_vec(), name.into(), name.into(), keywords.clone(), keywords, 0)
    }

    fn some() -> Vec<Emoji> {
        gather(
            USUAL,
            vec![
                known(&[0x1F60A], "smiling face with smiling eyes", &["blush", "happy", "smile"]),
                known(&[0x1F923], "rolling on the floor laughing", &["joy", "lol", "rofl"]),
                known(&[0x1F602], "face with tears of joy", &["joy", "lol", "tear"]),
                known(&[0x1F525], "fire", &["burn", "flame", "hot", "lit"]),
                known(&[0x1F692], "fire engine", &["truck"]),
                known(&[0x2764, 0], "red heart", &["love"]),
                known(&[0x1F44B, 0x1F3FB], "waving hand", &["bye", "hello", "wave"]),
                known(&[0x1F1F3, 0x1F1F1], "flag: Netherlands", &["flag"]),
            ],
        )
    }

    fn first(written: &str) -> Vec<String> {
        among(&some(), written, &[], 3).into_iter().map(|(emoji, _)| emoji).collect()
    }

    #[test]
    fn the_usual_ones_come_first() {
        assert_eq!(first("smi"), ["🥰", "😊", "😄"], "by how much they're used");
        assert_eq!(first("smile")[0], "😄", "its very name");
        assert_eq!(first("joy"), ["😂", "🕹️", "🤣"]);
        assert_eq!(first("fire"), ["🔥", "🧨", "🚒"]);
        assert_eq!(first("lol")[..2], ["😂", "🤣"], "by what it has to do with");
        assert_eq!(first("nether"), ["🇳🇱"]);
        assert_eq!(first("SOB"), ["😭"]);
        assert!(first("qqq").is_empty());
        // In the ordinary colour, and with the mark that makes it a picture.
        assert_eq!(among(&some(), "wav", &[], 1), [("👋".to_owned(), "wave".to_owned())]);
        assert_eq!(among(&some(), "heart", &[], 1), [("❤\u{FE0F}".to_owned(), "heart".to_owned())]);
    }

    #[test]
    fn those_used_last_come_before_others() {
        let recent = [bare("😊")];
        let found = among(&some(), "smi", &recent, 2);
        assert_eq!(found[0], ("😊".to_owned(), "smiling_face_with_smiling_eyes".to_owned()));
        // But not before the one that's named so.
        assert_eq!(among(&some(), "smile", &recent, 1)[0].0, "😄");
    }

    #[test]
    fn every_usual_one_is_an_emoji_with_names_of_its_own() {
        let mut names = std::collections::HashSet::new();
        for line in USUAL.lines() {
            let (emoji, called) = line.split_once(' ').expect(line);
            assert!(crate::words::formatted(emoji, &[]).is_some(), "{emoji} is shown big on its own");
            for name in called.split(' ') {
                assert!(names.insert(name), "{name} twice");
                assert_eq!(crate::words::emoji_before(&format!(":{name}")), (name.len() > 1).then_some(name));
            }
        }
    }
}
