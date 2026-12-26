//! Says who's calling, in the window's upper corner. It doesn't take the
//! keyboard: whoever is writing would answer with their next Enter.

use std::cell::RefCell;

use adw::prelude::*;
use gtk::glib::{self, clone};

use crate::{look, pictures, ui::Ui, zoom::px};

pub struct Card {
    root: gtk::Box,
    over: gtk::Overlay,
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
        both.append(&line(caller, "name"));
        both.append(&line(&words, "said"));
        let who = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
        who.append(&pictures::tied(40, caller, picture));
        who.append(&both);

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

        let title = format!("{caller} {words}");
        // In a narrow window the buttons go below.
        let wrap = adw::WrapBox::builder()
            .child_spacing(px(18))
            .line_spacing(px(12))
            .justify(adw::JustifyMode::Fill)
            .justify_last_line(true)
            .hexpand(true)
            .build();
        wrap.append(&who);
        wrap.append(&buttons);
        let root =
            gtk::Box::builder().accessible_role(gtk::AccessibleRole::AlertDialog).css_classes(["ringing"]).build();
        root.update_property(&[gtk::accessible::Property::Label(&title)]);
        root.append(&wrap);
        look::wear(&root, look::hue_of(group.unwrap_or(caller)));

        let card = Self { root, over: ui.over.clone(), window: RefCell::default(), decline, answer };
        card.show(ui, &title);
        card
    }

    fn show(&self, ui: &Ui, title: &str) {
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
        match self.window.take() {
            Some(window) => window.force_close(),
            None => self.over.remove_overlay(&self.root),
        }
    }
}
