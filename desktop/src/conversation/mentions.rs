//! Someone's name while writing an `@` in a group: the people it could be,
//! above the box. Up and Down choose, Enter or Tab takes it.

use super::*;

/// As many as fit without covering the conversation.
const SHOWN: usize = 6;

pub(super) struct Mentions {
    popover: gtk::Popover,
    list: gtk::ListBox,
    names: RefCell<Vec<String>>,
    /// Escape was pressed over this one: not offered again.
    refused: RefCell<Option<String>>,
}

impl Mentions {
    pub fn new(parent: &gtk::Box) -> Self {
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).build();
        list.add_css_class("navigation-sidebar");
        list.add_css_class("picker");
        let popover = gtk::Popover::builder()
            .child(&list)
            .autohide(false)
            .can_focus(false)
            .has_arrow(false)
            .position(gtk::PositionType::Top)
            .css_classes(["mentions"])
            .build();
        popover.set_parent(parent);
        Self { popover, list, names: RefCell::default(), refused: RefCell::default() }
    }
}

impl ConversationView {
    pub(super) fn add_mentions(self: &Rc<Self>) {
        self.mentions.list.connect_row_activated(clone!(
            #[weak(rename_to = view)]
            self,
            move |_, row| view.take_mention(row.index() as usize)
        ));
        self.input.buffer().connect_cursor_position_notify(clone!(
            #[weak(rename_to = view)]
            self,
            move |_| view.offer_mentions()
        ));
        let focus = gtk::EventControllerFocus::new();
        focus.connect_leave(clone!(
            #[weak(rename_to = view)]
            self,
            move |_| view.mentions.popover.popdown()
        ));
        self.input.add_controller(focus);
    }

    /// What's written up to the cursor.
    fn before_cursor(&self) -> String {
        let buffer = self.input.buffer();
        let cursor = buffer.iter_at_mark(&buffer.get_insert());
        let mut start = cursor;
        start.set_line_offset(0);
        buffer.text(&start, &cursor, false).to_string()
    }

    fn offer_mentions(&self) {
        let before = self.before_cursor();
        let wanted = words::mention_before(&before).map(str::to_lowercase);
        let refused = self.mentions.refused.borrow().clone();
        let people = match (&wanted, self.ui.upgrade()) {
            (Some(wanted), Some(ui)) if refused.as_ref() != Some(wanted) && self.input.has_focus() => {
                let people = self.others.borrow();
                // Those it starts first, then those it's in.
                let mut found: Vec<_> =
                    people.iter().filter(|person| person.username.contains(wanted.as_str())).cloned().collect();
                found.sort_by_key(|person| !person.username.starts_with(wanted.as_str()));
                found.truncate(SHOWN);
                // Written out already.
                if found.len() == 1 && found[0].username == *wanted {
                    found.clear();
                }
                found.into_iter().map(|person| (ui.picture(&person.user_id), person.username)).collect()
            }
            _ => Vec::new(),
        };
        if wanted.is_none() {
            self.mentions.refused.take();
        }
        let names: Vec<String> = people.iter().map(|(_, name)| name.clone()).collect();
        if names.is_empty() {
            self.mentions.names.borrow_mut().clear();
            return self.mentions.popover.popdown();
        }
        if *self.mentions.names.borrow() != names {
            self.mentions.list.remove_all();
            for (picture, name) in &people {
                let line = gtk::Box::builder().spacing(10).build();
                line.append(&pictures::avatar(24, name, picture.as_ref()));
                line.append(&gtk::Label::new(Some(name)));
                self.mentions.list.append(&line);
            }
            self.mentions.list.select_row(self.mentions.list.row_at_index(0).as_ref());
            *self.mentions.names.borrow_mut() = names;
        }
        // Over the `@`, so it doesn't move while the name is written.
        let buffer = self.input.buffer();
        let mut at = buffer.iter_at_mark(&buffer.get_insert());
        at.backward_chars(wanted.map_or(0, |wanted| wanted.chars().count() as i32 + 1));
        let place = self.input.iter_location(&at);
        let (x, y) = self.input.buffer_to_window_coords(gtk::TextWindowType::Widget, place.x(), place.y());
        if let Some(parent) = self.mentions.popover.parent()
            && let Some(point) = self.input.compute_point(&parent, &gtk::graphene::Point::new(x as f32, y as f32))
        {
            self.mentions.popover.set_halign(gtk::Align::Start);
            self.mentions.popover.set_pointing_to(Some(&gdk::Rectangle::new(point.x() as i32, point.y() as i32, 1, 1)));
        }
        self.mentions.popover.popup();
    }

    /// Whether that key was for choosing someone.
    pub(super) fn mention_key(&self, key: gdk::Key) -> bool {
        if !self.mentions.popover.is_visible() || self.mentions.names.borrow().is_empty() {
            return false;
        }
        let list = &self.mentions.list;
        let at = list.selected_row().map_or(0, |row| row.index());
        let count = self.mentions.names.borrow().len() as i32;
        match key {
            gdk::Key::Up => list.select_row(list.row_at_index((at + count - 1) % count).as_ref()),
            gdk::Key::Down => list.select_row(list.row_at_index((at + 1) % count).as_ref()),
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::Tab => self.take_mention(at as usize),
            gdk::Key::Escape => {
                let before = self.before_cursor();
                *self.mentions.refused.borrow_mut() = words::mention_before(&before).map(str::to_lowercase);
                self.mentions.names.borrow_mut().clear();
                self.mentions.popover.popdown();
            }
            _ => return false,
        }
        true
    }

    fn take_mention(&self, at: usize) {
        let Some(name) = self.mentions.names.borrow().get(at).cloned() else { return };
        let before = self.before_cursor();
        let written = words::mention_before(&before).map_or(0, |written| written.chars().count()) as i32;
        let buffer = self.input.buffer();
        let mut end = buffer.iter_at_mark(&buffer.get_insert());
        let mut start = end;
        start.backward_chars(written);
        buffer.begin_user_action();
        buffer.delete(&mut start, &mut end);
        buffer.insert_at_cursor(&format!("{name} "));
        buffer.end_user_action();
        self.mentions.popover.popdown();
        self.input.grab_focus();
    }
}
