//! What could be meant while writing an `@` in a group, or a `:` and the
//! start of an emoji's name: the people or emoji it could be, above the box.
//! Up and Down choose, Enter or Tab takes it.

use tether_core::emoji;

use super::*;

/// As many as fit without covering the conversation.
const SHOWN: usize = 6;
/// Marks the names of this account's own emoji in what's being written.
const OWN: &str = "own-emoji";

/// The list over one box to write in.
pub(super) struct Mentions {
    view: Weak<ConversationView>,
    input: gtk::TextView,
    popover: gtk::Popover,
    list: gtk::ListBox,
    offers: RefCell<Vec<Offer>>,
    /// Escape was pressed over this: not offered again.
    refused: RefCell<Option<String>>,
}

#[derive(Clone, PartialEq)]
enum Offer {
    Person {
        name: String,
        picture: Option<gdk::Texture>,
    },
    Emoji(Offered),
    /// Make one that's called what was written.
    New,
}

impl Offer {
    fn line(&self, ui: &Ui) -> gtk::Box {
        let line = gtk::Box::builder().spacing(px(10)).build();
        let side = among_letters(24);
        let (face, name): (gtk::Widget, _) = match self {
            Self::Person { name, picture } => (pictures::avatar(24, name, picture.as_ref()).upcast(), name.as_str()),
            Self::Emoji(emoji) => match &emoji.custom {
                Some(custom) => {
                    let face = ui.emojis.face(&ui.client, &custom.id(), &custom.name, side);
                    face.set_width_request(side);
                    (face.upcast(), emoji.name.as_str())
                }
                None => {
                    let face = gtk::Label::builder().label(&emoji.text).width_request(side);
                    (face.css_classes(["offered-emoji"]).build().upcast(), emoji.name.as_str())
                }
            },
            Self::New => {
                let plus = gtk::Image::builder().icon_name("list-add-symbolic").width_request(side).build();
                (plus.upcast(), "New Emoji…")
            }
        };
        line.append(&face);
        let label = gtk::Label::new(Some(name));
        if let Self::Person { name, .. } = self {
            look::dye(&label, look::hue_of(name), false);
        }
        line.append(&label);
        if matches!(self, Self::Emoji(Offered { custom: Some(_), .. })) {
            let yours = gtk::Label::builder().label("Yours").halign(gtk::Align::End).hexpand(true).build();
            yours.add_css_class("yours");
            line.append(&yours);
        }
        line
    }
}

impl Drop for Mentions {
    fn drop(&mut self) {
        self.popover.unparent();
    }
}

/// The `@name` or `:name` being written, up to the cursor.
fn being_written(before: &str) -> Option<String> {
    let mention = words::mention_before(before).map(|name| format!("@{name}"));
    mention.or_else(|| emoji::before(before).map(|name| format!(":{name}"))).map(|name| name.to_lowercase())
}

impl Mentions {
    /// For what's written in `input`, a part of `frame`: the people are those
    /// in this chat.
    pub fn new(view: &Rc<ConversationView>, input: &gtk::TextView, frame: &gtk::Box) -> Rc<Self> {
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Browse).build();
        list.add_css_class("navigation-sidebar");
        list.add_css_class("picker");
        // A line over what isn't one of them.
        list.set_header_func(|row, _| {
            let line = row.has_css_class("new").then(|| gtk::Separator::new(gtk::Orientation::Horizontal));
            row.set_header(line.as_ref());
        });
        let popover = gtk::Popover::builder()
            .child(&list)
            .autohide(false)
            .can_focus(false)
            .has_arrow(false)
            .position(gtk::PositionType::Top)
            .css_classes(["mentions"])
            .build();
        #[cfg(windows)]
        crate::frame::leave_keyboard(&popover);
        popover.set_parent(frame);
        crate::look::pops(&popover);
        let mentions = Rc::new(Self {
            view: Rc::downgrade(view),
            input: input.clone(),
            popover,
            list,
            offers: RefCell::default(),
            refused: RefCell::default(),
        });
        mentions.begin();
        mentions
    }

    fn begin(self: &Rc<Self>) {
        self.list.connect_row_activated(clone!(
            #[weak(rename_to = mentions)]
            self,
            move |_, row| mentions.take_offered(row.index() as usize)
        ));
        let buffer = self.input.buffer();
        buffer.connect_cursor_position_notify(clone!(
            #[weak(rename_to = mentions)]
            self,
            move |_| mentions.offer()
        ));
        let focus = gtk::EventControllerFocus::new();
        focus.connect_leave(clone!(
            #[weak(rename_to = mentions)]
            self,
            move |_| mentions.popover.popdown()
        ));
        self.input.add_controller(focus);
        // A name written out with its second `:` turns into the emoji.
        buffer.connect_insert_text(clone!(
            #[weak(rename_to = mentions)]
            self,
            move |_, _, text| {
                if text == ":" {
                    // Once it's there: not while it's being put in.
                    glib::idle_add_local_once(move || mentions.take_written());
                }
            }
        ));
        buffer.connect_changed(clone!(
            #[weak(rename_to = mentions)]
            self,
            move |_| mentions.mark_own()
        ));
        if let Some(ui) = self.ui() {
            ui.emojis.when_changed(
                &self.input,
                clone!(
                    #[weak(rename_to = mentions)]
                    self,
                    move || mentions.mark_own()
                ),
            );
        }
        self.mark_own();
    }

    fn ui(&self) -> Option<Rc<Ui>> {
        self.view.upgrade()?.ui.upgrade()
    }

    /// The names of this account's own emoji are in its own colour: those will
    /// be pictures.
    fn mark_own(&self) {
        let Some(ui) = self.ui() else { return };
        let buffer = self.input.buffer();
        let (start, end) = buffer.bounds();
        let table = buffer.tag_table();
        let there = table.lookup(OWN);
        let own = ui.emojis.own();
        let text = buffer.text(&start, &end, true);
        let is_own = |name: &str| own.iter().any(|emoji| emoji.name.eq_ignore_ascii_case(name));
        let names = emoji::names(&text, is_own);
        if names.is_empty() && there.is_none() {
            return;
        }
        let tag = there.unwrap_or_else(|| {
            let tag = gtk::TextTag::new(Some(OWN));
            table.add(&tag);
            tag
        });
        tag.set_foreground_rgba(Some(&look::mine().line()));
        buffer.remove_tag(&tag, &start, &end);
        for name in emoji::counted(&text, &names, |piece| piece.chars().count()) {
            let [start, end] = [name.start, name.end].map(|letters| buffer.iter_at_offset(letters as i32));
            buffer.apply_tag(&tag, &start, &end);
        }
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
    fn people_called(&self, wanted: &str) -> Vec<Offer> {
        let (Some(view), Some(ui)) = (self.view.upgrade(), self.ui()) else { return Vec::new() };
        let people = view.others.borrow();
        let mut found: Vec<_> = people.iter().filter(|person| person.username.contains(wanted)).collect();
        found.sort_by_key(|person| !person.username.starts_with(wanted));
        found.truncate(SHOWN);
        // Written out already.
        if found.len() == 1 && found[0].username == wanted {
            found.clear();
        }
        let offer =
            |person: &&Person| Offer::Person { name: person.username.clone(), picture: ui.picture(&person.user_id) };
        found.iter().map(offer).collect()
    }

    /// The `@name` or `:name` that something is to be offered for now.
    fn wanted(&self) -> Option<String> {
        let written = being_written(&self.before_cursor());
        if written.is_none() {
            self.refused.take();
        }
        written.filter(|written| self.refused.borrow().as_ref() != Some(written) && self.input.has_focus())
    }

    fn offer(self: &Rc<Self>) {
        let Some(written) = self.wanted() else { return self.show_offers(Vec::new(), "") };
        let Some(name) = written.strip_prefix(':').map(str::to_owned) else {
            return self.show_offers(self.people_called(&written[1..]), &written);
        };
        let Some(ui) = self.ui() else { return };
        let client = ui.client.clone();
        glib::spawn_future_local(clone!(
            #[weak(rename_to = mentions)]
            self,
            async move {
                let found = gio::spawn_blocking(move || client.find_emoji(&name, SHOWN)).await;
                // More is written by now.
                if mentions.wanted().as_ref() != Some(&written) {
                    return;
                }
                let drawn = emojis::drawn_until(mentions.input.upcast_ref());
                let found = found.ok().and_then(Result::ok).unwrap_or_default();
                let mut offers: Vec<_> =
                    found.into_iter().filter(|emoji| emoji.since <= drawn).map(Offer::Emoji).collect();
                if !offers.is_empty() {
                    offers.push(Offer::New);
                }
                mentions.show_offers(offers, &written);
            }
        ));
    }

    /// Have these over what's `written`, or nothing.
    fn show_offers(&self, offers: Vec<Offer>, written: &str) {
        let Self { popover, list, .. } = self;
        let Some(ui) = self.ui().filter(|_| !offers.is_empty()) else {
            self.offers.borrow_mut().clear();
            return popover.popdown();
        };
        if *self.offers.borrow() != offers {
            list.remove_all();
            for offer in &offers {
                let row = gtk::ListBoxRow::builder().child(&offer.line(&ui)).build();
                if *offer == Offer::New {
                    row.add_css_class("new");
                }
                list.append(&row);
            }
            list.select_row(list.row_at_index(0).as_ref());
            *self.offers.borrow_mut() = offers;
        }
        // Over the `@` or `:`, so it doesn't move while the name is written.
        let buffer = self.input.buffer();
        let mut at = buffer.iter_at_mark(&buffer.get_insert());
        at.backward_chars(written.chars().count() as i32);
        let place = self.input.iter_location(&at);
        let (x, y) = self.input.buffer_to_window_coords(gtk::TextWindowType::Widget, place.x(), place.y());
        if let Some(parent) = popover.parent()
            && let Some(point) = self.input.compute_point(&parent, &gtk::graphene::Point::new(x as f32, y as f32))
        {
            popover.set_halign(gtk::Align::Start);
            // Where there's no room above, it goes under the whole box, not over what's being written.
            let high = (parent.height() - point.y() as i32).max(1);
            popover.set_pointing_to(Some(&gdk::Rectangle::new(point.x() as i32, point.y() as i32, 1, high)));
        }
        popover.popup();
    }

    /// Whether that key was for choosing one of them.
    pub fn key(self: &Rc<Self>, key: gdk::Key) -> bool {
        if !self.popover.is_visible() || self.offers.borrow().is_empty() {
            return false;
        }
        let list = &self.list;
        let at = list.selected_row().map_or(0, |row| row.index());
        let count = self.offers.borrow().len() as i32;
        match key {
            gdk::Key::Up => list.select_row(list.row_at_index((at + count - 1) % count).as_ref()),
            gdk::Key::Down => list.select_row(list.row_at_index((at + 1) % count).as_ref()),
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::Tab => self.take_offered(at as usize),
            gdk::Key::Escape => {
                *self.refused.borrow_mut() = being_written(&self.before_cursor());
                self.offers.borrow_mut().clear();
                self.popover.popdown();
            }
            _ => return false,
        }
        true
    }

    fn take_offered(self: &Rc<Self>, at: usize) {
        let Some(offer) = self.offers.borrow().get(at).cloned() else { return };
        self.popover.popdown();
        let Some(written) = being_written(&self.before_cursor()) else { return };
        let letters = written.chars().count();
        match offer {
            Offer::Person { name, .. } => self.put_in_place(letters, &format!("@{name} ")),
            Offer::Emoji(emoji) => self.put_in_place(letters, &format!("{} ", emoji.text)),
            Offer::New => return self.make_written(&written),
        }
        self.input.grab_focus();
    }

    /// Make an emoji that's called what's written before the cursor (`:name`),
    /// which takes the place of that.
    fn make_written(self: &Rc<Self>, written: &str) {
        let Some(ui) = self.ui() else { return };
        let buffer = self.input.buffer();
        let end = buffer.iter_at_mark(&buffer.get_insert());
        let mut start = end;
        start.backward_chars(written.chars().count() as i32);
        let (start, end) = (buffer.create_mark(None, &start, true), buffer.create_mark(None, &end, false));
        emojis::make(
            &ui,
            ui.window.upcast_ref(),
            &written[1..],
            clone!(
                #[weak(rename_to = mentions)]
                self,
                move |made| {
                    let buffer = mentions.input.buffer();
                    buffer.place_cursor(&buffer.iter_at_mark(&end));
                    let written = buffer.iter_at_mark(&end).offset() - buffer.iter_at_mark(&start).offset();
                    mentions.put_in_place(written as usize, &format!("{} ", made.text));
                    mentions.input.grab_focus();
                }
            ),
        );
    }

    /// `:fire:` turns into the emoji. The name of one that somebody made stays
    /// one: it's a picture once it's sent.
    fn take_written(&self) {
        let Some(ui) = self.ui() else { return };
        if let Some((text, written)) = tether_core::emoji_in_place(&self.before_cursor(), &ui.emojis.own()) {
            self.put_in_place(written, text);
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
