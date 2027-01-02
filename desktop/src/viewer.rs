//! Photos and videos over all of the window, one after another: every one in
//! the conversation, with who sent it and when. Scroll or click to look
//! closer, drag to move about, the arrows for the next.
//!
//! They stay in the window, which can have the whole screen: a window of their
//! own that had that would come and go in the desktop's way, not out of the
//! chat, and some screens go black for a moment each time one comes or goes.

mod gallery;
mod photo;
mod places;

use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::{Rc, Weak},
    time::Duration,
};

use adw::prelude::*;
use gtk::{
    gdk, gio,
    glib::{self, clone},
};
use tether_core::{Attachment, Message, MessageBody, SharedKind, shape};

use crate::{clock, files, forward, look, media::Video, moving, pictures, ui::Ui, zoom::px};
use gallery::{Gallery, Shown};
use photo::Photo;
use places::Place;
pub use places::{brought_by, remember};

/// How many of a conversation's newest photos can be gone through.
const REACH: u32 = 1000;
/// The buttons go away once the pointer has been still this long.
const STILL: Duration = Duration::from_millis(2500);
/// Who has to wait longer than that for something to see is told so.
const WAITS: Duration = Duration::from_millis(400);
/// All of a photo is only read once somebody looks at it that long: whoever
/// holds the key down passes many.
const STAYS: Duration = Duration::from_millis(100);
/// So many to either side are ready to be seen.
const READY: isize = 3;
/// What's said about them changes in so many milliseconds.
const CHANGES: u32 = 150;
/// What's waiting to be sent is known as that.
const PICKED: &str = "picked";

/// Something to look at.
#[derive(Clone)]
pub struct Sight {
    pub attachment: Attachment,
    /// The message it came in; none for a link's picture.
    pub message: Option<Message>,
}

impl Sight {
    /// The same for its place on a page as for what's shown large.
    pub fn what(&self) -> String {
        let message = self.message.as_ref().map_or("", |message| message.id.as_str());
        format!("{message} {}", self.attachment.file_id())
    }
}

/// What can be looked at in these messages.
pub fn sights(messages: &[Message]) -> Vec<Sight> {
    messages
        .iter()
        .filter_map(|message| match &message.body {
            MessageBody::Attachment(attachment) if files::viewable(attachment) => {
                Some(Sight { attachment: attachment.clone(), message: Some(message.clone()) })
            }
            _ => None,
        })
        .collect()
}

/// Show what's in that message, with the rest of the conversation's photos
/// and videos to either side. It comes out of its place where `from` is.
pub fn show(ui: &Rc<Ui>, message: &Message, from: &impl IsA<gtk::Widget>) {
    show_all(ui, message, from, None);
}

/// Show only this one.
pub fn show_only(ui: &Rc<Ui>, sight: Sight, from: &impl IsA<gtk::Widget>) {
    Viewer::open(ui, vec![Item::sent(sight)], 0, from.as_ref(), None);
}

/// A video that plays in the chat: it goes on in here.
pub fn enlarge(ui: &Rc<Ui>, sight: &Sight, video: &Rc<Video>) {
    match &sight.message {
        Some(message) => show_all(ui, message, &video.root, Some(video)),
        None => Viewer::open(ui, vec![Item::sent(sight.clone())], 0, video.root.upcast_ref(), Some(video)),
    }
}

fn show_all(ui: &Rc<Ui>, message: &Message, from: &impl IsA<gtk::Widget>, playing: Option<&Rc<Video>>) {
    let MessageBody::Attachment(attachment) = &message.body else { return };
    let shared = ui.client.shared(&message.conversation_id, SharedKind::Media, None, REACH).unwrap_or_default();
    let mut all = sights(&shared);
    // The newest came first.
    all.reverse();
    let at = all.iter().position(|sight| sight.message.as_ref().is_some_and(|other| other.id == message.id));
    let (all, at) = match at {
        Some(at) => (all, at),
        // Further back than that.
        None => (vec![Sight { attachment: attachment.clone(), message: Some(message.clone()) }], 0),
    };
    Viewer::open(ui, all.into_iter().map(Item::sent).collect(), at, from.as_ref(), playing);
}

/// A picture or video that's waiting to be sent. `first` is what's shown of it
/// where it waits, with corners that round.
pub fn preview(ui: &Rc<Ui>, picked: Picked, from: &impl IsA<gtk::Widget>, corner: i32) {
    places::forget(PICKED);
    places::remember(from, PICKED, corner);
    Viewer::open(ui, vec![Item::Picked(picked)], 0, from.as_ref(), None);
}

pub struct Picked {
    pub name: String,
    pub first: gdk::Texture,
    pub bytes: glib::Bytes,
    pub is_video: bool,
}

enum Item {
    Sent(Box<Sight>),
    Picked(Picked),
}

impl Item {
    fn sent(sight: Sight) -> Self {
        Self::Sent(Box::new(sight))
    }

    fn what(&self) -> String {
        match self {
            Self::Sent(sight) => sight.what(),
            Self::Picked(_) => PICKED.into(),
        }
    }

    fn message(&self) -> Option<&Message> {
        match self {
            Self::Sent(sight) => sight.message.as_ref(),
            Self::Picked(_) => None,
        }
    }

    fn attachment(&self) -> Option<&Attachment> {
        match self {
            Self::Sent(sight) => Some(&sight.attachment),
            Self::Picked(_) => None,
        }
    }

    fn is_video(&self) -> bool {
        match self {
            Self::Sent(sight) => files::is_video(&sight.attachment),
            Self::Picked(picked) => picked.is_video,
        }
    }

    /// What screen readers call it.
    fn label(&self) -> String {
        match self {
            Self::Sent(sight) => sight.attachment.caption.clone().unwrap_or_else(|| "Photo".into()),
            Self::Picked(picked) => picked.name.clone(),
        }
    }

    /// How big it is, if that's known.
    fn size(&self, ui: &Ui) -> Option<(u32, u32)> {
        match self {
            Self::Sent(sight) => ui.client.media_size(&sight.attachment),
            Self::Picked(picked) => shape::size_of(&picked.bytes),
        }
    }

    /// What there is to see of it right away.
    fn first(&self, ui: &Ui) -> Option<gdk::Texture> {
        match self {
            Self::Sent(sight) => ui.thumbnails.get(&sight.attachment.file_id()),
            Self::Picked(picked) => Some(picked.first.clone()),
        }
    }

    /// What gets the whole file; what's given to that hears how many percent
    /// are here.
    fn load(&self, ui: &Rc<Ui>) -> impl AsyncFn(files::Say) -> Option<glib::Bytes> + Clone + 'static {
        let bytes = match self {
            Self::Sent(_) => None,
            Self::Picked(picked) => Some(picked.bytes.clone()),
        };
        let (weak, attachment) = (Rc::downgrade(ui), self.attachment().cloned());
        async move |say| match (&bytes, &attachment) {
            (Some(bytes), _) => Some(bytes.clone()),
            (None, Some(attachment)) => files::fetch_telling(&weak.upgrade()?, attachment, say).await,
            (None, None) => None,
        }
    }
}

pub struct Viewer {
    ui: Rc<Ui>,
    items: Vec<Item>,
    at: Cell<usize>,
    /// All of it, with room for what there is to tell.
    root: adw::ToastOverlay,
    gallery: Gallery,
    /// What it lies over: the chats, or a dialog with photos in it.
    page: gtk::Widget,
    /// What had the keyboard before.
    before: glib::WeakRef<gtk::Widget>,
    /// The video that was playing there, which goes on in here.
    playing: RefCell<Option<(usize, Weak<Video>)>>,
    /// The ones of which there's soon something to see.
    coming: RefCell<HashSet<usize>>,
    /// Who sent it, and when.
    who: gtk::Stack,
    /// Its words and a video's buttons.
    below: RefCell<Option<gtk::Revealer>>,
    previous: gtk::Button,
    next: gtk::Button,
    send: gtk::Button,
    copy: gtk::Button,
    save: gtk::Button,
    full: gtk::Button,
    /// The window has the whole screen because of this.
    is_full: Cell<bool>,
    /// There's nothing to see yet.
    waiting: gtk::Revealer,
    /// The others that go away while nothing moves.
    around: Vec<gtk::Revealer>,
    hiding: RefCell<Option<glib::SourceId>>,
    /// What the window tells it, for as long as it's there.
    keys: RefCell<Option<gtk::EventControllerKey>>,
    told: RefCell<Vec<glib::SignalHandlerId>>,
}

impl Viewer {
    fn open(ui: &Rc<Ui>, items: Vec<Item>, at: usize, from: &gtk::Widget, playing: Option<&Rc<Video>>) {
        let Some(layers) = ui.window.child() else { return };
        // A dialog with photos in it, or what the window has.
        let dialog = ui.window.visible_dialog().filter(|dialog| from.is_ancestor(dialog));
        let page = dialog.map(Cast::upcast).or_else(|| layers.first_child());
        let Some(page) = page.filter(|_| !items.is_empty() && ui.viewer.borrow().is_none()) else { return };

        let button = |icon: &str, tip: &str| {
            let button = gtk::Button::builder().icon_name(icon).tooltip_text(tip).valign(gtk::Align::Center).build();
            button.add_css_class("circular");
            button.add_css_class("osd");
            button.update_property(&[gtk::accessible::Property::Label(tip)]);
            button
        };
        let who = gtk::Stack::builder().transition_duration(CHANGES).hexpand(true).build();
        let send = button("mail-forward-symbolic", "Forward…");
        let copy = button("edit-copy-symbolic", "Copy Picture");
        let save = button("document-save-symbolic", "Save…");
        let full = button("view-fullscreen-symbolic", "Full Screen");
        let close = button("window-close-symbolic", "Close");
        let line = gtk::Box::builder().spacing(px(8)).css_classes(["viewer-top"]).build();
        line.append(&who);
        for button in [&copy, &send, &save, &full, &close] {
            line.append(button);
        }
        // The window can still be moved by its upper edge.
        let top = gtk::WindowHandle::builder().child(&line).build();
        let (previous, next) = (button("pan-start-symbolic", "Previous"), button("pan-end-symbolic", "Next"));
        for button in [&previous, &next] {
            button.add_css_class("viewer-step");
        }
        let gallery = Gallery::default();
        gallery.update_property(&[gtk::accessible::Property::Label("Photos and Videos")]);
        let over = |child: &gtk::Widget, across: gtk::Align, down: gtk::Align, shown: bool| {
            let revealer = gtk::Revealer::builder()
                .child(child)
                .transition_type(gtk::RevealerTransitionType::Crossfade)
                .halign(across)
                .valign(down)
                .reveal_child(shown)
                .build();
            gallery.put_over(&revealer);
            revealer
        };
        let spinner = adw::Spinner::builder().width_request(px(32)).height_request(px(32)).build();
        let waiting = over(spinner.upcast_ref(), gtk::Align::Center, gtk::Align::Center, false);
        waiting.set_can_target(false);
        let around = vec![
            over(top.upcast_ref(), gtk::Align::Fill, gtk::Align::Start, true),
            over(previous.upcast_ref(), gtk::Align::Start, gtk::Align::Center, true),
            over(next.upcast_ref(), gtk::Align::End, gtk::Align::Center, true),
        ];
        let root = adw::ToastOverlay::new();
        root.set_child(Some(&gallery));

        let at = at.min(items.len() - 1);
        let viewer = Rc::new(Self {
            ui: ui.clone(),
            items,
            at: Cell::new(at),
            root,
            gallery,
            page,
            before: GtkWindowExt::focus(&ui.window).map(|before| before.downgrade()).unwrap_or_default(),
            playing: RefCell::new(playing.map(|video| (at, Rc::downgrade(video)))),
            coming: RefCell::default(),
            who,
            below: RefCell::default(),
            previous: previous.clone(),
            next: next.clone(),
            send: send.clone(),
            copy: copy.clone(),
            save: save.clone(),
            full: full.clone(),
            is_full: Cell::new(false),
            waiting,
            around,
            hiding: RefCell::default(),
            keys: RefCell::default(),
            told: RefCell::default(),
        });
        let press = |button: &gtk::Button, what: fn(&Rc<Self>)| {
            button.connect_clicked(clone!(
                #[weak]
                viewer,
                move |_| what(&viewer)
            ));
        };
        press(&previous, |viewer| viewer.step(-1));
        press(&next, |viewer| viewer.step(1));
        press(&close, Self::close);
        press(&full, Self::turn_full);
        press(&save, Self::save);
        press(&copy, Self::copy);
        press(&send, Self::forward);
        viewer.add_keys();
        viewer.add_pointer();
        viewer.listen();
        // Over what it's opened from, and under somebody who's calling.
        viewer.root.insert_after(&layers, Some(&viewer.page));
        ui.viewer.replace(Some(viewer.clone()));
        let place = Place::find(&viewer.item().what(), &viewer.page, &layers);
        viewer.show_item(place.as_ref().and_then(Place::picture));
        viewer.gallery.arrive(place);
    }

    fn item(&self) -> &Item {
        &self.items[self.at.get()]
    }

    fn step(self: &Rc<Self>, by: isize) {
        let Some(at) = self.at.get().checked_add_signed(by).filter(|at| *at < self.items.len()) else { return };
        self.pause();
        self.at.set(at);
        self.show_item(None);
        places::bring(&self.item().what(), &self.page, &self.gallery);
    }

    /// The video that's looked at, if it is one.
    fn video(&self) -> Option<Rc<Video>> {
        match self.gallery.page()? {
            Shown::Video(video) => Some(video),
            Shown::Photo(_) => None,
        }
    }

    fn photo(&self) -> Option<Photo> {
        match self.gallery.page()? {
            Shown::Photo(photo) => Some(photo),
            Shown::Video(_) => None,
        }
    }

    /// Nobody looks at it any more.
    fn pause(&self) {
        if let Some(video) = self.video() {
            video.set_playing(false);
            self.give_back(&video);
        }
    }

    /// The video that was playing where this was opened from goes on there.
    fn give_back(&self, video: &Rc<Video>) {
        let mut playing = self.playing.borrow_mut();
        if let Some((_, before)) = playing.take_if(|(at, _)| *at == self.at.get())
            && let Some(before) = before.upgrade()
        {
            video.hand_over(&before);
        }
    }

    /// `first`: what there was to see of it where it comes from.
    fn show_item(self: &Rc<Self>, first: Option<gdk::Texture>) {
        let (ui, at, item) = (&self.ui, self.at.get(), self.item());
        // The keyboard isn't to go with a button.
        let step = [&self.previous, &self.next].into_iter().find(|button| button.has_focus());
        let (can_go_back, can_go_on) = (at > 0, at + 1 < self.items.len());
        let first = first.or_else(|| item.first(ui));
        self.waiting.set_reveal_child(false);
        // It may be on its way out, and comes back.
        let page = self.gallery.still(at).inspect(|page| {
            if let Shown::Photo(photo) = page {
                photo.zoom_by(0.0, None);
            }
        });
        let page = page.unwrap_or_else(|| match item.is_video() {
            true => self.video_page(item, first),
            false => self.photo_page(item, first),
        });
        self.gallery.show_page(at, page);
        if step.is_some_and(|step| !(if step == &self.next { can_go_on } else { can_go_back })) {
            self.take_keyboard();
        }
        look::fade(&self.previous, can_go_back);
        look::fade(&self.next, can_go_on);
        let attachment = item.attachment();
        look::fade(&self.send, item.message().is_some());
        look::fade(&self.save, attachment.is_some());
        look::fade(&self.copy, !item.is_video());
        self.show_who(item.message());
        self.show_below(attachment.and_then(|attachment| attachment.caption.as_deref()));
        self.stir();
        if !item.is_video() {
            self.get_ready(Some(at));
        }
        for by in 1..=READY {
            self.get_ready(at.checked_add_signed(by));
            self.get_ready(at.checked_add_signed(-by));
        }
    }

    /// Something to see of that one, so it's there at once.
    fn get_ready(self: &Rc<Self>, at: Option<usize>) {
        let Some((at, item)) = at.and_then(|at| Some((at, self.items.get(at)?))) else { return };
        let Some(attachment) = item.attachment().cloned() else { return };
        if item.first(&self.ui).is_some() || !self.coming.borrow_mut().insert(at) {
            return;
        }
        let viewer = self.clone();
        glib::spawn_future_local(async move {
            let first = files::thumbnail(&viewer.ui, &attachment, || false).await;
            viewer.coming.borrow_mut().remove(&at);
            // Somebody may be there already.
            if let (Some(first), Some(Shown::Photo(photo))) = (first, viewer.gallery.still(at)) {
                photo.begin(first);
                viewer.seen(&photo);
            }
        });
    }

    /// There's something to see of it now.
    fn seen(&self, photo: &Photo) {
        if self.photo().as_ref() == Some(photo) {
            self.waiting.set_reveal_child(false);
        }
    }

    fn show_who(&self, message: Option<&Message>) {
        let line = |class: &str, text: &str| {
            let end = gtk::pango::EllipsizeMode::End;
            gtk::Label::builder().label(text).xalign(0.0).ellipsize(end).css_classes([class]).build()
        };
        let who = gtk::Box::builder().spacing(px(12)).build();
        if let Some(message) = message {
            let name = if message.outgoing { "You" } else { message.sender_username.as_str() };
            let words = gtk::Box::builder().orientation(gtk::Orientation::Vertical).valign(gtk::Align::Center).build();
            words.append(&line("heading", name));
            words.append(&line("caption", &clock::full(message.sent_at)));
            let picture = self.ui.picture(&message.sender_user_id);
            who.append(&pictures::avatar(36, &message.sender_username, picture.as_ref()));
            who.append(&words);
        }
        // Whoever goes through them faster than that sees no change half done.
        self.who.set_transition_type(if self.who.is_transition_running() {
            gtk::StackTransitionType::None
        } else {
            gtk::StackTransitionType::Crossfade
        });
        let before = self.who.visible_child();
        let children = std::iter::successors(self.who.first_child(), |child| child.next_sibling());
        for gone in children.filter(|child| Some(child) != before.as_ref()).collect::<Vec<_>>() {
            self.who.remove(&gone);
        }
        self.who.add_child(&who);
        self.who.set_visible_child(&who);
    }

    /// Its words, and how far a video is, over its lower edge.
    fn show_below(&self, caption: Option<&str>) {
        let first = !self.gallery.has_arrived();
        if let Some(before) = self.below.take() {
            let gallery = self.gallery.downgrade();
            before.connect_child_revealed_notify(move |before| {
                if let Some(gallery) = gallery.upgrade().filter(|_| !before.is_child_revealed()) {
                    gallery.take_away(before);
                }
            });
            before.set_reveal_child(false);
            before.set_can_target(false);
        }
        let video = self.video();
        if caption.is_none() && video.is_none() {
            return;
        }
        let column = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(px(8))
            .css_classes(["viewer-below"])
            .build();
        if let Some(caption) = caption {
            column.append(
                &gtk::Label::builder()
                    .label(caption)
                    .wrap(true)
                    .wrap_mode(gtk::pango::WrapMode::WordChar)
                    .lines(4)
                    .ellipsize(gtk::pango::EllipsizeMode::End)
                    .max_width_chars(80)
                    .halign(gtk::Align::Center)
                    .css_classes(["viewer-caption"])
                    .build(),
            );
        }
        if let Some(video) = &video {
            video.below.set_halign(gtk::Align::Center);
            column.append(&video.below);
        }
        let below = gtk::Revealer::builder()
            .child(&column)
            .transition_type(gtk::RevealerTransitionType::Crossfade)
            .transition_duration(CHANGES)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::End)
            .reveal_child(first)
            .build();
        self.gallery.put_over(&below);
        below.set_reveal_child(true);
        self.below.replace(Some(below));
    }

    fn take_keyboard(&self) {
        if let Some(page) = self.gallery.page() {
            let page = page.widget();
            if !page.grab_focus() {
                page.child_focus(gtk::DirectionType::TabForward);
            }
        }
    }

    fn photo_page(self: &Rc<Self>, item: &Item, first: Option<gdk::Texture>) -> Shown {
        let photo = Photo::default();
        photo.set_natural(item.size(&self.ui).map(|(width, height)| (f64::from(width), f64::from(height))));
        if first.is_none() {
            self.wait_for(&photo);
        }
        photo.set_texture(first);
        photo.connect_background(clone!(
            #[weak(rename_to = viewer)]
            self,
            move || viewer.close()
        ));
        photo.update_property(&[gtk::accessible::Property::Label(&item.label())]);
        let load = item.load(&self.ui);
        glib::spawn_future_local(clone!(
            #[weak(rename_to = viewer)]
            self,
            #[weak]
            photo,
            async move {
                loop {
                    glib::timeout_future(STAYS).await;
                    if viewer.photo().as_ref() == Some(&photo) {
                        break;
                    }
                    if photo.parent().is_none() {
                        return;
                    }
                }
                let Some(bytes) = load(Rc::new(|_| ())).await else { return };
                // Sharp, once that's ready.
                let still = bytes.clone();
                if let Ok(Ok(texture)) = gio::spawn_blocking(move || pictures::large(&still)).await {
                    photo.sharpen(texture);
                }
                viewer.seen(&photo);
                moving::play(
                    &photo,
                    async move || Some(bytes.clone()),
                    pictures::LARGE,
                    |photo, frame| photo.set_texture(Some(frame)),
                );
            }
        ));
        Shown::Photo(photo)
    }

    /// It takes a while until there's anything to see of it.
    fn wait_for(self: &Rc<Self>, photo: &Photo) {
        glib::timeout_add_local_once(
            WAITS,
            clone!(
                #[weak(rename_to = viewer)]
                self,
                #[weak]
                photo,
                move || {
                    if viewer.photo().as_ref() == Some(&photo) && photo.texture().is_none() {
                        viewer.waiting.set_reveal_child(true);
                    }
                }
            ),
        );
    }

    fn video_page(self: &Rc<Self>, item: &Item, first: Option<gdk::Texture>) -> Shown {
        let load = item.load(&self.ui);
        let load = move |video: Rc<Video>| {
            let load = load.clone();
            glib::spawn_future_local(async move {
                let weak = Rc::downgrade(&video);
                let say = Rc::new(move |percent| {
                    if let Some(video) = weak.upgrade() {
                        video.fetched(percent);
                    }
                });
                match load(say).await {
                    Some(bytes) => video.play(bytes),
                    None => video.reset(),
                }
            });
        };
        let weak = Rc::downgrade(&self.ui);
        let video = Video::new(true, load, move |error| {
            if let Some(ui) = weak.upgrade() {
                ui.toast(&format!("Couldn't play it: {error}"));
            }
        });
        let playing =
            self.playing.borrow().as_ref().filter(|(at, _)| *at == self.at.get()).map(|(_, video)| video.clone());
        if let Some(playing) = playing.and_then(|playing| playing.upgrade()) {
            playing.hand_over(&video);
            return Shown::Video(video);
        }
        match (first, item) {
            (Some(first), _) => video.show(&first),
            (None, Item::Sent(sight)) => {
                if let Some((width, height)) = item.size(&self.ui) {
                    video.reserve(width as i32, height as i32);
                }
                let (ui, attachment, weak) = (self.ui.clone(), sight.attachment.clone(), Rc::downgrade(&video));
                glib::spawn_future_local(async move {
                    let first = files::thumbnail(&ui, &attachment, || weak.strong_count() > 0).await;
                    if let (Some(first), Some(video)) = (first, weak.upgrade())
                        && !video.is_playing()
                    {
                        video.show_first(&first);
                    }
                });
            }
            (None, Item::Picked(_)) => {}
        }
        if let Item::Picked(picked) = item {
            video.play(picked.bytes.clone());
        }
        Shown::Video(video)
    }

    /// Back into its place, or only away if that isn't to be seen.
    pub fn close(self: &Rc<Self>) {
        if !self.gallery.is_open() {
            return;
        }
        let window = &self.ui.window;
        self.ui.viewer.take();
        if let Some(keys) = self.keys.take() {
            window.remove_controller(&keys);
        }
        for told in self.told.take() {
            window.disconnect(told);
        }
        if let Some(hiding) = self.hiding.take() {
            hiding.remove();
        }
        self.waiting.set_reveal_child(false);
        if self.is_full.replace(false) {
            window.unfullscreen();
        }
        // Writing goes on right away, or once a window that was closed is back.
        let before = self.before.upgrade().filter(|before| before.is_mapped() || !window.is_mapped());
        GtkWindowExt::set_focus(window, before.as_ref());
        let place = Place::find(&self.item().what(), &self.page, &self.gallery);
        let viewer = self.clone();
        self.gallery.leave(place, move || {
            if let Some(video) = viewer.video() {
                viewer.give_back(&video);
            }
            viewer.root.unparent();
        });
        self.ui.looks_again();
    }

    /// The window gets the whole screen, or what it had before.
    pub fn turn_full(self: &Rc<Self>) {
        let window = &self.ui.window;
        if window.is_fullscreen() {
            self.is_full.set(false);
            window.unfullscreen();
        } else {
            self.is_full.set(true);
            window.fullscreen();
        }
    }

    fn save(self: &Rc<Self>) {
        if let Some(attachment) = self.item().attachment() {
            let window = self.ui.window.clone().upcast();
            glib::spawn_future_local(files::save(self.ui.clone(), window, attachment.clone()));
        }
    }

    fn copy(self: &Rc<Self>) {
        let texture = self.photo().and_then(|photo| photo.texture());
        if let Some(texture) = texture {
            self.gallery.clipboard().set_texture(&texture);
            self.copy.set_icon_name("object-select-symbolic");
            let copy = self.copy.downgrade();
            glib::timeout_add_local_once(Duration::from_millis(1200), move || {
                if let Some(copy) = copy.upgrade() {
                    copy.set_icon_name("edit-copy-symbolic");
                }
            });
        }
    }

    fn forward(self: &Rc<Self>) {
        let Some(message) = self.item().message().cloned() else { return };
        self.close();
        forward::show(&self.ui, &message.conversation_id, vec![message.id]);
    }

    pub fn toast(&self, toast: adw::Toast) {
        self.root.add_toast(toast);
    }

    fn add_keys(self: &Rc<Self>) {
        // On the window: also if nothing in here has the keyboard.
        let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        keys.connect_key_pressed(clone!(
            #[weak(rename_to = viewer)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, state| {
                if viewer.is_covered() {
                    return glib::Propagation::Proceed;
                }
                let control = state.contains(gdk::ModifierType::CONTROL_MASK);
                let (photo, video) = (viewer.photo(), viewer.video());
                // On a button, the keys do what they do there.
                let on_button = viewer.gallery.state_flags().contains(gtk::StateFlags::FOCUS_WITHIN)
                    && GtkWindowExt::focus(&viewer.ui.window).is_some_and(|focus| focus.is::<gtk::Button>());
                match key {
                    gdk::Key::Escape if viewer.is_full.get() => viewer.turn_full(),
                    gdk::Key::Escape => viewer.close(),
                    gdk::Key::w | gdk::Key::W if control => viewer.close(),
                    gdk::Key::F11 => viewer.turn_full(),
                    gdk::Key::f | gdk::Key::F if !control => viewer.turn_full(),
                    gdk::Key::Left | gdk::Key::Page_Up => viewer.step(-1),
                    gdk::Key::Right | gdk::Key::Page_Down => viewer.step(1),
                    gdk::Key::s | gdk::Key::S if control => viewer.save(),
                    gdk::Key::c | gdk::Key::C if control => viewer.copy(),
                    gdk::Key::space if video.is_some() && !on_button => {
                        video.inspect(|video| video.press());
                    }
                    gdk::Key::plus | gdk::Key::equal | gdk::Key::KP_Add => {
                        photo.inspect(|photo| photo.zoom_by(1.4, None));
                    }
                    gdk::Key::minus | gdk::Key::KP_Subtract => {
                        photo.inspect(|photo| photo.zoom_by(1.0 / 1.4, None));
                    }
                    gdk::Key::_0 | gdk::Key::KP_0 => {
                        photo.inspect(|photo| photo.zoom_by(0.0, None));
                    }
                    _ => return glib::Propagation::Proceed,
                }
                viewer.stir();
                glib::Propagation::Stop
            }
        ));
        self.ui.window.add_controller(keys.clone());
        self.keys.replace(Some(keys));
    }

    /// A dialog lies over it.
    fn is_covered(&self) -> bool {
        self.ui.window.visible_dialog().is_some_and(|dialog| *dialog.upcast_ref::<gtk::Widget>() != self.page)
    }

    fn listen(self: &Rc<Self>) {
        let window = &self.ui.window;
        let full = window.connect_fullscreened_notify(clone!(
            #[weak(rename_to = viewer)]
            self,
            move |window| {
                let (icon, tip) = if window.is_fullscreen() {
                    ("view-restore-symbolic", "Exit Full Screen")
                } else {
                    viewer.is_full.set(false);
                    ("view-fullscreen-symbolic", "Full Screen")
                };
                viewer.full.set_icon_name(icon);
                viewer.full.set_tooltip_text(Some(tip));
                viewer.full.update_property(&[gtk::accessible::Property::Label(tip)]);
            }
        ));
        // Once what was over it is gone, the keyboard is here again.
        let uncovered = window.connect_visible_dialog_notify(clone!(
            #[weak(rename_to = viewer)]
            self,
            move |_| {
                if !viewer.is_covered() {
                    viewer.take_keyboard();
                }
            }
        ));
        self.told.replace(vec![full, uncovered]);
        // The window was closed.
        self.gallery.connect_unmap(clone!(
            #[weak(rename_to = viewer)]
            self,
            move |_| {
                glib::idle_add_local_once(move || viewer.close());
            }
        ));
    }

    /// The buttons come back when the pointer moves, and a finger's flick
    /// goes to the next.
    fn add_pointer(self: &Rc<Self>) {
        let last = Cell::new((f64::MIN, f64::MIN));
        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion(clone!(
            #[weak(rename_to = viewer)]
            self,
            move |_, x, y| {
                // GTK also says so when something moves under a still pointer.
                if last.replace((x, y)) != (x, y) {
                    viewer.stir();
                }
            }
        ));
        self.gallery.add_controller(motion);
        let flick = gtk::GestureSwipe::builder().touch_only(true).build();
        flick.connect_swipe(clone!(
            #[weak(rename_to = viewer)]
            self,
            move |_, across, down| {
                let closer = viewer.photo().is_some_and(|photo| photo.is_closer());
                if !closer && across.abs() > 300.0 && across.abs() > down.abs() * 1.5 {
                    viewer.step(if across < 0.0 { 1 } else { -1 });
                }
            }
        ));
        self.gallery.add_controller(flick);
    }

    fn stir(self: &Rc<Self>) {
        if !self.gallery.is_open() {
            return;
        }
        for revealer in self.around() {
            revealer.set_reveal_child(true);
        }
        self.hide_pointer(false);
        if let Some(hiding) = self.hiding.take() {
            hiding.remove();
        }
        let viewer = Rc::downgrade(self);
        let hiding = glib::timeout_add_local_once(STILL, move || {
            let Some(viewer) = viewer.upgrade() else { return };
            viewer.hiding.take();
            // Not from under the pointer, or whoever is there with the keyboard,
            // and not while a video waits to go on.
            let held = viewer.around().iter().any(|revealer| {
                revealer.state_flags().intersects(gtk::StateFlags::PRELIGHT | gtk::StateFlags::FOCUS_WITHIN)
            });
            if held || viewer.video().is_some_and(|video| video.is_paused()) {
                return;
            }
            for revealer in viewer.around() {
                revealer.set_reveal_child(false);
            }
            viewer.hide_pointer(true);
        });
        self.hiding.replace(Some(hiding));
    }

    /// What goes away while nothing moves.
    fn around(&self) -> Vec<gtk::Revealer> {
        self.around.iter().cloned().chain(self.below.borrow().clone()).collect()
    }

    fn hide_pointer(&self, hidden: bool) {
        self.gallery.set_cursor_from_name(hidden.then_some("none"));
        if let Some(photo) = self.photo() {
            photo.hide_pointer(hidden);
        }
    }
}
