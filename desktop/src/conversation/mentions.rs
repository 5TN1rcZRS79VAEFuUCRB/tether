//! What could be meant while writing an `@` in a group, or a `:` and the
//! start of an emoji's name: the people or emoji it could be, above the box.
//! Up and Down choose, Enter or Tab takes it.

use super::*;

/// As many as fit without covering the conversation.
const SHOWN: usize = 6;

pub(super) struct Mentions {
    popover: gtk::Popover,
    list: gtk::ListBox,
    offered: RefCell<Vec<Offered>>,
    /// Escape was pressed over this: not offered again.
    refused: RefCell<Option<String>>,
}

#[derive(Clone, PartialEq)]
struct Offered {
    /// What's shown before the name: their picture, or the emoji.
    face: Face,
    name: String,
}

#[derive(Clone, PartialEq)]
enum Face {
    Person(Option<gdk::Texture>),
    Emoji(String),
}

impl Offered {
    /// What stands in place of what was written.
    fn text(&self) -> String {
        match &self.face {
            Face::Person(_) => format!("@{} ", self.name),
            Face::Emoji(emoji) => format!("{emoji} "),
        }
    }

    fn line(&self) -> gtk::Box {
        let line = gtk::Box::builder().spacing(px(10)).build();
        match &self.face {
            Face::Person(picture) => line.append(&pictures::avatar(24, &self.name, picture.as_ref())),
            Face::Emoji(emoji) => line.append(
                &gtk::Label::builder().label(emoji).width_request(px(24)).css_classes(["offered-emoji"]).build(),
            ),
        }
        line.append(&gtk::Label::new(Some(&self.name)));
        line
    }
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
        Self { popover, list, offered: RefCell::default(), refused: RefCell::default() }
    }
}

/// The `@name` or `:name` being written, up to the cursor.
fn being_written(before: &str) -> Option<String> {
    let mention = words::mention_before(before).map(|name| format!("@{name}"));
    mention.or_else(|| words::emoji_before(before).map(|name| format!(":{name}"))).map(|name| name.to_lowercase())
}

impl ConversationView {
    pub(super) fn add_mentions(self: &Rc<Self>) {
        self.mentions.list.connect_row_activated(clone!(
            #[weak(rename_to = view)]
            self,
            move |_, row| view.take_offered(row.index() as usize)
        ));
        self.input.buffer().connect_cursor_position_notify(clone!(
            #[weak(rename_to = view)]
            self,
            move |_| view.offer()
        ));
        let focus = gtk::EventControllerFocus::new();
        focus.connect_leave(clone!(
            #[weak(rename_to = view)]
            self,
            move |_| view.mentions.popover.popdown()
        ));
        self.input.add_controller(focus);
        // A name written out with its second `:` turns into the emoji.
        self.input.buffer().connect_insert_text(clone!(
            #[weak(rename_to = view)]
            self,
            move |_, _, text| {
                if text == ":" {
                    // Once it's there: not while it's being put in.
                    glib::idle_add_local_once(move || view.take_written());
                }
            }
        ));
    }

    /// What's written up to the cursor.
    fn before_cursor(&self) -> String {
        let buffer = self.input.buffer();
        let cursor = buffer.iter_at_mark(&buffer.get_insert());
        let mut start = cursor;
        start.set_line_offset(0);
        buffer.text(&start, &cursor, false).to_string()
    }

    /// Everyone here it could be, those it starts first, then those it's in.
    fn people_called(&self, wanted: &str) -> Vec<Offered> {
        let Some(ui) = self.ui.upgrade() else { return Vec::new() };
        let people = self.others.borrow();
        let mut found: Vec<_> = people.iter().filter(|person| person.username.contains(wanted)).collect();
        found.sort_by_key(|person| !person.username.starts_with(wanted));
        found.truncate(SHOWN);
        // Written out already.
        if found.len() == 1 && found[0].username == wanted {
            found.clear();
        }
        let offered = |person: &&Person| Offered {
            face: Face::Person(ui.picture(&person.user_id)),
            name: person.username.clone(),
        };
        found.iter().map(offered).collect()
    }

    fn offer(&self) {
        let written = being_written(&self.before_cursor());
        let refused = self.mentions.refused.borrow().clone();
        let offered = match &written {
            Some(written) if refused.as_ref() != Some(written) && self.input.has_focus() => {
                match (written.strip_prefix('@'), written.strip_prefix(':')) {
                    (Some(name), _) => self.people_called(name),
                    (_, Some(name)) => emoji::find(name, SHOWN)
                        .into_iter()
                        .map(|(emoji, name)| Offered { face: Face::Emoji(emoji), name })
                        .collect(),
                    _ => Vec::new(),
                }
            }
            _ => Vec::new(),
        };
        if written.is_none() {
            self.mentions.refused.take();
        }
        if offered.is_empty() {
            self.mentions.offered.borrow_mut().clear();
            return self.mentions.popover.popdown();
        }
        if *self.mentions.offered.borrow() != offered {
            self.mentions.list.remove_all();
            for one in &offered {
                self.mentions.list.append(&one.line());
            }
            self.mentions.list.select_row(self.mentions.list.row_at_index(0).as_ref());
            *self.mentions.offered.borrow_mut() = offered;
        }
        // Over the `@` or `:`, so it doesn't move while the name is written.
        let buffer = self.input.buffer();
        let mut at = buffer.iter_at_mark(&buffer.get_insert());
        at.backward_chars(written.map_or(0, |written| written.chars().count() as i32));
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

    /// Whether that key was for choosing one of them.
    pub(super) fn mention_key(&self, key: gdk::Key) -> bool {
        if !self.mentions.popover.is_visible() || self.mentions.offered.borrow().is_empty() {
            return false;
        }
        let list = &self.mentions.list;
        let at = list.selected_row().map_or(0, |row| row.index());
        let count = self.mentions.offered.borrow().len() as i32;
        match key {
            gdk::Key::Up => list.select_row(list.row_at_index((at + count - 1) % count).as_ref()),
            gdk::Key::Down => list.select_row(list.row_at_index((at + 1) % count).as_ref()),
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::Tab => self.take_offered(at as usize),
            gdk::Key::Escape => {
                *self.mentions.refused.borrow_mut() = being_written(&self.before_cursor());
                self.mentions.offered.borrow_mut().clear();
                self.mentions.popover.popdown();
            }
            _ => return false,
        }
        true
    }

    fn take_offered(&self, at: usize) {
        let Some(offered) = self.mentions.offered.borrow().get(at).cloned() else { return };
        if let Some(written) = being_written(&self.before_cursor()) {
            self.put_in_place(written.chars().count(), &offered.text());
        }
        if let Face::Emoji(emoji) = &offered.face {
            emoji::used(emoji);
        }
        self.mentions.popover.popdown();
        self.input.grab_focus();
    }

    /// `:fire:` turns into the emoji.
    fn take_written(&self) {
        let before = self.before_cursor();
        let Some(name) = words::emoji_written(&before) else { return };
        if let Some(emoji) = emoji::named(name) {
            self.put_in_place(name.chars().count() + 2, &emoji);
            emoji::used(&emoji);
        }
    }

    /// `text` instead of that many letters before the cursor.
    fn put_in_place(&self, written: usize, text: &str) {
        let buffer = self.input.buffer();
        let mut end = buffer.iter_at_mark(&buffer.get_insert());
        let mut start = end;
        start.backward_chars(written as i32);
        buffer.begin_user_action();
        buffer.delete(&mut start, &mut end);
        buffer.insert_at_cursor(text);
        buffer.end_user_action();
    }
}
