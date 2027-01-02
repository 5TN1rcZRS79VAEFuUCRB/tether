//! How loud somebody's voice plays and the sound of the screen they share, in
//! one popover: nobody looks for one of them on another tile.

use std::{cell::RefCell, collections::HashSet, rc::Rc};

use gtk::{
    glib::{self, clone},
    prelude::*,
};

use super::volume;
use crate::{
    look::{self, Hue, Wheel},
    zoom::px,
};

const WIDE: i32 = 250;

/// Something in the call that can be turned up or down.
#[derive(Clone, PartialEq)]
pub struct Sound {
    pub identity: String,
    /// Not their voice, but that of the screen they share.
    pub screen: bool,
    /// Whose it is.
    pub name: String,
    pub hue: Hue,
}

impl Sound {
    pub fn level(&self) -> f64 {
        volume::get(&self.identity, self.screen)
    }

    /// What sets it.
    pub fn title(&self) -> &'static str {
        if self.screen { "Stream Volume" } else { "Volume" }
    }

    /// The same for a screen reader.
    pub fn label(&self) -> String {
        format!("{} for {}", self.title(), self.name)
    }

    /// Whose volume that is. All their devices have the same.
    fn whose(&self) -> (&str, bool) {
        (volume::person(&self.identity), self.screen)
    }
}

/// What's set in one place: `first`, then what else is theirs, as somebody has
/// a voice and a screen they share. And where nobody else is in sight,
/// `everybody` after that.
pub fn together(mut there: Vec<Sound>, first: (&str, bool), everybody: bool) -> Vec<Sound> {
    let first = (volume::person(first.0), first.1);
    let place = |sound: &Sound| match sound.whose() {
        whose if whose == first => 0,
        (person, _) if person == first.0 => 1,
        _ => 2,
    };
    there.retain(|sound| everybody || place(sound) < 2);
    there.sort_by_key(place);
    let mut known = HashSet::new();
    there.retain(|sound| {
        let (person, screen) = sound.whose();
        known.insert((person.to_owned(), screen))
    });
    there
}

/// Told about what was set, and how loud it is now.
type Changed = Rc<dyn Fn(&Sound, f64)>;

pub struct Mixer {
    pub popover: gtk::Popover,
    list: gtk::Box,
    rows: RefCell<Vec<Row>>,
    changed: Changed,
}

struct Row {
    sound: Sound,
    whole: gtk::Box,
    scale: gtk::Scale,
}

impl Mixer {
    /// It gets as high as `most`, and scrolls from there on.
    pub fn new(sounds: Vec<Sound>, most: i32, changed: impl Fn(&Sound, f64) + 'static) -> Self {
        let list = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(px(12)).build();
        list.add_css_class("rows");
        let scroller = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .propagate_natural_width(true)
            .max_content_height(most)
            .build();
        Wheel::new(&scroller);
        let popover = gtk::Popover::builder().child(&scroller).css_classes(["mixer"]).build();
        popover.update_property(&[gtk::accessible::Property::Label("Volume")]);
        let mixer = Self { popover, list, rows: RefCell::default(), changed: Rc::new(changed) };
        mixer.set(sounds);
        // Not "Reset", which comes before it.
        if let Some(scale) = mixer.rows.borrow().first().map(|row| row.scale.downgrade()) {
            mixer.popover.connect_map(move |_| {
                if let Some(scale) = scale.upgrade() {
                    scale.grab_focus();
                }
            });
        }
        mixer
    }

    /// These are there now. The rows of those that were stay, as one of them
    /// may be under the pointer.
    pub fn set(&self, sounds: Vec<Sound>) {
        let mut rows = self.rows.borrow_mut();
        rows.retain(|row| {
            let stays = sounds.contains(&row.sound);
            if !stays {
                self.list.remove(&row.whole);
            }
            stays
        });
        let mut above: Option<gtk::Box> = None;
        for sound in sounds {
            let there = rows.iter().find(|row| row.sound == sound).map(|row| row.whole.clone());
            let whole = there.unwrap_or_else(|| {
                let row = row(sound, &self.changed);
                let whole = row.whole.clone();
                self.list.append(&whole);
                rows.push(row);
                whole
            });
            self.list.reorder_child_after(&whole, above.as_ref());
            above = Some(whole);
        }
    }
}

/// Whose sound it is and how loud that is, over what sets it.
fn row(sound: Sound, changed: &Changed) -> Row {
    let level = sound.level();
    let said = if sound.screen { format!("{}'s screen", sound.name) } else { sound.name.clone() };
    let name = gtk::Label::builder()
        .label(said)
        .ellipsize(gtk::pango::EllipsizeMode::Middle)
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["name"])
        .build();
    look::dye(&name, sound.hue, false);
    let reset = gtk::Button::builder().label("Reset").css_classes(["reset"]).build();
    look::fade(&reset, level != volume::NORMAL);
    let percent = gtk::Label::builder().label(in_percent(level)).css_classes(["dimmed", "numeric"]).build();
    let top = gtk::Box::builder().spacing(px(8)).build();
    top.append(&name);
    top.append(&reset);
    top.append(&percent);

    let icon = gtk::Image::builder().icon_name(sign(level)).valign(gtk::Align::Start).css_classes(["dimmed"]).build();
    // Beside the slider, not beside that and the mark under it.
    icon.set_margin_top(px(5));
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, volume::LOUDEST * 100.0, 5.0);
    scale.set_value(level * 100.0);
    scale.set_hexpand(true);
    // As they are is easy to hit.
    scale.add_mark(volume::NORMAL * 100.0, gtk::PositionType::Bottom, None);
    // A notch of the wheel goes as far. It'd be half of all there is.
    scale.adjustment().set_page_increment(10.0);
    scale.update_property(&[gtk::accessible::Property::Label(&sound.label())]);
    let set = gtk::Box::builder().spacing(px(6)).build();
    set.append(&icon);
    set.append(&scale);

    scale.connect_value_changed(clone!(
        #[weak]
        reset,
        #[weak]
        percent,
        #[weak]
        icon,
        #[strong]
        sound,
        #[strong]
        changed,
        move |scale| {
            let level = scale.value() / 100.0;
            percent.set_label(&in_percent(level));
            icon.set_icon_name(Some(sign(level)));
            changed(&sound, level);
            let normal = level == volume::NORMAL;
            if normal && reset.has_focus() {
                scale.grab_focus();
            }
            look::fade(&reset, !normal);
        }
    ));
    reset.connect_clicked(clone!(
        #[weak]
        scale,
        move |_| scale.set_value(volume::NORMAL * 100.0)
    ));

    let whole = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(px(2))
        .width_request(px(WIDE))
        .css_classes([sound.hue.class()])
        .build();
    whole.append(&top);
    whole.append(&set);
    Row { sound, whole, scale }
}

fn in_percent(level: f64) -> String {
    format!("{:.0}%", level * 100.0)
}

/// A loudspeaker that says how loud it is.
pub fn sign(level: f64) -> &'static str {
    match level {
        level if level <= 0.0 => "audio-volume-muted-symbolic",
        level if level < 0.5 => "audio-volume-low-symbolic",
        level if level <= volume::NORMAL => "audio-volume-medium-symbolic",
        _ => "audio-volume-high-symbolic",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound(identity: &str, screen: bool) -> Sound {
        let name = volume::person(identity).to_owned();
        Sound { identity: identity.to_owned(), screen, hue: look::hue_of(&name), name }
    }

    #[test]
    fn a_voice_and_the_screen_go_together() {
        let there = || {
            vec![
                sound("ben:laptop", false),
                sound("ann:laptop", false),
                sound("ann:laptop", true),
                sound("cat:phone", false),
                sound("ann:phone", false),
            ]
        };
        let told = |first, everybody| {
            let sounds = together(there(), first, everybody);
            sounds.iter().map(Sound::label).collect::<Vec<_>>().join(", ")
        };
        assert_eq!(told(("ann:laptop", false), false), "Volume for ann, Stream Volume for ann");
        assert_eq!(told(("ann:laptop", true), false), "Stream Volume for ann, Volume for ann");
        assert_eq!(told(("ann:phone", false), false), "Volume for ann, Stream Volume for ann", "it's one volume");
        assert_eq!(told(("ben:laptop", false), false), "Volume for ben");
        let all = "Stream Volume for ann, Volume for ann, Volume for ben, Volume for cat";
        assert_eq!(told(("ann:laptop", true), true), all, "in full screen");
        // Their screen has no sound.
        assert_eq!(told(("ben:laptop", true), false), "Volume for ben");
    }
}
