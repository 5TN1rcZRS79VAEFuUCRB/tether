//! Who of a group isn't in its call, to ring them from there: their faces
//! below whoever waits alone, and after that a list behind a button.

use std::{cell::RefCell, f64::consts::TAU, rc::Rc};

use adw::{prelude::*, subclass::prelude::*};
use gtk::{
    gdk,
    glib::{self, clone},
};
use tether_core::call::absent::Ringing;

use crate::{
    dialogs, look, pictures,
    zoom::{px, zoom},
};

/// How large a face is in the row, and with the dots around it.
const FACE: i32 = 48;
const AROUND: i32 = 60;
/// The room each has in the row.
const EACH: i32 = 84;
/// The list, at least this wide, and at most this high before it scrolls.
const WIDE: i32 = 262;
const HIGH: i32 = 324;

/// Somebody who isn't in the call.
#[derive(Clone, PartialEq)]
pub struct Away {
    pub user_id: String,
    pub name: String,
    pub picture: Option<gdk::Texture>,
    pub ringing: Ringing,
}

impl Away {
    fn rings(&self) -> bool {
        self.ringing == Ringing::Now
    }

    fn sign(&self) -> &'static str {
        if self.rings() { "bell-ringing-symbolic" } else { "notifications-symbolic" }
    }

    /// How ringing them goes, if they were rung.
    fn news(&self) -> Option<&'static str> {
        match self.ringing {
            Ringing::No => None,
            Ringing::Now => Some("Ringing…"),
            Ringing::TurnedDown => Some("Declined"),
            Ringing::NoAnswer => Some("No answer"),
        }
    }

    /// What the button for it says, to whoever doesn't see it.
    fn label(&self) -> String {
        match self.ringing {
            Ringing::No => format!("Ring {}", self.name),
            Ringing::Now => format!("Ringing {}…", self.name),
            Ringing::TurnedDown => format!("{} declined. Ring again", self.name),
            Ringing::NoAnswer => format!("No answer from {}. Ring again", self.name),
        }
    }
}

type Ring = Rc<RefCell<Option<Box<dyn Fn(&str)>>>>;

pub struct NotThere {
    /// Their faces, with what to do about them.
    pub row: gtk::Box,
    faces: Faces,
    /// Opens the list.
    pub button: gtk::MenuButton,
    /// The word on that, which there isn't always room for.
    pub word: adw::ButtonContent,
    list: gtk::Box,
    shown: RefCell<Vec<(Away, Face, Line)>>,
    ring: Ring,
}

impl NotThere {
    pub fn new() -> Self {
        let faces = Faces::new();
        let row = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(px(12))
            .css_classes(["not-there"])
            .visible(false)
            .build();
        row.append(&gtk::Label::builder().label("Click somebody to ring them").css_classes(["call-said"]).build());
        row.append(&faces);

        let title = gtk::Label::builder().label("Not in the call").xalign(0.0).css_classes(["title"]).build();
        let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let scroller = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .propagate_natural_width(true)
            .max_content_height(px(HIGH))
            .build();
        look::Wheel::new(&scroller);
        let inside = gtk::Box::builder().orientation(gtk::Orientation::Vertical).width_request(px(WIDE)).build();
        inside.append(&title);
        inside.append(&scroller);
        let popover = gtk::Popover::builder().child(&inside).has_arrow(false).css_classes(["not-there"]).build();
        popover.update_property(&[gtk::accessible::Property::Label("Not in the call")]);
        let word = adw::ButtonContent::builder().icon_name("notifications-symbolic").label("Ring").build();
        let button = gtk::MenuButton::builder()
            .child(&word)
            .popover(&popover)
            .tooltip_text("Ring Somebody Who Isn't in the Call")
            .valign(gtk::Align::Center)
            .visible(false)
            .build();
        button.update_property(&[gtk::accessible::Property::Label("Ring Somebody")]);
        dialogs::hush_while_open(&button);
        Self { row, faces, button, word, list, shown: RefCell::default(), ring: Ring::default() }
    }

    /// Call `ring` with the user id of whoever is to be rung.
    pub fn connect_ring(&self, ring: impl Fn(&str) + 'static) {
        self.ring.replace(Some(Box::new(ring)));
    }

    /// Call `changed` when the row comes into sight or leaves it, or has room
    /// for more or fewer of them.
    pub fn connect_room_changed(&self, changed: impl Fn() + 'static) {
        let changed = Rc::new(changed);
        // Not while things are being given their places.
        let soon = move || {
            let changed = changed.clone();
            glib::idle_add_local_once(move || changed());
        };
        self.row.connect_map(clone!(
            #[strong]
            soon,
            move |_| soon()
        ));
        self.row.connect_unmap(clone!(
            #[strong]
            soon,
            move |_| soon()
        ));
        self.faces.imp().changed.replace(Some(Box::new(soon)));
    }

    pub fn is_empty(&self) -> bool {
        self.shown.borrow().is_empty()
    }

    /// Whether everybody can be seen in the row.
    pub fn all_in_row(&self) -> bool {
        self.row.is_mapped() && self.shown.borrow().len() <= self.faces.imp().fit.get()
    }

    /// Whether the list or the row can be seen just now.
    pub fn is_seen(&self) -> bool {
        self.row.is_mapped() || self.button.is_active()
    }

    pub fn show(&self, people: Vec<Away>) {
        let mut shown = self.shown.borrow_mut();
        let person = |one: &Away| (one.user_id.clone(), one.name.clone(), one.picture.clone());
        if shown.iter().map(|(who, ..)| person(who)).ne(people.iter().map(person)) {
            while let Some(line) = self.list.first_child() {
                self.list.remove(&line);
            }
            *shown = people.into_iter().map(|who| self.made(who)).collect();
            self.faces.fill(shown.iter().map(|(_, face, _)| face.button.clone().upcast()).collect());
            return;
        }
        for ((before, face, line), who) in shown.iter_mut().zip(people) {
            if before.ringing != who.ringing {
                face.show(&who);
                line.show(&who);
                *before = who;
            }
        }
    }

    fn made(&self, who: Away) -> (Away, Face, Line) {
        let (face, line) = (Face::new(&who), Line::new(&who));
        for button in [&face.button, &line.button] {
            button.connect_clicked(clone!(
                #[strong(rename_to = ring)]
                self.ring,
                #[strong(rename_to = user)]
                who.user_id,
                move |_| {
                    if let Some(ring) = ring.borrow().as_ref() {
                        ring(&user);
                    }
                }
            ));
        }
        face.show(&who);
        line.show(&who);
        self.list.append(&line.root);
        (who, face, line)
    }
}

/// Somebody in the row: faded in a ring of dots until they're rung.
struct Face {
    button: gtk::Button,
    bell: gtk::Image,
    name: gtk::Label,
}

impl Face {
    fn new(who: &Away) -> Self {
        let dots = gtk::DrawingArea::builder()
            .content_width(px(AROUND))
            .content_height(px(AROUND))
            .css_classes(["dots"])
            .build();
        dots.set_draw_func(|dots, cairo, across, _| {
            let (thick, middle) = (2.6 * zoom(), f64::from(across) / 2.0);
            let round = middle - thick / 2.0;
            let count = (TAU * round / (thick * 3.0)).round().max(1.0);
            cairo.set_source_color(&dots.color());
            cairo.set_line_width(thick);
            cairo.set_line_cap(gtk::cairo::LineCap::Round);
            cairo.set_dash(&[thick * 0.5, TAU * round / count - thick * 0.5], 0.0);
            cairo.arc(middle, middle, round, 0.0, TAU);
            let _ = cairo.stroke();
        });
        let avatar = pictures::avatar(FACE, &who.name, who.picture.as_ref());
        avatar.set_halign(gtk::Align::Center);
        avatar.set_valign(gtk::Align::Center);
        let bell = gtk::Image::builder()
            .halign(gtk::Align::End)
            .valign(gtk::Align::End)
            .pixel_size(px(14))
            .css_classes(["bell"])
            .build();
        let both = gtk::Overlay::builder().child(&dots).halign(gtk::Align::Center).build();
        both.add_overlay(&avatar);
        both.add_overlay(&bell);
        let name = gtk::Label::builder()
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .max_width_chars(9)
            .css_classes(["name"])
            .build();
        // Over the faces it would hide them.
        name.set_has_tooltip(true);
        let whole = who.name.clone();
        name.connect_query_tooltip(move |name, _, _, _, tooltip| {
            tooltip.set_text(Some(&whole));
            name.layout().is_ellipsized()
        });
        let inside = gtk::Box::new(gtk::Orientation::Vertical, px(7));
        inside.append(&both);
        inside.append(&name);
        let button = gtk::Button::builder().child(&inside).css_classes(["absent"]).build();
        look::wear(&button, look::hue_of(&who.name));
        Self { button, bell, name }
    }

    fn show(&self, who: &Away) {
        set_rung(&self.button, who.rings());
        self.bell.set_icon_name(Some(who.sign()));
        self.name.set_label(who.news().unwrap_or(&who.name));
        self.button.update_property(&[gtk::accessible::Property::Label(&who.label())]);
    }
}

/// Somebody in the list.
struct Line {
    root: gtk::Box,
    button: gtk::Button,
    content: adw::ButtonContent,
}

impl Line {
    fn new(who: &Away) -> Self {
        let name = gtk::Label::builder()
            .label(&who.name)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .max_width_chars(16)
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["name"])
            .build();
        look::dye(&name, look::hue_of(&who.name), false);
        let content = adw::ButtonContent::new();
        let button = gtk::Button::builder().child(&content).valign(gtk::Align::Center).build();
        let root = gtk::Box::builder().spacing(px(13)).css_classes(["absent"]).build();
        root.append(&pictures::avatar(36, &who.name, who.picture.as_ref()));
        root.append(&name);
        root.append(&button);
        look::wear(&root, look::hue_of(&who.name));
        Self { root, button, content }
    }

    fn show(&self, who: &Away) {
        set_rung(&self.root, who.rings());
        self.content.set_icon_name(who.sign());
        self.content.set_label(who.news().unwrap_or("Ring"));
        self.button.update_property(&[gtk::accessible::Property::Label(&who.label())]);
    }
}

fn set_rung(widget: &impl IsA<gtk::Widget>, rung: bool) {
    if rung {
        widget.add_css_class("rung");
    } else {
        widget.remove_css_class("rung");
    }
}

/// How many of `count` have room in a row that's so wide.
fn fitting(count: usize, wide: i32, each: i32) -> usize {
    count.min((wide / each.max(1)).max(1) as usize)
}

mod imp {
    use std::cell::{Cell, RefCell};

    use gtk::{glib, graphene, gsk, prelude::*, subclass::prelude::*};

    use super::{EACH, fitting, px};

    pub struct Faces {
        pub children: RefCell<Vec<gtk::Widget>>,
        /// How many there's room for.
        pub fit: Cell<usize>,
        /// Told when that has changed.
        pub changed: RefCell<Option<Box<dyn Fn()>>>,
    }

    impl Default for Faces {
        fn default() -> Self {
            Self { children: RefCell::default(), fit: Cell::new(usize::MAX), changed: RefCell::default() }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Faces {
        const NAME: &'static str = "TetherAbsentFaces";
        type Type = super::Faces;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Faces {
        fn dispose(&self) {
            for child in self.children.take() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Faces {
        fn measure(&self, orientation: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            let children = self.children.borrow();
            if orientation == gtk::Orientation::Horizontal {
                return (px(EACH), px(EACH) * children.len().max(1) as i32, -1, -1);
            }
            let high = children.iter().map(|child| child.measure(orientation, px(EACH)).0).max().unwrap_or_default();
            (high, high, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, _: i32) {
            let children = self.children.borrow();
            let each = px(EACH);
            let fit = fitting(usize::MAX, width, each);
            if self.fit.replace(fit) != fit
                && let Some(changed) = self.changed.borrow().as_ref()
            {
                changed();
            }
            let there = fitting(children.len(), width, each);
            let left = (width - each * there as i32) / 2;
            for (at, child) in children.iter().enumerate() {
                child.set_child_visible(at < there);
                if at < there {
                    let to = graphene::Point::new((left + each * at as i32) as f32, 0.0);
                    child.allocate(each, height, -1, Some(gsk::Transform::new().translate(&to)));
                }
            }
        }
    }
}

glib::wrapper! {
    /// As many of them beside each other as there's room for.
    pub struct Faces(ObjectSubclass<imp::Faces>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Faces {
    fn new() -> Self {
        glib::Object::new()
    }

    fn fill(&self, children: Vec<gtk::Widget>) {
        for child in &children {
            child.set_parent(self);
        }
        for gone in self.imp().children.replace(children) {
            gone.unparent();
        }
        self.queue_resize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_many_as_there_is_room_for() {
        assert_eq!(fitting(3, 600, 84), 3);
        assert_eq!(fitting(9, 600, 84), 7);
        // One is always there, however narrow it gets.
        assert_eq!(fitting(9, 40, 84), 1);
        assert_eq!(fitting(0, 600, 84), 0);
    }

    #[test]
    fn it_says_how_ringing_them_goes() {
        let who = |ringing| Away { user_id: "1".into(), name: "mira".into(), picture: None, ringing };
        let said = |ringing| (who(ringing).news(), who(ringing).label());
        assert_eq!(said(Ringing::No), (None, "Ring mira".to_owned()));
        assert_eq!(said(Ringing::Now), (Some("Ringing…"), "Ringing mira…".to_owned()));
        assert_eq!(said(Ringing::TurnedDown).0, Some("Declined"));
        assert_eq!(said(Ringing::NoAnswer).0, Some("No answer"));
    }
}
