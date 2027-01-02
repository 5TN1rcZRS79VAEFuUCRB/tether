//! The window in which a picture or a GIF becomes an emoji. The same one gives
//! an emoji another name, or somebody else's a name that's still free.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use adw::prelude::*;
use gtk::{
    gdk, gio,
    glib::{self, clone},
};
use tether_core::{CustomEmoji, EmojiPicture, Naming, Offered, naming, shape};

use super::{Made, Read, pixels, read};
use crate::{
    clock, dialogs, look,
    pictures::{self, UNREADABLE},
    ui::Ui,
    zoom::{among_letters, px},
};

/// How large it is in the tile.
const SIDE: i32 = 92;
/// As much as pictures that don't move are kept, in pixels.
const KEPT: u32 = 192;
/// How wide the window is, if there's room.
const WIDE: i32 = 420;
/// Nobody makes an emoji of a file that's longer.
const LONGEST: i64 = 100_000_000;

enum About {
    New,
    /// One of this account's own.
    Own(CustomEmoji),
    /// Somebody else's.
    Theirs(CustomEmoji),
}

struct Making {
    ui: Weak<Ui>,
    dialog: adw::Dialog,
    about: About,
    /// As it's kept.
    picture: RefCell<Option<glib::Bytes>>,
    /// Where it's shown, as in `sides`.
    places: [adw::Bin; 3],
    name: gtk::Text,
    /// Stands there until there's a name: GtkText cuts its own one off.
    unnamed: gtk::Label,
    hint: gtk::Label,
    done: gtk::Button,
    /// The name out of the last file's, which the next one's takes the place of.
    suggested: RefCell<String>,
    /// What didn't work.
    wrong: RefCell<Option<String>>,
    /// Counts the files: only the last one is taken.
    asked: Cell<u32>,
    /// A file is being read, or it's being added.
    reading: Cell<bool>,
    adding: Cell<bool>,
    added: Box<dyn Fn(&Offered)>,
}

/// Make a new one, which could be called `name`. `added` gets it then.
pub fn make(ui: &Rc<Ui>, over: &gtk::Widget, name: &str, added: impl Fn(&Offered) + 'static) {
    Making::open(ui, over, About::New, name, Box::new(added));
}

/// Give one of this account's own another name, or delete it.
pub(super) fn change(ui: &Rc<Ui>, over: &gtk::Widget, emoji: &CustomEmoji) {
    Making::open(ui, over, About::Own(emoji.clone()), &emoji.name, Box::new(|_| ()));
}

/// Keep somebody else's as one of this account's own.
pub fn save(ui: &Rc<Ui>, emoji: &CustomEmoji) {
    if ui.emojis.own().iter().any(|own| own.name == emoji.name) {
        let saved = clone!(
            #[weak]
            ui,
            move |saved: &Offered| ui.toast(&format!("Saved as {}.", saved.text))
        );
        return Making::open(ui, ui.window.upcast_ref(), About::Theirs(emoji.clone()), &emoji.name, Box::new(saved));
    }
    let (ui, client, id, name) = (ui.clone(), ui.client.clone(), emoji.id(), emoji.name.clone());
    glib::spawn_future_local(async move {
        let called = name.clone();
        match gio::spawn_blocking(move || client.save_emoji(&id, &called)).await {
            Ok(Ok(())) => ui.toast(&format!("Saved. Write :{name}: to use it.")),
            Ok(Err(error)) => ui.toast(&error.to_string()),
            Err(_) => ui.toast("Couldn't save it."),
        }
    });
}

/// What's kept of a file, and how that looks: a small picture, or a small GIF of
/// one that moves.
fn prepare(file: &glib::Bytes, longest: usize) -> Result<(glib::Bytes, Read), String> {
    let still = if shape::moves(file) { None } else { Some(pictures::small_png(file, KEPT).ok_or(UNREADABLE)?) };
    let small = tether_core::emoji_out_of(still.as_ref().unwrap_or(file)).map_err(|error| error.to_string())?;
    let looks = read(small.clone(), longest).ok_or(UNREADABLE)?;
    Ok((glib::Bytes::from_owned(small), looks))
}

/// How large it is in the tile, in a line and in a reaction.
fn sides() -> [i32; 3] {
    [px(SIDE), among_letters(22), among_letters(19)]
}

/// An empty place for one.
fn place(side: i32) -> adw::Bin {
    adw::Bin::builder()
        .width_request(side)
        .height_request(side)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .css_classes(["no-emoji"])
        .build()
}

impl Making {
    fn open(ui: &Rc<Ui>, over: &gtk::Widget, about: About, name: &str, added: Box<dyn Fn(&Offered)>) {
        let (title, verb) = match about {
            About::New => ("New Emoji", "Add Emoji"),
            About::Own(_) => ("Change Emoji", "Save"),
            About::Theirs(_) => ("Save Emoji", "Save"),
        };
        let making = Rc::new(Self {
            ui: Rc::downgrade(ui),
            dialog: adw::Dialog::builder().title(title).content_width(px(WIDE)).build(),
            about,
            picture: RefCell::default(),
            places: sides().map(place),
            name: gtk::Text::builder()
                .text(name)
                .max_length(32)
                .max_width_chars(36)
                .propagate_text_width(true)
                .activates_default(true)
                .input_hints(gtk::InputHints::NO_SPELLCHECK | gtk::InputHints::LOWERCASE | gtk::InputHints::NO_EMOJI)
                .build(),
            unnamed: gtk::Label::builder().label("name").css_classes(["dim-label"]).build(),
            hint: gtk::Label::builder().wrap(true).xalign(0.0).css_classes(["emoji-hint"]).build(),
            done: gtk::Button::builder().label(verb).css_classes(["suggested-action", "pill"]).build(),
            suggested: RefCell::default(),
            wrong: RefCell::default(),
            asked: Cell::default(),
            reading: Cell::default(),
            adding: Cell::default(),
            added,
        });
        making.build(ui);
        making.settle();
        if let About::Own(emoji) | About::Theirs(emoji) = &making.about {
            glib::spawn_future_local(making.clone().find(emoji.id()));
        }
        // Until it's closed: they hold on to each other.
        let kept = RefCell::new(Some(making.clone()));
        making.dialog.connect_closed(move |_| drop(kept.take()));
        making.dialog.present(Some(over));
    }

    fn build(self: &Rc<Self>, ui: &Rc<Ui>) {
        let new = matches!(self.about, About::New);
        let first = gtk::Box::new(gtk::Orientation::Horizontal, px(18));
        first.append(&self.tile(new));
        first.append(&self.preview(ui));

        let colon = || gtk::Label::builder().label(":").css_classes(["dim-label"]).build();
        let field = gtk::Box::builder().css_classes(["emoji-name"]).margin_top(px(20)).build();
        field.set_cursor_from_name(Some("text"));
        field.append(&colon());
        field.append(&self.name);
        field.append(&self.unnamed);
        field.append(&colon());
        // Room for the cursor.
        self.name.set_size_request(px(2), -1);
        self.name.update_property(&[gtk::accessible::Property::Label("Name")]);
        self.name.connect_changed(clone!(
            #[weak(rename_to = making)]
            self,
            move |_| making.written()
        ));
        // All of it is where to write, not only as much as the name takes.
        let click = gtk::GestureClick::new();
        click.connect_pressed(clone!(
            #[weak(rename_to = making)]
            self,
            move |_, _, _, _| {
                if !making.name.has_focus() {
                    making.name.grab_focus_without_selecting();
                    making.name.set_position(-1);
                }
            }
        ));
        field.add_controller(click);

        self.done.set_margin_top(px(18));
        self.done.connect_clicked(clone!(
            #[weak(rename_to = making)]
            self,
            move |_| {
                glib::spawn_future_local(making.finish());
            }
        ));
        self.dialog.set_default_widget(Some(&self.done));

        let column = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .margin_start(px(18))
            .margin_end(px(18))
            .margin_top(px(6))
            .margin_bottom(px(18))
            .build();
        column.append(&first);
        column.append(&field);
        column.append(&self.hint);
        column.append(&self.done);
        if matches!(self.about, About::Own(_)) {
            let delete = gtk::Button::builder().label("Delete…").css_classes(["flat", "pill", "error"]).build();
            delete.set_margin_top(px(8));
            delete.connect_clicked(clone!(
                #[weak(rename_to = making)]
                self,
                move |_| {
                    glib::spawn_future_local(making.delete());
                }
            ));
            column.append(&delete);
        }
        // For a window that's smaller than that.
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .child(&column)
            .build();
        let toolbar = adw::ToolbarView::builder().css_classes(["emoji-making"]).build();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&look::Melts::new(&scroller)));
        self.dialog.set_child(Some(&toolbar));
        if new {
            self.take_whats_given(&toolbar);
        } else {
            self.dialog.set_focus(Some(&self.name));
        }
    }

    /// The picture, large, and what chooses another.
    fn tile(self: &Rc<Self>, new: bool) -> gtk::Widget {
        let tile = adw::Bin::builder().child(&self.places[0]).css_classes(["emoji-tile"]).build();
        tile.set_size_request(px(118), px(118));
        tile.set_valign(gtk::Align::Start);
        if !new {
            return tile.upcast();
        }
        let sign = gtk::Image::builder().icon_name("image-x-generic-symbolic").pixel_size(px(40)).build();
        sign.add_css_class("dim-label");
        self.places[0].set_child(Some(&sign));
        self.places[0].remove_css_class("no-emoji");
        // The badge hangs over its corner.
        tile.set_margin_end(px(7));
        tile.set_margin_bottom(px(7));
        let badge = gtk::Image::builder()
            .icon_name("image-x-generic-symbolic")
            .halign(gtk::Align::End)
            .valign(gtk::Align::End)
            .css_classes(["picture-badge"])
            .build();
        let over = gtk::Overlay::builder().child(&tile).build();
        over.add_overlay(&badge);
        look::wear(&over, look::mine());
        let choose = gtk::Button::builder()
            .child(&over)
            .tooltip_text("Choose a Picture…")
            .valign(gtk::Align::Start)
            .css_classes(["flat", "emoji-choose"])
            .build();
        choose.connect_clicked(clone!(
            #[weak(rename_to = making)]
            self,
            move |_| {
                glib::spawn_future_local(making.choose());
            }
        ));
        choose.upcast()
    }

    /// How it will look in a message and as a reaction.
    fn preview(&self, ui: &Rc<Ui>) -> gtk::Box {
        let name = ui.client.username();
        let heading = gtk::Box::builder().spacing(px(8)).css_classes(["message-heading"]).build();
        let sender = gtk::Label::builder().label(&name).css_classes(["sender"]).build();
        sender.set_ellipsize(gtk::pango::EllipsizeMode::End);
        look::dye(&sender, look::hue_of(&name), false);
        heading.append(&sender);
        if let Ok(now) = glib::DateTime::now_local() {
            let time = gtk::Label::builder().label(clock::time(&now)).css_classes(["meta"]).build();
            heading.append(&time);
        }
        let line = gtk::Box::new(gtk::Orientation::Horizontal, px(4));
        line.append(&gtk::Label::new(Some("look at this")));
        line.append(&self.places[1]);
        let both = gtk::Box::new(gtk::Orientation::Horizontal, px(5));
        both.append(&self.places[2]);
        both.append(&gtk::Label::new(Some("2")));
        let pill = gtk::Button::builder().child(&both).css_classes(["reaction", "mine"]).build();
        pill.set_halign(gtk::Align::Start);
        pill.set_margin_top(px(4));
        let message = gtk::Box::new(gtk::Orientation::Vertical, px(2));
        message.append(&heading);
        message.append(&line);
        message.append(&pill);
        let preview = gtk::Box::builder().spacing(px(10)).valign(gtk::Align::Center).hexpand(true).build();
        let me = ui.client.account().user_id;
        let avatar = pictures::avatar(36, &name, ui.picture(&me).as_ref());
        avatar.set_valign(gtk::Align::Start);
        preview.append(&avatar);
        preview.append(&message);
        look::wear(&preview, look::mine());
        // Only to look at.
        preview.set_can_target(false);
        preview.set_can_focus(false);
        preview.update_state(&[gtk::accessible::State::Hidden(true)]);
        preview
    }

    /// The window counts on one line for what's under the name, also when
    /// that takes two.
    fn fit(&self) {
        let Some(content) = self.dialog.child() else { return };
        let wide = if content.width() > 0 { content.width() } else { px(WIDE) };
        let (_, high, ..) = content.measure(gtk::Orientation::Vertical, wide);
        self.dialog.set_content_height(high);
    }

    /// A picture that's dropped on the window, or pasted.
    fn take_whats_given(self: &Rc<Self>, window: &adw::ToolbarView) {
        let target = gtk::DropTarget::new(glib::Type::INVALID, gdk::DragAction::COPY);
        // A browser has the picture itself, and where it's from.
        target.set_types(&[gdk::Texture::static_type(), gdk::FileList::static_type()]);
        // Before the name, which would take a file's path.
        target.set_propagation_phase(gtk::PropagationPhase::Capture);
        target.connect_drop(clone!(
            #[weak(rename_to = making)]
            self,
            #[upgrade_or]
            false,
            move |_, value, _, _| {
                if let Ok(picture) = value.get::<gdk::Texture>() {
                    glib::spawn_future_local(making.take_drawn(picture));
                    return true;
                }
                let files = value.get::<gdk::FileList>().map(|list| list.files()).unwrap_or_default();
                let Some(file) = files.into_iter().find(|file| file.path().is_some()) else { return false };
                glib::spawn_future_local(making.take_file(file));
                true
            }
        ));
        window.add_controller(target);
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        keys.connect_key_pressed(clone!(
            #[weak(rename_to = making)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, state| {
                let with = |other| state.contains(other);
                let pastes = matches!(key, gdk::Key::v | gdk::Key::V) && with(gdk::ModifierType::CONTROL_MASK)
                    || key == gdk::Key::Insert && with(gdk::ModifierType::SHIFT_MASK);
                let clipboard = making.dialog.clipboard();
                if !pastes || !has_picture(&clipboard) {
                    return glib::Propagation::Proceed;
                }
                glib::spawn_future_local(making.paste(clipboard));
                glib::Propagation::Stop
            }
        ));
        window.add_controller(keys);
    }

    async fn paste(self: Rc<Self>, clipboard: gdk::Clipboard) {
        #[cfg(windows)]
        let file = crate::copied::files().first().map(gio::File::for_path);
        #[cfg(not(windows))]
        let file = clipboard
            .read_value_future(gdk::FileList::static_type(), glib::Priority::DEFAULT)
            .await
            .ok()
            .and_then(|value| value.get::<gdk::FileList>().ok())
            .and_then(|list| list.files().into_iter().find(|file| file.path().is_some()));
        if let Some(file) = file {
            return self.take_file(file).await;
        }
        match pictures::copied(&clipboard).await {
            Ok(Some(picture)) => self.take_drawn(picture).await,
            _ => self.fail(UNREADABLE),
        }
    }

    async fn choose(self: Rc<Self>) {
        let Some(ui) = self.ui.upgrade() else { return };
        if let Some(file) = pictures::choose_file(&ui.window).await {
            self.take_file(file).await;
        }
    }

    async fn take_file(self: Rc<Self>, file: gio::File) {
        let name = file.basename().map(|name| tether_core::name_of_file(&name.to_string_lossy())).unwrap_or_default();
        let (size, flags) = (gio::FILE_ATTRIBUTE_STANDARD_SIZE, gio::FileQueryInfoFlags::NONE);
        let size = file.query_info_future(size, flags, glib::Priority::DEFAULT).await.map(|info| info.size());
        if size.is_ok_and(|size| size > LONGEST) {
            return self.fail("That file is too large for an emoji.");
        }
        match file.load_bytes_future().await {
            Ok((bytes, _)) => self.take(name, move || Some(bytes)).await,
            Err(error) => self.fail(&format!("Couldn't open that: {error}")),
        }
    }

    /// One that isn't a file.
    async fn take_drawn(self: Rc<Self>, picture: gdk::Texture) {
        self.take(String::new(), move || Some(picture.save_to_png_bytes())).await;
    }

    /// Make it of the file that `load` gets, which could be called `name`.
    async fn take(self: Rc<Self>, name: String, load: impl FnOnce() -> Option<glib::Bytes> + Send + 'static) {
        if self.adding.get() {
            return;
        }
        let asked = self.asked.get() + 1;
        self.asked.set(asked);
        self.reading.set(true);
        self.wrong.take();
        self.settle();
        let longest = pixels(SIDE);
        let prepared = gio::spawn_blocking(move || prepare(&load().ok_or(UNREADABLE)?, longest)).await;
        if self.asked.get() != asked {
            return;
        }
        self.reading.set(false);
        match prepared.unwrap_or_else(|_| Err(UNREADABLE.into())) {
            Ok((picture, looks)) => {
                *self.picture.borrow_mut() = Some(picture);
                self.show(looks);
                // Unless somebody wrote one.
                let suggested = self.name.text() == self.suggested.borrow().as_str();
                if suggested {
                    self.suggested.replace(name.clone());
                    self.name.set_text(&name);
                }
                self.settle();
                if suggested {
                    // To write another over it.
                    self.name.grab_focus();
                } else {
                    self.name.grab_focus_without_selecting();
                    self.name.set_position(-1);
                }
            }
            Err(why) => self.fail(&why),
        }
    }

    /// Show one that's there already.
    async fn find(self: Rc<Self>, id: String) {
        let Some(client) = self.ui.upgrade().map(|ui| ui.client.clone()) else { return };
        let longest = pixels(SIDE);
        let looks = gio::spawn_blocking(move || match client.emoji_picture(&id) {
            Ok(EmojiPicture::Here { bytes, .. }) => read(bytes, longest),
            _ => None,
        });
        if let Ok(Some(looks)) = looks.await {
            self.show(looks);
        }
    }

    fn show(&self, looks: Read) {
        let made = Made::alone(looks, SIDE);
        for (place, side) in self.places.iter().zip(sides()) {
            place.set_child(Some(&made.image(side, gtk::AccessibleRole::Presentation)));
            place.remove_css_class("no-emoji");
        }
    }

    fn fail(&self, why: &str) {
        self.reading.set(false);
        *self.wrong.borrow_mut() = Some(why.to_owned());
        self.settle();
    }

    /// Its name changed: put right what can't be in one.
    fn written(&self) {
        let text = self.name.text();
        let fine = tether_core::name_letters(&text);
        if fine != text {
            let before: String = text.chars().take(self.name.position() as usize).collect();
            self.name.set_text(&fine);
            self.name.set_position(tether_core::name_letters(&before).len() as i32);
            return;
        }
        self.wrong.take();
        self.settle();
    }

    /// Say what's missing, or how to use it, and let it be added once it can.
    fn settle(&self) {
        let name = self.name.text();
        look::shows(&self.unnamed, name.is_empty());
        let own = self.ui.upgrade().map(|ui| ui.emojis.own()).unwrap_or_default();
        let id = match &self.about {
            About::Own(emoji) => Some(emoji.id()),
            _ => None,
        };
        let missing = matches!(self.about, About::New) && self.picture.borrow().is_none();
        let wrong = self.wrong.borrow().clone();
        let wait = |says: &str| Naming { says: says.to_owned(), bad: false, fine: false };
        let Naming { says, bad, fine } = if self.reading.get() {
            wait("Reading that picture…")
        } else if missing {
            wait("Choose a picture or a GIF, or drop it here.")
        } else {
            naming(&name, &own, id.as_deref())
        };
        // The picture from before is still there, and can be added.
        let (says, bad) = wrong.map_or((says, bad), |wrong| (wrong, true));
        self.hint.set_label(&says);
        if bad {
            self.hint.add_css_class("error");
        } else {
            self.hint.remove_css_class("error");
        }
        self.fit();
        let adding = self.adding.get();
        self.done.set_sensitive(fine && !adding);
        if let Some(whole) = self.dialog.child() {
            whole.set_sensitive(!adding);
        }
        self.dialog.set_can_close(!adding);
    }

    async fn finish(self: Rc<Self>) {
        let Some(client) = self.ui.upgrade().map(|ui| ui.client.clone()) else { return };
        if !self.done.is_sensitive() || self.adding.replace(true) {
            return;
        }
        self.settle();
        let (name, picture) = (self.name.text().to_string(), self.picture.borrow().clone());
        let there = match &self.about {
            About::New => None,
            About::Own(emoji) | About::Theirs(emoji) => Some(emoji.clone()),
        };
        let kept = gio::spawn_blocking(move || match there {
            Some(emoji) => client.save_emoji(&emoji.id(), &name).map(|()| CustomEmoji { name, ..emoji }),
            None => client.add_emoji(&name, &picture.unwrap_or_else(|| glib::Bytes::from_static(&[]))),
        });
        let kept = kept.await;
        self.adding.set(false);
        match kept {
            Ok(Ok(emoji)) => {
                self.settle();
                self.dialog.close();
                let text = format!(":{}:", emoji.name);
                (self.added)(&Offered { text, name: emoji.name.clone(), custom: Some(emoji), since: 0.0 });
            }
            Ok(Err(error)) => self.fail(&error.to_string()),
            Err(_) => self.fail("That didn't work."),
        }
    }

    async fn delete(self: Rc<Self>) {
        let (Some(ui), About::Own(emoji)) = (self.ui.upgrade(), &self.about) else { return };
        let heading = format!("Delete “{}”?", emoji.name);
        let body = "It stays in the messages where you used it.";
        if !dialogs::confirm(&self.dialog, &heading, body, "Delete").await {
            return;
        }
        let (client, id) = (ui.client.clone(), emoji.id());
        match gio::spawn_blocking(move || client.remove_emoji(&id)).await {
            Ok(Ok(())) => {
                self.dialog.close();
            }
            Ok(Err(error)) => self.fail(&error.to_string()),
            Err(_) => self.fail("That didn't work."),
        }
    }
}

/// Whether there's one to paste. Of what a browser copied it's the picture
/// that's wanted here, not its address.
fn has_picture(clipboard: &gdk::Clipboard) -> bool {
    #[cfg(windows)]
    if crate::copied::any() {
        return true;
    }
    let formats = clipboard.formats();
    let words = formats.contain_mime_type("text/plain") && !formats.contain_mime_type("text/html");
    let picture = formats.mime_types().iter().any(|kind| kind.starts_with("image/"));
    formats.contains_type(gdk::FileList::static_type())
        || ((picture || formats.contains_type(gdk::Texture::static_type())) && !words)
}

#[cfg(test)]
mod tests {
    use image::{Delay, Frame, RgbaImage, codecs::gif::GifEncoder};

    use super::*;

    fn green(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_pixel(width, height, image::Rgba([0, 200, 0, 255]))
    }

    fn gif(pictures: usize) -> glib::Bytes {
        let mut file = Vec::new();
        let frame = |at: usize| {
            let mut picture = green(300, 200);
            (0..200).for_each(|y| picture.put_pixel(at as u32 * 40, y, image::Rgba([200, 0, 0, 255])));
            Frame::from_parts(picture, 0, 0, Delay::from_numer_denom_ms(100, 1))
        };
        let frames = (0..pictures).map(frame);
        GifEncoder::new(&mut file).encode_frames(frames).expect("a GIF");
        glib::Bytes::from_owned(file)
    }

    #[test]
    fn a_photo_gets_small() {
        let mut file = std::io::Cursor::new(Vec::new());
        green(1920, 1280).write_to(&mut file, image::ImageFormat::Bmp).expect("a picture");
        let (kept, (looks, moves)) = prepare(&glib::Bytes::from_owned(file.into_inner()), 112).expect("an emoji");
        assert_eq!(tether_core::shape::size_of(&kept), Some((KEPT, 128)));
        // Drawn out of one that's as large as it's shown, or somewhat larger.
        assert!((112..224).contains(&looks[0].width()));
        assert!(moves.is_none());
    }

    #[test]
    fn what_moves_goes_on_moving() {
        let (kept, (looks, moves)) = prepare(&gif(3), 112).expect("an emoji");
        assert!(shape::moves(&kept) && moves.is_some());
        assert!((112..224).contains(&looks[0].width()));
        // One picture is a picture.
        let (kept, (_, moves)) = prepare(&gif(1), 112).expect("an emoji");
        assert!(!shape::moves(&kept) && moves.is_none());
    }

    #[test]
    fn what_is_no_picture_is_said() {
        assert_eq!(prepare(&glib::Bytes::from_static(b"some words"), 112).err().as_deref(), Some(UNREADABLE));
    }
}
