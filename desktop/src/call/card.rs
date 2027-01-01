//! Says who's calling, or that somebody started a call in a group, in the
//! window's upper corner. It doesn't take the keyboard: whoever is writing
//! would answer with their next Enter.

use std::{cell::RefCell, time::Duration};

use adw::prelude::*;
use gtk::glib::{self, clone};

use crate::{look, pictures, ui::Ui, zoom::px};

/// As long as the style sheet takes to let it go.
const GOES: Duration = Duration::from_millis(180);

pub struct Card {
    root: gtk::Box,
    over: gtk::Overlay,
    /// Who it's about.
    face: look::Ring,
    /// With a window open over the chats, the card has to be in one as well:
    /// what's under it can't be clicked.
    window: RefCell<Option<adw::Dialog>>,
    pub decline: gtk::Button,
    /// And whether each turns the camera on.
    pub answer: Vec<(gtk::Button, bool)>,
}

impl Card {
    /// `group` is its name, if it's a call there.
    pub fn new(ui: &Ui, caller: &str, group: Option<&str>, picture: Option<&gtk::gdk::Texture>, video: bool) -> Self {
        let words = match (group, video) {
            (None, false) => "is calling you".to_owned(),
            (None, true) => "is calling you with video".to_owned(),
            (Some(group), false) => format!("is calling in {group}"),
            (Some(group), true) => format!("is calling in {group} with video"),
        };
        let decline = gtk::Button::builder().icon_name("call-stop-symbolic").tooltip_text("Not Now").build();
        decline.add_css_class("hang-up");
        decline.update_property(&[gtk::accessible::Property::Label("Decline")]);
        let icon = if video { "camera-web-symbolic" } else { "call-start-symbolic" };
        let accept = gtk::Button::builder()
            .child(&adw::ButtonContent::builder().icon_name(icon).label("Answer").build())
            .css_classes(["answer"])
            .hexpand(true)
            .build();
        let buttons = gtk::Box::builder().spacing(px(8)).valign(gtk::Align::Center).build();
        buttons.append(&decline);
        let mut answer = vec![(accept.clone(), video)];
        if video {
            let voice = gtk::Button::builder().label("Voice Only").css_classes(["voice-only"]).hexpand(true).build();
            voice.update_property(&[gtk::accessible::Property::Label("Answer Without Camera")]);
            buttons.append(&voice);
            answer.push((voice, false));
        }
        buttons.append(&accept);

        let card = Self::with(ui, (caller, &words), group, picture, &buttons, decline, answer);
        card.show(ui, &format!("{caller} {words}"));
        card
    }

    /// Somebody started a call in a group. It's there to join, not to answer.
    pub fn started(ui: &Ui, starter: &str, group: &str, picture: Option<&gtk::gdk::Texture>, video: bool) -> Self {
        let words = format!("started a {}call in {group}", if video { "video " } else { "" });
        let hide = gtk::Button::builder().icon_name("window-close-symbolic").tooltip_text("Hide").build();
        hide.add_css_class("flat");
        hide.add_css_class("hide");
        hide.update_property(&[gtk::accessible::Property::Label("Hide")]);
        let join = gtk::Button::builder()
            .child(&adw::ButtonContent::builder().icon_name("call-start-symbolic").label("Join").build())
            .css_classes(["answer"])
            .hexpand(true)
            .build();
        let buttons = gtk::Box::builder().spacing(px(6)).valign(gtk::Align::Center).build();
        buttons.append(&join);
        buttons.append(&hide);
        let card = Self::with(ui, (starter, &words), Some(group), picture, &buttons, hide, vec![(join, false)]);
        card.root.add_css_class("told");
        card.show(ui, &format!("{starter} {words}"));
        card
    }

    fn with(
        ui: &Ui,
        (name, words): (&str, &str),
        group: Option<&str>,
        picture: Option<&gtk::gdk::Texture>,
        buttons: &gtk::Box,
        decline: gtk::Button,
        answer: Vec<(gtk::Button, bool)>,
    ) -> Self {
        let line = |text: &str, class: &str| {
            gtk::Label::builder()
                .label(text)
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .max_width_chars(30)
                .css_classes([class])
                .build()
        };
        let both = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .valign(gtk::Align::Center)
            .hexpand(true)
            .build();
        let whose = line(name, "name");
        look::dye(&whose, look::hue_of(name), true);
        both.append(&whose);
        both.append(&line(words, "said"));
        let who = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
        let face = pictures::tied(40, name, picture);
        who.append(&face);
        who.append(&both);

        // In a narrow window the buttons go below.
        let wrap = adw::WrapBox::builder()
            .child_spacing(px(18))
            .line_spacing(px(12))
            .justify(adw::JustifyMode::Fill)
            .justify_last_line(true)
            .hexpand(true)
            .build();
        wrap.append(&who);
        wrap.append(buttons);
        let root =
            gtk::Box::builder().accessible_role(gtk::AccessibleRole::AlertDialog).css_classes(["ringing"]).build();
        root.append(&wrap);
        look::wear(&root, look::hue_of(group.unwrap_or(name)));
        Self { root, over: ui.over.clone(), face, window: RefCell::default(), decline, answer }
    }

    /// Their picture goes somewhere else from here: where it is so far.
    pub fn leaves(&self, pages: &look::Pages) -> Option<look::Whereabouts> {
        let from = self.face.whereabouts(pages)?;
        self.face.set_opacity(0.0);
        Some(from)
    }

    /// Whether the pointer or the keyboard is on it.
    pub fn is_in_use(&self) -> bool {
        self.root.state_flags().intersects(gtk::StateFlags::PRELIGHT | gtk::StateFlags::FOCUS_WITHIN)
    }

    fn show(&self, ui: &Ui, title: &str) {
        self.root.update_property(&[gtk::accessible::Property::Label(title)]);
        if ui.window.visible_dialog().is_none() {
            self.root.set_halign(gtk::Align::End);
            self.root.set_valign(gtk::Align::Start);
            self.root.add_css_class("corner");
            self.over.add_overlay(&self.root);
            self.root.announce(title, gtk::AccessibleAnnouncementPriority::High);
            return;
        }
        let window = adw::Dialog::builder().title(title).child(&self.root).build();
        window.add_css_class("ringing-window");
        // Escape is a "not now".
        window.connect_close_attempt(clone!(
            #[weak(rename_to = decline)]
            self.decline,
            move |_| decline.emit_clicked()
        ));
        window.set_can_close(false);
        window.present(Some(&ui.window));
        self.window.replace(Some(window));
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        if let Some(window) = self.window.take() {
            window.force_close();
            return;
        }
        let (root, over) = (self.root.clone(), self.over.clone());
        if !root.is_mapped() || !look::moves(&root) {
            over.remove_overlay(&root);
            return;
        }
        // On its way out there's nothing to click on any more.
        root.set_can_target(false);
        root.set_can_focus(false);
        root.add_css_class("going");
        glib::timeout_add_local_once(GOES, move || {
            if root.parent().is_some() {
                over.remove_overlay(&root);
            }
        });
    }
}
