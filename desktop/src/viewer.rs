//! Photos and videos on the whole screen, one after another: every one in
//! the conversation, with who sent it and when. Scroll or click to look
//! closer, drag to move about, the arrows for the next.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use adw::{prelude::*, subclass::prelude::*};
use gtk::{
    gdk, gio,
    glib::{self, clone},
    graphene,
};
use tether_core::{Attachment, Message, MessageBody, SharedKind};

use crate::{clock, files, forward, media::Video, moving, pictures, ui::Ui, zoom::px};

/// How many of a conversation's newest photos can be gone through.
const REACH: u32 = 1000;
/// The buttons go away once the pointer has been still this long.
const STILL: Duration = Duration::from_millis(2500);

/// Something to look at.
#[derive(Clone)]
pub struct Sight {
    pub attachment: Attachment,
    /// The message it came in; none for a link's picture.
    pub message: Option<Message>,
}

/// Show what's in that message, with the rest of the conversation's photos
/// and videos to either side.
pub fn show(ui: &Rc<Ui>, message: &Message) {
    let MessageBody::Attachment(attachment) = &message.body else { return };
    let mut sights: Vec<Sight> =
        sights(&ui.client.shared(&message.conversation_id, SharedKind::Media, None, REACH).unwrap_or_default());
    // The newest came first.
    sights.reverse();
    let at = sights.iter().position(|sight| sight.message.as_ref().is_some_and(|other| other.id == message.id));
    match at {
        Some(at) => open(ui, sights, at),
        // Further back than that.
        None => open(ui, vec![Sight { attachment: attachment.clone(), message: Some(message.clone()) }], 0),
    }
}

/// A picture that's waiting to be sent: `small` until it's been made sharp
/// from its `bytes`.
pub fn preview(ui: &Rc<Ui>, name: &str, small: gdk::Texture, bytes: glib::Bytes) {
    let photo = Photo::default();
    photo.set_texture(Some(small));
    photo.update_property(&[gtk::accessible::Property::Label(name)]);
    let window = by_itself(ui, name, &photo);
    photo.connect_background(clone!(
        #[weak]
        window,
        move || window.close()
    ));
    glib::spawn_future_local(clone!(
        #[weak]
        photo,
        async move {
            let still = bytes.clone();
            if let Ok(Ok(texture)) = gio::spawn_blocking(move || pictures::large(&still)).await {
                photo.set_natural(None);
                photo.set_texture(Some(texture));
            }
            moving::play(
                &photo,
                async move || Some(bytes.clone()),
                pictures::LARGE,
                |photo, frame| photo.set_texture(Some(frame)),
            );
        }
    ));
}

/// A video that's waiting to be sent, playing. `first`: how it begins.
pub fn preview_video(ui: &Rc<Ui>, name: &str, first: &gdk::Texture, bytes: glib::Bytes) {
    let (weak, again) = (Rc::downgrade(ui), bytes.clone());
    let video = Video::new(
        true,
        move |video| video.play(again.clone()),
        move |error| {
            if let Some(ui) = weak.upgrade() {
                ui.toast(&format!("Couldn't play it: {error}"));
            }
        },
    );
    video.show(first);
    let window = by_itself(ui, name, &video.root);
    video.play(bytes);
    // It plays for as long as there's the window.
    let video = RefCell::new(Some(video));
    window.connect_close_request(move |_| {
        video.take();
        glib::Propagation::Proceed
    });
}

/// Something that isn't in any chat yet, on all of the screen.
fn by_itself(ui: &Ui, name: &str, shown: &impl IsA<gtk::Widget>) -> gtk::Window {
    let close = gtk::Button::builder()
        .icon_name("window-close-symbolic")
        .tooltip_text("Close")
        .halign(gtk::Align::End)
        .valign(gtk::Align::Start)
        .margin_top(px(12))
        .margin_end(px(12))
        .css_classes(["circular", "osd"])
        .build();
    let overlay = gtk::Overlay::builder().child(shown).build();
    overlay.add_overlay(&close);
    let window = gtk::Window::builder().title(name).child(&overlay).decorated(false).build();
    window.add_css_class("video-window");
    window.add_css_class("viewer");
    window.set_transient_for(Some(&ui.window));
    close.connect_clicked(clone!(
        #[weak]
        window,
        move |_| window.close()
    ));
    let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
    keys.connect_key_pressed(clone!(
        #[weak]
        window,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, _| {
            if key != gdk::Key::Escape {
                return glib::Propagation::Proceed;
            }
            window.close();
            glib::Propagation::Stop
        }
    ));
    window.add_controller(keys);
    window.fullscreen();
    window.present();
    window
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

struct Viewer {
    ui: Rc<Ui>,
    window: gtk::Window,
    sights: Vec<Sight>,
    at: Cell<usize>,
    /// The photo or video.
    place: adw::Bin,
    photo: RefCell<Option<Photo>>,
    video: RefCell<Option<Rc<Video>>>,
    face: adw::Bin,
    name: gtk::Label,
    when: gtk::Label,
    caption: gtk::Label,
    previous: gtk::Button,
    next: gtk::Button,
    copy: gtk::Button,
    send: gtk::Button,
    /// What goes away while nothing moves.
    around: Vec<gtk::Revealer>,
    hiding: RefCell<Option<glib::SourceId>>,
}

pub fn open(ui: &Rc<Ui>, sights: Vec<Sight>, at: usize) {
    if sights.is_empty() {
        return;
    }
    let line = |class: &str| {
        let label = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
        label.add_css_class(class);
        label
    };
    let button = |icon: &str, tip: &str| {
        let button = gtk::Button::builder().icon_name(icon).tooltip_text(tip).valign(gtk::Align::Center).build();
        button.add_css_class("circular");
        button.add_css_class("osd");
        button.update_property(&[gtk::accessible::Property::Label(tip)]);
        button
    };
    let (name, when) = (line("heading"), line("caption"));
    let words = gtk::Box::builder().orientation(gtk::Orientation::Vertical).valign(gtk::Align::Center).build();
    words.append(&name);
    words.append(&when);
    let face = adw::Bin::new();
    let who = gtk::Box::builder().spacing(px(12)).hexpand(true).build();
    who.append(&face);
    who.append(&words);
    let send = button("mail-forward-symbolic", "Forward…");
    let copy = button("edit-copy-symbolic", "Copy Picture");
    let save = button("document-save-symbolic", "Save…");
    let close = button("window-close-symbolic", "Close");
    let top = gtk::Box::builder().spacing(px(8)).css_classes(["viewer-top"]).build();
    top.append(&who);
    for button in [&send, &copy, &save, &close] {
        top.append(button);
    }
    let caption = gtk::Label::builder()
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .lines(4)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .max_width_chars(80)
        .css_classes(["viewer-caption"])
        .build();
    let (previous, next) = (button("pan-start-symbolic", "Previous"), button("pan-end-symbolic", "Next"));
    let place = adw::Bin::builder().hexpand(true).vexpand(true).build();
    let overlay = gtk::Overlay::builder().child(&place).build();
    let around: Vec<gtk::Revealer> = [
        (top.upcast_ref::<gtk::Widget>(), gtk::Align::Fill, gtk::Align::Start),
        (caption.upcast_ref(), gtk::Align::Center, gtk::Align::End),
        (previous.upcast_ref(), gtk::Align::Start, gtk::Align::Center),
        (next.upcast_ref(), gtk::Align::End, gtk::Align::Center),
    ]
    .into_iter()
    .map(|(child, across, down)| {
        let revealer = gtk::Revealer::builder()
            .child(child)
            .transition_type(gtk::RevealerTransitionType::Crossfade)
            .halign(across)
            .valign(down)
            .reveal_child(true)
            .build();
        overlay.add_overlay(&revealer);
        revealer
    })
    .collect();
    for button in [&previous, &next] {
        button.add_css_class("viewer-step");
    }
    let window = gtk::Window::builder().title("Photos and Videos").child(&overlay).decorated(false).build();
    window.add_css_class("video-window");
    window.add_css_class("viewer");
    window.set_transient_for(Some(&ui.window));

    let viewer = Rc::new(Viewer {
        ui: ui.clone(),
        window: window.clone(),
        at: Cell::new(at.min(sights.len() - 1)),
        sights,
        place,
        photo: RefCell::default(),
        video: RefCell::default(),
        face,
        name,
        when,
        caption,
        previous: previous.clone(),
        next: next.clone(),
        copy: copy.clone(),
        send: send.clone(),
        around,
        hiding: RefCell::default(),
    });
    let press = |button: &gtk::Button, what: fn(&Rc<Viewer>)| {
        button.connect_clicked(clone!(
            #[weak]
            viewer,
            move |_| what(&viewer)
        ));
    };
    press(&previous, |viewer| viewer.step(-1));
    press(&next, |viewer| viewer.step(1));
    press(&close, |viewer| viewer.window.close());
    press(&save, Viewer::save);
    press(&copy, Viewer::copy);
    press(&send, Viewer::forward);
    viewer.add_keys();
    viewer.add_pointer();
    viewer.show();
    // The window keeps it all alive until it closes.
    let keep = RefCell::new(Some(viewer.clone()));
    window.connect_close_request(move |_| {
        if let Some(viewer) = keep.take() {
            viewer.leave();
            if let Some(hiding) = viewer.hiding.take() {
                hiding.remove();
            }
        }
        glib::Propagation::Proceed
    });
    window.fullscreen();
    window.present();
}

impl Viewer {
    fn sight(&self) -> &Sight {
        &self.sights[self.at.get()]
    }

    fn step(self: &Rc<Self>, by: isize) {
        let Some(at) = self.at.get().checked_add_signed(by).filter(|at| *at < self.sights.len()) else { return };
        self.at.set(at);
        self.show();
    }

    fn leave(&self) {
        if let Some(video) = self.video.take() {
            video.set_playing(false);
        }
        self.photo.take();
        self.place.set_child(gtk::Widget::NONE);
    }

    fn show(self: &Rc<Self>) {
        self.leave();
        let Sight { attachment, message } = self.sight().clone();
        self.previous.set_visible(self.at.get() > 0);
        self.next.set_visible(self.at.get() + 1 < self.sights.len());
        self.send.set_visible(message.is_some());
        self.caption.set_label(attachment.caption.as_deref().unwrap_or_default());
        self.caption.set_visible(attachment.caption.is_some());
        match &message {
            Some(message) => {
                let name = if message.outgoing { "You" } else { message.sender_username.as_str() };
                let picture = self.ui.picture(&message.sender_user_id);
                self.face.set_child(Some(&pictures::avatar(36, &message.sender_username, picture.as_ref())));
                self.name.set_label(name);
                self.when.set_label(&clock::full(message.sent_at));
            }
            None => {
                self.face.set_child(gtk::Widget::NONE);
                self.name.set_label("");
                self.when.set_label("");
            }
        }
        let video = files::is_video(&attachment);
        self.copy.set_visible(!video);
        if video {
            self.show_video(&attachment)
        } else {
            self.show_photo(&attachment)
        }
        self.stir();
        // The ones next to it, so they're there at once.
        for by in [1, -1] {
            let beside = self.at.get().checked_add_signed(by).and_then(|at| self.sights.get(at)).cloned();
            if let Some(Sight { attachment, .. }) = beside {
                let ui = self.ui.clone();
                glib::spawn_future_local(async move { drop(files::thumbnail(&ui, &attachment, || false).await) });
            }
        }
    }

    fn show_photo(self: &Rc<Self>, attachment: &Attachment) {
        let photo = Photo::default();
        let size = self.ui.client.media_size(attachment);
        photo.set_natural(size.map(|(width, height)| (f64::from(width), f64::from(height))));
        photo.set_texture(self.ui.thumbnails.get(&attachment.file_id()));
        photo.connect_background(clone!(
            #[weak(rename_to = viewer)]
            self,
            move || viewer.window.close()
        ));
        let label = attachment.caption.clone().unwrap_or_else(|| "Photo".into());
        photo.update_property(&[gtk::accessible::Property::Label(&label)]);
        self.place.set_child(Some(&photo));
        *self.photo.borrow_mut() = Some(photo.clone());
        let (ui, attachment) = (self.ui.clone(), attachment.clone());
        glib::spawn_future_local(async move {
            let Some(bytes) = files::fetch(&ui, &attachment).await else { return };
            // Sharp, once that's ready.
            let still = bytes.clone();
            if let Ok(Ok(texture)) = gio::spawn_blocking(move || pictures::large(&still)).await {
                photo.set_texture(Some(texture));
            }
            moving::play(
                &photo,
                async move || Some(bytes.clone()),
                pictures::LARGE,
                |photo, frame| photo.set_texture(Some(frame)),
            );
        });
    }

    fn show_video(self: &Rc<Self>, attachment: &Attachment) {
        let (ui, wanted) = (self.ui.clone(), attachment.clone());
        let load = move |video: Rc<Video>| {
            let (ui, wanted) = (ui.clone(), wanted.clone());
            glib::spawn_future_local(async move {
                let weak = Rc::downgrade(&video);
                let say = Rc::new(move |percent| {
                    if let Some(video) = weak.upgrade() {
                        video.fetched(percent);
                    }
                });
                match files::fetch_telling(&ui, &wanted, say).await {
                    Some(bytes) => video.play(bytes),
                    None => video.reset(),
                }
            });
        };
        let ui = self.ui.clone();
        let video = Video::new(true, load, move |error| ui.toast(&format!("Couldn't play it: {error}")));
        if let Some((width, height)) = self.ui.client.media_size(attachment) {
            video.reserve(width as i32, height as i32);
        }
        let (ui, attachment, weak) = (self.ui.clone(), attachment.clone(), Rc::downgrade(&video));
        glib::spawn_future_local(async move {
            let first = files::thumbnail(&ui, &attachment, || weak.strong_count() > 0).await;
            if let (Some(first), Some(video)) = (first, weak.upgrade())
                && !video.is_playing()
            {
                video.show_first(&first);
            }
        });
        self.place.set_child(Some(&video.root));
        *self.video.borrow_mut() = Some(video);
    }

    fn save(self: &Rc<Self>) {
        glib::spawn_future_local(files::save(self.ui.clone(), self.window.clone(), self.sight().attachment.clone()));
    }

    fn copy(self: &Rc<Self>) {
        let texture = self.photo.borrow().as_ref().and_then(Photo::texture);
        if let Some(texture) = texture {
            self.window.clipboard().set_texture(&texture);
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
        let Some(message) = self.sight().message.clone() else { return };
        self.window.close();
        forward::show(&self.ui, &message.conversation_id, vec![message.id]);
    }

    fn add_keys(self: &Rc<Self>) {
        let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        keys.connect_key_pressed(clone!(
            #[weak(rename_to = viewer)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, state| {
                let control = state.contains(gdk::ModifierType::CONTROL_MASK);
                let photo = viewer.photo.borrow().clone();
                match key {
                    gdk::Key::Escape => viewer.window.close(),
                    gdk::Key::w | gdk::Key::W if control => viewer.window.close(),
                    gdk::Key::Left | gdk::Key::Page_Up => viewer.step(-1),
                    gdk::Key::Right | gdk::Key::Page_Down => viewer.step(1),
                    gdk::Key::s | gdk::Key::S if control => viewer.save(),
                    gdk::Key::c | gdk::Key::C if control => viewer.copy(),
                    gdk::Key::space if photo.is_none() => {
                        if let Some(video) = viewer.video.borrow().as_ref() {
                            video.press();
                        }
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
        self.window.add_controller(keys);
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
        self.window.add_controller(motion);
        let flick = gtk::GestureSwipe::builder().touch_only(true).build();
        flick.connect_swipe(clone!(
            #[weak(rename_to = viewer)]
            self,
            move |_, across, down| {
                let closer = viewer.photo.borrow().as_ref().is_some_and(Photo::is_closer);
                if !closer && across.abs() > 300.0 && across.abs() > down.abs() * 1.5 {
                    viewer.step(if across < 0.0 { 1 } else { -1 });
                }
            }
        ));
        self.window.add_controller(flick);
    }

    fn stir(self: &Rc<Self>) {
        for revealer in &self.around {
            revealer.set_reveal_child(true);
        }
        self.window.set_cursor(None::<&gdk::Cursor>);
        if let Some(hiding) = self.hiding.take() {
            hiding.remove();
        }
        let viewer = Rc::downgrade(self);
        let hiding = glib::timeout_add_local_once(STILL, move || {
            let Some(viewer) = viewer.upgrade() else { return };
            viewer.hiding.take();
            // Not from under the pointer, or whoever is there with the keyboard.
            let held = viewer.around.iter().any(|revealer| {
                revealer.state_flags().intersects(gtk::StateFlags::PRELIGHT | gtk::StateFlags::FOCUS_WITHIN)
            });
            if held {
                return;
            }
            for revealer in &viewer.around {
                revealer.set_reveal_child(false);
            }
            viewer.window.set_cursor_from_name(Some("none"));
        });
        *self.hiding.borrow_mut() = Some(hiding);
    }
}

/// Closer than this it doesn't get.
const CLOSEST: f64 = 12.0;

mod imp {
    use super::*;

    /// A picture that can be looked at closer.
    #[derive(Default)]
    pub struct Photo {
        pub texture: RefCell<Option<gdk::Texture>>,
        /// Its size, also while only a small version of it is here.
        pub natural: Cell<Option<(f64, f64)>>,
        /// 1 shows it whole.
        pub zoom: Cell<f64>,
        /// Its middle, from the middle of the screen.
        pub off: Cell<(f64, f64)>,
        pub background: RefCell<Option<Box<dyn Fn()>>>,
        pub gliding: RefCell<Option<adw::TimedAnimation>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Photo {
        const NAME: &'static str = "TetherPhoto";
        type Type = super::Photo;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_accessible_role(gtk::AccessibleRole::Img);
        }
    }

    impl ObjectImpl for Photo {
        fn constructed(&self) {
            self.parent_constructed();
            self.zoom.set(1.0);
            self.obj().set_overflow(gtk::Overflow::Hidden);
            self.obj().add_controls();
        }
    }

    impl WidgetImpl for Photo {
        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            self.parent_size_allocate(width, height, baseline);
            self.obj().keep_inside();
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            if let (Some(texture), Some(area)) = (self.texture.borrow().as_ref(), self.obj().area()) {
                // Not `append_scaled_texture`: that one draws it as if the
                // screen were at 100 %, and makes that larger.
                snapshot.append_texture(texture, &area);
            }
        }
    }
}

glib::wrapper! {
    pub struct Photo(ObjectSubclass<imp::Photo>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for Photo {
    fn default() -> Self {
        glib::Object::builder().property("hexpand", true).property("vexpand", true).build()
    }
}

/// How big a picture is when it's shown whole: as large as there's room
/// for, but a tiny one no more than twice its size.
fn fitted(natural: (f64, f64), room: (f64, f64)) -> (f64, f64) {
    let scale = (room.0 / natural.0).min(room.1 / natural.1).min(2.0);
    (natural.0 * scale, natural.1 * scale)
}

/// Where the picture's middle may be along one side: never so far that
/// there's room beside it, unless it's smaller than the screen.
fn inside(off: f64, size: f64, room: f64) -> f64 {
    let most = ((size - room) / 2.0).max(0.0);
    off.clamp(-most, most)
}

impl Photo {
    fn set_natural(&self, size: Option<(f64, f64)>) {
        self.imp().natural.set(size);
    }

    fn set_texture(&self, texture: Option<gdk::Texture>) {
        if self.imp().natural.get().is_none()
            && let Some(texture) = &texture
        {
            self.set_natural(Some((f64::from(texture.width()), f64::from(texture.height()))));
        }
        *self.imp().texture.borrow_mut() = texture;
        self.queue_draw();
    }

    fn texture(&self) -> Option<gdk::Texture> {
        self.imp().texture.borrow().clone()
    }

    fn connect_background(&self, clicked: impl Fn() + 'static) {
        *self.imp().background.borrow_mut() = Some(Box::new(clicked));
    }

    fn is_closer(&self) -> bool {
        self.imp().zoom.get() > 1.001
    }

    fn room(&self) -> (f64, f64) {
        (f64::from(self.width()), f64::from(self.height()))
    }

    /// Its size on the screen.
    fn size(&self) -> Option<(f64, f64)> {
        let natural = self.imp().natural.get().filter(|(width, height)| *width > 0.0 && *height > 0.0)?;
        let (width, height) = fitted(natural, self.room());
        let zoom = self.imp().zoom.get();
        Some((width * zoom, height * zoom))
    }

    fn area(&self) -> Option<graphene::Rect> {
        let (width, height) = self.size()?;
        let (room, off) = (self.room(), self.imp().off.get());
        Some(graphene::Rect::new(
            ((room.0 - width) / 2.0 + off.0) as f32,
            ((room.1 - height) / 2.0 + off.1) as f32,
            width as f32,
            height as f32,
        ))
    }

    fn keep_inside(&self) {
        let Some(size) = self.size() else { return };
        let (room, off) = (self.room(), self.imp().off.get());
        self.imp().off.set((inside(off.0, size.0, room.0), inside(off.1, size.1, room.1)));
    }

    /// Closer, keeping what's at `at` where it is (the middle otherwise).
    fn set_zoom(&self, zoom: f64, at: Option<(f64, f64)>) {
        let before = self.imp().zoom.get();
        let zoom = zoom.clamp(1.0, CLOSEST);
        let room = self.room();
        let (x, y) = at.unwrap_or((room.0 / 2.0, room.1 / 2.0));
        let (x, y) = (x - room.0 / 2.0, y - room.1 / 2.0);
        let off = self.imp().off.get();
        let by = zoom / before;
        self.imp().zoom.set(zoom);
        self.imp().off.set((x - (x - off.0) * by, y - (y - off.1) * by));
        self.keep_inside();
        self.set_cursor_from_name(Some(if self.is_closer() { "grab" } else { "zoom-in" }));
        self.queue_draw();
    }

    fn zoom_by(&self, by: f64, at: Option<(f64, f64)>) {
        self.glide_to(self.imp().zoom.get() * by, at);
    }

    fn glide_to(&self, zoom: f64, at: Option<(f64, f64)>) {
        if let Some(gliding) = self.imp().gliding.take() {
            gliding.pause();
        }
        let target = adw::CallbackAnimationTarget::new(clone!(
            #[weak(rename_to = photo)]
            self,
            move |zoom| photo.set_zoom(zoom, at)
        ));
        let glide = adw::TimedAnimation::builder()
            .widget(self)
            .value_from(self.imp().zoom.get())
            .value_to(zoom.clamp(1.0, CLOSEST))
            .duration(180)
            .easing(adw::Easing::EaseOutCubic)
            .target(&target)
            .build();
        glide.play();
        *self.imp().gliding.borrow_mut() = Some(glide);
    }

    fn add_controls(&self) {
        self.set_cursor_from_name(Some("zoom-in"));
        let pointer: Rc<Cell<Option<(f64, f64)>>> = Rc::default();
        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion(clone!(
            #[strong]
            pointer,
            move |_, x, y| pointer.set(Some((x, y)))
        ));
        self.add_controller(motion);
        let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        wheel.connect_scroll(clone!(
            #[weak(rename_to = photo)]
            self,
            #[strong]
            pointer,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |wheel, _, down| {
                // A touchpad's are many and small.
                let step: f64 = if wheel.unit() == gdk::ScrollUnit::Wheel { 0.2 } else { 0.01 };
                if let Some(gliding) = photo.imp().gliding.take() {
                    gliding.pause();
                }
                photo.set_zoom(photo.imp().zoom.get() * (-down * step).exp(), pointer.get());
                glib::Propagation::Stop
            }
        ));
        self.add_controller(wheel);

        let from = Rc::new(Cell::new((0.0, 0.0)));
        let drag = gtk::GestureDrag::new();
        drag.connect_drag_begin(clone!(
            #[weak(rename_to = photo)]
            self,
            #[strong]
            from,
            move |_, _, _| from.set(photo.imp().off.get())
        ));
        drag.connect_drag_update(clone!(
            #[weak(rename_to = photo)]
            self,
            #[strong]
            from,
            move |_, across, down| {
                if photo.is_closer() {
                    let from = from.get();
                    photo.imp().off.set((from.0 + across, from.1 + down));
                    photo.keep_inside();
                    photo.set_cursor_from_name(Some("grabbing"));
                    photo.queue_draw();
                }
            }
        ));
        drag.connect_drag_end(clone!(
            #[weak(rename_to = photo)]
            self,
            move |drag, across, down| {
                photo.set_cursor_from_name(Some(if photo.is_closer() { "grab" } else { "zoom-in" }));
                // It was a click: closer there, or whole again; beside the
                // picture it closes.
                if photo.drag_check_threshold(0, 0, across as i32, down as i32) {
                    return;
                }
                let Some((x, y)) = drag.start_point() else { return };
                let on_it =
                    photo.area().is_some_and(|area| area.contains_point(&graphene::Point::new(x as f32, y as f32)));
                if on_it {
                    photo.glide_to(if photo.is_closer() { 1.0 } else { 2.5 }, Some((x, y)));
                } else if let Some(clicked) = photo.imp().background.borrow().as_ref() {
                    clicked();
                }
            }
        ));
        self.add_controller(drag.clone());

        let start = Rc::new(Cell::new(1.0));
        let pinch = gtk::GestureZoom::new();
        pinch.connect_begin(clone!(
            #[weak(rename_to = photo)]
            self,
            #[weak]
            drag,
            #[strong]
            start,
            move |_, _| {
                start.set(photo.imp().zoom.get());
                drag.set_state(gtk::EventSequenceState::Denied);
            }
        ));
        pinch.connect_scale_changed(clone!(
            #[weak(rename_to = photo)]
            self,
            move |pinch, by| photo.set_zoom(start.get() * by, pinch.bounding_box_center())
        ));
        self.add_controller(pinch);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_fit_and_stay_on_the_screen() {
        assert_eq!(fitted((4000.0, 3000.0), (2000.0, 1000.0)), (4000.0 / 3.0, 1000.0));
        assert_eq!(fitted((100.0, 100.0), (2000.0, 1000.0)), (200.0, 200.0));
        assert_eq!(inside(50.0, 800.0, 1000.0), 0.0, "no moving what's all there");
        assert_eq!(inside(500.0, 1400.0, 1000.0), 200.0);
        assert_eq!(inside(-500.0, 1400.0, 1000.0), -200.0);
    }
}
