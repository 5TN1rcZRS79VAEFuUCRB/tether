//! Everything there is to choose from, over what it's for: this account's own
//! emoji, those used last and all the usual ones, with a search.

use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::BTreeMap,
    rc::{Rc, Weak},
};

use adw::prelude::*;
use gtk::{gdk, gio, glib, glib::clone, subclass::prelude::*};
use tether_core::{Offered, emoji};

use super::making;
use crate::{
    dialogs,
    look::Wheel,
    ui::Ui,
    zoom::{among_letters, px},
};

/// So many are in a row.
const ACROSS: usize = 7;
/// The room each has beside letters of 100 %, and that of what stands over a
/// part.
const CELL: (i32, i32) = (50, 44);
const HEADING: i32 = 38;
/// How much of the list there is to see.
const HIGH: i32 = 322;
/// As many of those used last as there are.
const LATELY: usize = 21;
/// As many as a search finds.
const FOUND: usize = 70;

/// What's in the list, from top to bottom.
enum Line {
    /// The name of a part. By the first one's there's a button for a new emoji.
    Heading(&'static str, bool),
    Emojis(Vec<Offered>),
    /// Nothing is called that.
    Nothing(String),
}

impl Line {
    fn height(&self) -> i32 {
        match self {
            Self::Heading(..) => among_letters(HEADING),
            Self::Emojis(_) => among_letters(CELL.1),
            Self::Nothing(_) => px(HIGH - 10),
        }
    }
}

/// How wide the list is.
fn wide() -> i32 {
    among_letters(CELL.0) * ACROSS as i32
}

/// The sign for each of the core's groups.
fn icon_of(group: u8) -> &'static str {
    match group {
        0 => "emoji-people-symbolic",
        1 => "emoji-body-symbolic",
        3 => "emoji-nature-symbolic",
        4 => "emoji-food-symbolic",
        5 => "emoji-travel-symbolic",
        6 => "emoji-activities-symbolic",
        7 => "emoji-objects-symbolic",
        8 => "emoji-symbols-symbolic",
        _ => "emoji-flags-symbolic",
    }
}

/// This one's tooltip doesn't come up over what opens on it: GTK would show it
/// as long as the pointer stays.
fn no_tooltip_over(popover: &gtk::Popover, widget: &gtk::Widget) {
    popover.connect_show(clone!(
        #[weak]
        widget,
        move |_| widget.set_has_tooltip(false)
    ));
    popover.connect_closed(clone!(
        #[weak]
        widget,
        move |_| widget.set_has_tooltip(true)
    ));
}

/// What's done with one.
type Then = Rc<dyn Fn(&Offered)>;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Panel {
        pub(super) ui: OnceCell<Weak<Ui>>,
        pub(super) choose: OnceCell<Then>,
        pub(super) made: OnceCell<Then>,
        pub(super) search: gtk::SearchEntry,
        pub(super) scroller: gtk::ScrolledWindow,
        pub(super) wheel: OnceCell<Wheel>,
        pub(super) place: gtk::Fixed,
        pub(super) tabs: gtk::Box,
        /// The button for each part, and where that begins.
        pub(super) parts: RefCell<Vec<(gtk::Button, i32)>>,
        /// Each with where it begins.
        pub(super) lines: RefCell<Vec<(i32, Line)>>,
        /// Those that can be seen, and a few around them.
        pub(super) there: RefCell<BTreeMap<usize, gtk::Widget>>,
        /// Counts the searches: only the last one's answer is shown.
        pub(super) asked: Cell<u32>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Panel {
        const NAME: &'static str = "TetherEmojiPanel";
        type Type = super::Panel;
        type ParentType = gtk::Popover;
    }

    impl ObjectImpl for Panel {}
    impl WidgetImpl for Panel {}
    impl PopoverImpl for Panel {}
}

glib::wrapper! {
    pub struct Panel(ObjectSubclass<imp::Panel>)
        @extends gtk::Popover, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Native, gtk::ShortcutManager;
}

impl Panel {
    /// `choose` gets the one that's chosen, and `made` a new one that was made
    /// from here. This is closed by then.
    pub fn new(ui: &Rc<Ui>, choose: impl Fn(&Offered) + 'static, made: impl Fn(&Offered) + 'static) -> Self {
        let panel: Self = glib::Object::new();
        let imp = panel.imp();
        let _ = imp.ui.set(Rc::downgrade(ui));
        let _ = imp.choose.set(Rc::new(choose));
        let _ = imp.made.set(Rc::new(made));
        panel.add_css_class("emoji-panel");
        panel.set_has_arrow(false);

        let search = &imp.search;
        search.set_placeholder_text(Some("Search"));
        search.update_property(&[gtk::accessible::Property::Label("Search Emoji")]);
        search.set_search_delay(20);
        // Wherever the keyboard is in here, letters go there.
        search.set_key_capture_widget(Some(&panel));
        search.connect_search_changed(clone!(
            #[weak]
            panel,
            move |_| panel.look_for()
        ));
        search.connect_activate(clone!(
            #[weak]
            panel,
            move |_| {
                let first = panel.imp().lines.borrow().iter().find_map(|(_, line)| match line {
                    Line::Emojis(emojis) => emojis.first().cloned(),
                    _ => None,
                });
                if let Some(first) = first {
                    panel.chosen(&first);
                }
            }
        ));
        search.connect_stop_search(clone!(
            #[weak]
            panel,
            move |_| panel.popdown()
        ));
        // Down goes to the emoji, not to the button beside their heading.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(clone!(
            #[weak]
            panel,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, _| match panel.first().filter(|_| matches!(key, gdk::Key::Down | gdk::Key::KP_Down)) {
                Some(first) => {
                    first.grab_focus();
                    glib::Propagation::Stop
                }
                None => glib::Propagation::Proceed,
            }
        ));
        search.add_controller(keys);

        let scroller = &imp.scroller;
        scroller.set_hscrollbar_policy(gtk::PolicyType::Never);
        scroller.set_size_request(wide(), px(HIGH));
        scroller.set_child(Some(&imp.place));
        let _ = imp.wheel.set(Wheel::new(scroller));
        let scrolled = scroller.vadjustment();
        let follow = clone!(
            #[weak]
            panel,
            move |_: &gtk::Adjustment| panel.scrolled()
        );
        scrolled.connect_value_changed(follow.clone());
        scrolled.connect_changed(follow);

        imp.tabs.set_homogeneous(true);
        imp.tabs.add_css_class("tabs");
        let whole = gtk::Box::new(gtk::Orientation::Vertical, 0);
        whole.append(search);
        whole.append(scroller);
        whole.append(&imp.tabs);
        panel.set_child(Some(&whole));
        panel.connect_show(|panel| {
            panel.imp().search.set_text("");
            panel.fill();
            panel.imp().search.grab_focus();
        });
        panel
    }

    /// The one on the message box's button: what's chosen goes where the
    /// cursor is.
    pub fn over_box(ui: &Rc<Ui>, input: &gtk::TextView, button: &gtk::Button) -> Self {
        let write = clone!(
            #[weak]
            input,
            move |offered: &Offered| {
                let text = input.buffer();
                text.begin_user_action();
                text.delete_selection(true, true);
                text.insert_interactive_at_cursor(&offered.text, true);
                text.end_user_action();
            }
        );
        let panel = Self::new(ui, write.clone(), write);
        panel.set_position(gtk::PositionType::Top);
        panel.set_halign(gtk::Align::End);
        panel.connect_closed(clone!(
            #[weak]
            ui,
            #[weak]
            input,
            move |_| {
                // Once GTK has given the button its turn.
                glib::idle_add_local_once(move || {
                    if ui.window.visible_dialog().is_none() {
                        input.grab_focus();
                    }
                });
            }
        ));
        panel.set_parent(button);
        crate::look::pops(&panel);
        no_tooltip_over(panel.upcast_ref(), button.upcast_ref());
        button.connect_destroy(clone!(
            #[weak]
            panel,
            move |_| panel.unparent()
        ));
        panel
    }

    fn ui(&self) -> Option<Rc<Ui>> {
        self.imp().ui.get().and_then(Weak::upgrade)
    }

    fn chosen(&self, offered: &Offered) {
        self.popdown();
        if let Some(choose) = self.imp().choose.get() {
            choose(offered);
        }
    }

    /// Everything there is.
    fn fill(&self) {
        let Some(ui) = self.ui() else { return };
        let imp = self.imp();
        // Whatever was looked for before isn't wanted any more.
        imp.asked.set(imp.asked.get() + 1);
        let own = ui.emojis.own();
        let own = own.iter().map(|emoji| Offered {
            text: format!(":{}:", emoji.name),
            name: emoji.name.clone(),
            custom: Some(emoji.clone()),
            since: 0.0,
        });
        let drawn = drawn_until(self.upcast_ref());
        let lately = ui.client.recent_emoji(LATELY).unwrap_or_default();
        let lately = lately.into_iter().filter(|emoji| emoji.since <= drawn);
        let mut parts = vec![
            ("emoji-own-symbolic", "Yours", own.collect::<Vec<_>>()),
            ("emoji-recent-symbolic", "Used Lately", lately.collect()),
        ];
        for (group, name) in emoji::GROUPS {
            let all = emoji::all().iter().filter(|emoji| emoji.group == group && emoji.since <= drawn);
            let offered = all.map(|emoji| Offered {
                text: emoji.text.to_owned(),
                name: emoji.name().to_owned(),
                custom: None,
                since: emoji.since,
            });
            parts.push((icon_of(group), name, offered.collect()));
        }
        while let Some(tab) = imp.tabs.first_child() {
            imp.tabs.remove(&tab);
        }
        let (mut lines, mut tabs) = (Vec::new(), Vec::new());
        let mut top = 0;
        for (icon, name, emojis) in parts.into_iter().filter(|(_, _, emojis)| !emojis.is_empty()) {
            let tab = gtk::Button::builder().icon_name(icon).tooltip_text(name).css_classes(["flat"]).build();
            let begins = top;
            tab.connect_clicked(clone!(
                #[weak(rename_to = panel)]
                self,
                move |_| panel.go_to(begins)
            ));
            imp.tabs.append(&tab);
            tabs.push((tab, top));
            let heading = Line::Heading(name, lines.is_empty());
            top += heading.height();
            lines.push((begins, heading));
            for row in emojis.chunks(ACROSS) {
                let row = Line::Emojis(row.to_vec());
                let begins = top;
                top += row.height();
                lines.push((begins, row));
            }
        }
        *imp.parts.borrow_mut() = tabs;
        self.show(lines, top);
    }

    /// Put these in the list, which is `high` with them.
    fn show(&self, lines: Vec<(i32, Line)>, high: i32) {
        let imp = self.imp();
        let old = imp.there.take();
        old.values().for_each(|line| imp.place.remove(line));
        *imp.lines.borrow_mut() = lines;
        imp.place.set_size_request(wide(), high);
        if let Some(wheel) = imp.wheel.get() {
            wheel.stop();
        }
        // GTK itself only finds out how far it goes now at the next layout.
        let (scrolled, high) = (imp.scroller.vadjustment(), f64::from(high));
        let page = scrolled.page_size();
        scrolled.configure(0.0, 0.0, high.max(page), scrolled.step_increment(), scrolled.page_increment(), page);
        self.scrolled();
    }

    fn go_to(&self, top: i32) {
        let imp = self.imp();
        if !imp.search.text().is_empty() {
            // Which brings all of it back.
            imp.search.set_text("");
            imp.scroller.vadjustment().set_value(f64::from(top));
        } else if let Some(wheel) = imp.wheel.get() {
            wheel.go_to(f64::from(top));
        }
    }

    /// The first emoji that can be seen.
    fn first(&self) -> Option<gtk::Widget> {
        let imp = self.imp();
        let (lines, there) = (imp.lines.borrow(), imp.there.borrow());
        let from = imp.scroller.vadjustment().value();
        let seen = |at: usize| matches!(&lines[at], (top, Line::Emojis(_)) if f64::from(*top) >= from);
        there.iter().find(|(at, _)| seen(**at)).and_then(|(_, line)| line.first_child())
    }

    /// Make the lines that can be seen now, and take away those that can't.
    fn scrolled(&self) {
        let imp = self.imp();
        let scrolled = imp.scroller.vadjustment();
        // A few more, so that the keyboard gets there as well.
        let more = f64::from(among_letters(CELL.1) * 2);
        let seen = scrolled.value() - more..scrolled.value() + scrolled.page_size().max(f64::from(px(HIGH))) + more;
        let lines = imp.lines.borrow();
        let near = |at: usize| {
            lines
                .get(at)
                .is_some_and(|(top, line)| f64::from(*top) < seen.end && f64::from(top + line.height()) > seen.start)
        };
        // Not while it's borrowed: that can move the keyboard, and scroll.
        let gone: Vec<(usize, gtk::Widget)> = {
            let there = imp.there.borrow();
            let gone = there.iter().filter(|(at, line)| !near(**at) && line.focus_child().is_none());
            gone.map(|(at, line)| (*at, line.clone())).collect()
        };
        for (at, line) in gone {
            imp.there.borrow_mut().remove(&at);
            imp.place.remove(&line);
        }
        for at in (0..lines.len()).filter(|at| near(*at)) {
            if imp.there.borrow().contains_key(&at) {
                continue;
            }
            let (top, line) = &lines[at];
            let widget = self.line(line);
            imp.place.put(&widget, 0.0, f64::from(*top));
            imp.there.borrow_mut().insert(at, widget);
        }
        drop(lines);
        // Which part this is, or will be in a moment.
        let looked_for = !imp.search.text().is_empty();
        let parts = imp.parts.borrow();
        let value = scrolled.value() - imp.wheel.get().map_or(0.0, Wheel::left);
        let end = scrolled.upper() - scrolled.page_size() - value < 1.0;
        let now = match parts.iter().rposition(|(_, top)| f64::from(*top) <= value + 4.0) {
            // The last one can be too short to get to the top.
            Some(at) if end && at > 0 => Some(parts.len() - 1),
            now => now,
        };
        for (at, (tab, _)) in parts.iter().enumerate() {
            if now == Some(at) && !looked_for {
                tab.add_css_class("on");
            } else {
                tab.remove_css_class("on");
            }
        }
    }

    fn line(&self, line: &Line) -> gtk::Widget {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        row.set_size_request(wide(), line.height());
        match line {
            Line::Heading(name, first) => {
                row.add_css_class("heading-line");
                let name = gtk::Label::builder().label(*name).xalign(0.0).hexpand(true).build();
                row.append(&name);
                if *first {
                    row.append(&self.new_one(""));
                }
            }
            Line::Emojis(emojis) => emojis.iter().for_each(|emoji| row.append(&self.cell(emoji))),
            Line::Nothing(written) => {
                row.set_orientation(gtk::Orientation::Vertical);
                row.set_spacing(px(10));
                let words = gtk::Label::builder()
                    .label(format!("No emoji is called “{written}”."))
                    .wrap(true)
                    .justify(gtk::Justification::Center)
                    .valign(gtk::Align::End)
                    .vexpand(true)
                    .css_classes(["dim-label"])
                    .build();
                row.append(&words);
                let new = self.new_one(written);
                new.set_halign(gtk::Align::Center);
                new.set_valign(gtk::Align::Start);
                new.set_vexpand(true);
                row.append(&new);
            }
        }
        row.upcast()
    }

    /// The button to make one, which could be called that.
    fn new_one(&self, name: &str) -> gtk::Button {
        let words = adw::ButtonContent::builder().icon_name("list-add-symbolic").label("New Emoji").build();
        let new = gtk::Button::builder().child(&words).css_classes(["flat", "new-emoji"]).build();
        new.set_valign(gtk::Align::Center);
        let name = name.to_owned();
        new.connect_clicked(clone!(
            #[weak(rename_to = panel)]
            self,
            move |_| {
                panel.popdown();
                let (Some(ui), Some(made)) = (panel.ui(), panel.imp().made.get().cloned()) else { return };
                let name = name.clone();
                // Once the keyboard is back where it was before the panel: that's where it goes again afterwards.
                glib::idle_add_local_once(move || {
                    making::make(&ui, ui.window.upcast_ref(), &name, move |offered| made(offered));
                });
            }
        ));
        new
    }

    fn cell(&self, offered: &Offered) -> gtk::Button {
        let name = format!(":{}:", offered.name);
        let cell = gtk::Button::builder().css_classes(["flat", "emoji"]).tooltip_text(name).build();
        cell.set_size_request(among_letters(CELL.0), among_letters(CELL.1));
        match (&offered.custom, self.ui()) {
            (Some(emoji), Some(ui)) => {
                cell.set_child(Some(&ui.emojis.face(&ui.client, &emoji.id(), &emoji.name, among_letters(30))));
            }
            _ => cell.set_label(&offered.text),
        }
        cell.update_property(&[gtk::accessible::Property::Label(&offered.name.replace('_', " "))]);
        let whole = offered.clone();
        cell.connect_clicked(clone!(
            #[weak(rename_to = panel)]
            self,
            move |_| panel.chosen(&whole)
        ));
        if offered.custom.is_none() && emoji::about(&offered.text).is_some_and(|emoji| emoji.tones) {
            let text = offered.text.clone();
            let ask = Rc::new(clone!(
                #[weak(rename_to = panel)]
                self,
                #[weak]
                cell,
                move || panel.ask_tone(&cell, &text)
            ));
            let click = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
            let other = ask.clone();
            click.connect_pressed(move |gesture, _, _, _| {
                gesture.set_state(gtk::EventSequenceState::Claimed);
                other();
            });
            cell.add_controller(click);
            let hold = gtk::GestureLongPress::new();
            let other = ask.clone();
            hold.connect_pressed(move |gesture, _, _| {
                gesture.set_state(gtk::EventSequenceState::Claimed);
                other();
            });
            cell.add_controller(hold);
            let keys = gtk::EventControllerKey::new();
            keys.connect_key_pressed(move |_, key, _, state| {
                if key == gdk::Key::Menu || (key == gdk::Key::F10 && state.contains(gdk::ModifierType::SHIFT_MASK)) {
                    ask();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            cell.add_controller(keys);
        }
        cell
    }

    /// The same hand or person in other colours.
    fn ask_tone(&self, cell: &gtk::Button, text: &str) {
        let popover = gtk::Popover::builder().css_classes(["emoji-tones"]).build();
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        // The one in the list may have a colour already: it was used so.
        let bare = emoji::about(text).map_or(text, |emoji| emoji.text);
        let all = std::iter::once(bare.to_owned()).chain((0..5).filter_map(|tone| emoji::toned(bare, tone)));
        for text in all {
            let button = gtk::Button::builder().label(&text).css_classes(["flat"]).build();
            let name = emoji::about(&text).map(|emoji| emoji.name().to_owned()).unwrap_or_default();
            let offered = Offered { text, name, custom: None, since: 0.0 };
            button.connect_clicked(clone!(
                #[weak(rename_to = panel)]
                self,
                #[weak]
                popover,
                move |_| {
                    popover.popdown();
                    panel.chosen(&offered);
                }
            ));
            row.append(&button);
        }
        popover.set_child(Some(&row));
        no_tooltip_over(&popover, cell.upcast_ref());
        dialogs::open_on(&popover, cell.upcast_ref());
    }

    fn look_for(&self) {
        let imp = self.imp();
        let written = imp.search.text().trim().trim_matches(':').to_lowercase().replace([' ', '-'], "_");
        if written.is_empty() {
            return self.fill();
        }
        let Some(ui) = self.ui() else { return };
        let asked = imp.asked.get() + 1;
        imp.asked.set(asked);
        let drawn = drawn_until(self.upcast_ref());
        glib::spawn_future_local(clone!(
            #[weak(rename_to = panel)]
            self,
            async move {
                let (client, name) = (ui.client.clone(), written.clone());
                let found = gio::spawn_blocking(move || client.find_emoji(&name, FOUND)).await;
                if panel.imp().asked.get() != asked {
                    return;
                }
                let found = found.ok().and_then(Result::ok).unwrap_or_default();
                let found: Vec<Offered> = found.into_iter().filter(|emoji| emoji.since <= drawn).collect();
                let mut top = px(8);
                let mut lines = Vec::new();
                for row in found.chunks(ACROSS) {
                    let row = Line::Emojis(row.to_vec());
                    let begins = top;
                    top += row.height();
                    lines.push((begins, row));
                }
                if lines.is_empty() {
                    lines.push((0, Line::Nothing(written)));
                    top = 0;
                }
                panel.show(lines, top);
            }
        ));
    }
}

/// The version of Unicode's emoji up to which this computer's font has them.
/// Newer ones would be boxes, or two pictures instead of one.
pub fn drawn_until(widget: &gtk::Widget) -> f32 {
    thread_local!(static KNOWN: OnceCell<f32> = const { OnceCell::new() });
    KNOWN.with(|known| {
        *known.get_or_init(|| {
            // One for each version that isn't put together from others.
            let mut newest: Vec<&emoji::Emoji> = Vec::new();
            for emoji in emoji::all().iter().filter(|emoji| emoji.text.chars().count() == 1) {
                if newest.iter().all(|other| other.since != emoji.since) {
                    newest.push(emoji);
                }
            }
            newest.sort_by(|a, b| b.since.total_cmp(&a.since));
            let there =
                |emoji: &&&emoji::Emoji| widget.create_pango_layout(Some(emoji.text)).unknown_glyphs_count() == 0;
            newest.iter().find(there).map_or(f32::MAX, |emoji| emoji.since)
        })
    })
}
