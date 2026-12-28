//! On top of a chat, a call or the first page: what's open, what can be done
//! with it, and the window's own buttons at the end.

use std::cell::Cell;

use adw::prelude::*;
use gtk::glib::{self, clone};

use crate::zoom::px;

/// How high it is on top of a chat, and the way back and the window's buttons
/// in it, all as in the stylesheet.
const HEIGHT: i32 = 64;
const BACK: i32 = 36;
const BUTTON: i32 = 34;

pub struct Head {
    pub root: gtk::WindowHandle,
    /// The way back, only to be seen in a narrow window.
    pub back: gtk::Button,
    /// What's on the left, after the way back.
    pub start: gtk::Box,
    /// What's on the right, before the window's buttons.
    pub end: gtk::Box,
}

impl Head {
    /// `class` says how it looks.
    pub fn new(class: &str) -> Self {
        let part = |spacing: i32| gtk::Box::new(gtk::Orientation::Horizontal, px(spacing));
        let (start, end) = (part(0), part(4));
        start.set_hexpand(true);
        // The way back to the list, only while that's out of sight: in a
        // narrow window. While it's there, the window's buttons on the left
        // are over that.
        let back = gtk::Button::builder()
            .icon_name("go-previous-symbolic")
            .tooltip_text("Back")
            .action_name("navigation.pop")
            .valign(gtk::Align::Start)
            .margin_top(px((HEIGHT - BACK) / 2))
            .margin_start(px(6))
            .visible(false)
            .css_classes(["flat"])
            .build();
        back.update_property(&[gtk::accessible::Property::Label("Back")]);
        // At the same place on every page, however high what's beside them is:
        // in the middle of a chat's. On Windows they're in the corner.
        let down = if cfg!(windows) { 0 } else { px((HEIGHT - BUTTON) / 2) };
        let buttons = |side: gtk::PackType| {
            gtk::WindowControls::builder().side(side).valign(gtk::Align::Start).margin_top(down).build()
        };
        let (left, right) = (buttons(gtk::PackType::Start), buttons(gtk::PackType::End));
        left.set_visible(false);
        start.append(&left);
        start.append(&back);
        right.bind_property("empty", &right, "visible").invert_boolean().sync_create().build();
        let line = gtk::Box::builder().css_classes([class]).hexpand(true).build();
        line.append(&start);
        line.append(&end);
        line.append(&right);
        let root = gtk::WindowHandle::builder().hexpand(true).child(&line).build();
        back.connect_visible_notify(clone!(
            #[weak]
            line,
            #[weak]
            left,
            move |back| {
                let narrow = back.get_visible();
                left.set_visible(narrow && has_buttons(&left));
                if narrow {
                    line.add_css_class("narrow");
                } else {
                    line.remove_css_class("narrow");
                }
            }
        ));
        let bound = Cell::new(false);
        root.connect_map(clone!(
            #[weak]
            back,
            move |root| {
                let split = root.ancestor(adw::NavigationSplitView::static_type());
                if let Some(split) = split.filter(|_| !bound.replace(true)) {
                    split.bind_property("collapsed", &back, "visible").sync_create().build();
                }
            }
        ));
        Self { root, back, start, end }
    }
}

/// Whether there's more on the left of the window than its icon, which would
/// only take the room of the name.
fn has_buttons(controls: &gtk::WindowControls) -> bool {
    let layout = controls.settings().gtk_decoration_layout().unwrap_or_default();
    let left = layout.split(':').next().unwrap_or_default();
    left.split(',').any(|button| matches!(button.trim(), "close" | "minimize" | "maximize"))
}
