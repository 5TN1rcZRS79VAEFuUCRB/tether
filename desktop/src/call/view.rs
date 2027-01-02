//! The call window: a tile for each person, and the call controls.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
    time::{Duration, Instant},
};

use adw::prelude::*;
use gtk::{
    gdk, gio,
    glib::{self, clone},
    graphene,
};

use tether_core::call::absent::Ringing;

use super::{
    absent::{Away, NotThere},
    engine::{Connection, Frame, FrameSlot},
    mixer::{self, Mixer, Sound},
    stage::{Kind, Layout, Member, Stage},
    user_of,
};

use crate::{
    dialogs,
    look::{self, Flight, Head, Hue, Pages, Whereabouts},
    pictures,
    zoom::px,
};

/// Called with a tile's identity, whether it's a shared screen, and the new volume.
type VolumeChanged = RefCell<Option<Box<dyn Fn(&str, bool, f64)>>>;

/// The tile key for the local person.
pub const ME: &str = "";
/// The tile with what this device shares.
const MY_SCREEN: &str = "#screen";
/// The tile that stands in for the others until someone's there.
const NOBODY: &str = "?";
/// The shape of a video until its first picture is here, and of the small
/// tiles.
const WIDE: f64 = 16.0 / 9.0;
/// Phones that stop sharing send a last picture of a few pixels.
const TINY: u32 = 16;
/// How often to look whether everybody is shown as large as before.
pub const LOOKS_EVERY: Duration = Duration::from_millis(250);
/// Only its first picture tells what shape a shared screen has, so it has no
/// place before that. If none comes for so many looks, it gets one without.
const WAITS: u32 = 6;
/// A click on whoever is large waits so long whether there's a second one.
const SECOND_CLICK: Duration = Duration::from_millis(250);
/// In full screen the buttons get out of the way after this long.
const IDLE_SECONDS: u32 = 3;
/// How long the window has to get the size it was asked to have. Some desktops
/// don't give it that.
const PATIENCE: Duration = Duration::from_millis(250);
/// How large a picture is made; it's then shown at the size there's room for.
const AVATAR: i32 = 112;

/// How long a connection has to be bad before the line over the tiles says so.
const BAD_FOR: Duration = Duration::from_secs(5);

struct Tile {
    child: gtk::Overlay,
    avatar: adw::Avatar,
    stack: gtk::Stack,
    picture: gtk::Picture,
    /// Their name and what's up with them.
    tag: gtk::Box,
    /// The volume and so on; not for yourself.
    tools: Option<gtk::Box>,
    hue: Hue,
    muted: gtk::Image,
    /// They share their screen.
    sharing: gtk::Image,
    /// Says so when their connection is weak or gone.
    connection: gtk::Label,
    /// Since when it is.
    bad: Cell<Option<Instant>>,
    warning: gtk::Label,
    slot: RefCell<Option<FrameSlot>>,
    /// How much wider than high their video is.
    shape: Cell<f64>,
    /// How much longer this screen waits for its first picture.
    waits: Cell<u32>,
    /// Their camera is off for now (muted, not gone): show the avatar.
    paused: Cell<bool>,
    /// How loud they and their screen play; not on your own tiles.
    volume: Option<gtk::MenuButton>,
    /// Puts the tile on the whole window; not on your own tiles.
    full: Option<gtk::Button>,
    /// Makes it as large as the others again.
    less: gtk::Button,
    name: String,
}

/// The call, shown in the main window's content side.
pub struct CallWindow {
    pub root: adw::ToolbarView,
    /// Back to the conversations, leaving the call running.
    pub chat: gtk::Button,
    /// Over the chat while the call is out of sight.
    pub bar: gtk::Box,
    /// The bar's way back to the call.
    pub back: gtk::Button,
    bar_name: gtk::Label,
    bar_time: gtk::Label,
    /// On top of the call.
    header: gtk::Widget,
    title: gtk::Label,
    subtitle: gtk::Label,
    stage: Stage,
    /// In a group people come as they like, and can be rung one by one.
    group: bool,
    pub absent: NotThere,
    /// Shown until someone else is there: who's being called.
    waiting: Member,
    waiting_status: gtk::Label,
    /// You're still getting into it, and what it says about that.
    joining: Cell<bool>,
    joining_said: gtk::Label,
    /// Whoever is known to be in it already, by their user ids: they're there
    /// from the start, and get their own tile once it's told that they are.
    known: RefCell<HashMap<String, Member>>,
    /// Tile keys in display order; you come last.
    order: RefCell<Vec<String>>,
    /// The tile that was clicked to have it large.
    pinned: RefCell<Option<String>>,
    /// A shared screen is large by itself, unless it was clicked away.
    screen_large: Cell<bool>,
    /// The first click of two, for as long as a second can come.
    last_click: RefCell<Option<Click>>,
    /// What's up with the call.
    status: RefCell<Option<String>>,
    /// The microphone is on, but there's nothing to hear.
    silent: Cell<bool>,
    /// Since when the connection has been too slow for any video.
    too_slow: Cell<Option<Instant>>,
    /// They know, and closed the line that says so.
    silence_known: Cell<bool>,
    /// The line over the tiles that says the most important of it.
    note: gtk::Revealer,
    note_text: gtk::Label,
    choose_microphone: gtk::Button,
    close_note: gtk::Button,
    pub microphone: gtk::ToggleButton,
    /// On: hearing nobody.
    pub deafen: gtk::ToggleButton,
    pub camera: gtk::ToggleButton,
    pub screen: gtk::ToggleButton,
    pub hang_up: gtk::Button,
    tiles: RefCell<HashMap<String, Tile>>,
    /// Since when someone else has been there.
    started: Cell<Option<Instant>>,
    connected: Cell<bool>,
    encrypted: Cell<bool>,
    volume_changed: VolumeChanged,
    /// Identities whose shared screen has its own sound.
    screen_sound: RefCell<HashSet<String>>,
    /// Sets how loud they are, and the tile it was opened on last.
    mixer: RefCell<Option<(String, Mixer)>>,
    /// The tile on the whole window, if any, and what it's about to be.
    full: RefCell<Option<Full>>,
    asked: RefCell<Option<Asked>>,
    /// Done once the window is its own size again: the call is over.
    over: RefCell<Option<Box<dyn FnOnce()>>>,
    controls: gtk::Box,
    over_controls: gtk::EventControllerMotion,
    /// Where the pointer last was, and hides the buttons once it rests.
    pointer: Cell<(f64, f64)>,
    idle: RefCell<Option<glib::SourceId>>,
}

/// A click on a tile, and what was large before it.
struct Click {
    key: String,
    when: Instant,
    /// On the stage.
    place: (f32, f32),
    pinned: Option<String>,
    screen_large: bool,
}

/// A tile on the whole window, and how the window was before.
struct Full {
    key: String,
    was_full_screen: bool,
    /// Keeps the conversation list away: from a narrow window, it would come
    /// back with the room there's then.
    without_list: Option<(adw::NavigationSplitView, glib::SignalHandlerId)>,
}

/// The window has been asked for the size for that tile, or for its own again.
struct Asked {
    key: Option<String>,
    was_full_screen: bool,
    window: gtk::Window,
    waiting: Option<(glib::SignalHandlerId, glib::SourceId)>,
}

impl Drop for Asked {
    fn drop(&mut self) {
        if let Some((answer, patience)) = self.waiting.take() {
            self.window.disconnect(answer);
            patience.remove();
        }
    }
}

impl CallWindow {
    /// `picture` is the conversation's, for as long as nobody's there.
    pub fn new(
        (conversation, group): (&str, bool),
        picture: Option<&gdk::Texture>,
        my_name: &str,
        my_picture: Option<&gdk::Texture>,
    ) -> Rc<Self> {
        let title = gtk::Label::builder().label(conversation).ellipsize(gtk::pango::EllipsizeMode::End).build();
        title.add_css_class("name");
        title.set_xalign(0.0);
        let subtitle = gtk::Label::builder().label("Connecting…").ellipsize(gtk::pango::EllipsizeMode::End).build();
        subtitle.add_css_class("detail");
        subtitle.add_css_class("numeric");
        subtitle.set_xalign(0.0);
        let titles = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .valign(gtk::Align::Center)
            .margin_end(px(8))
            .css_classes(["title-button"])
            .build();
        titles.append(&title);
        titles.append(&subtitle);
        let header = Head::new("call-top");
        header.start.append(&titles);
        let chat_content = adw::ButtonContent::builder().icon_name("mail-unread-symbolic").label("Chat").build();
        let chat = gtk::Button::builder().child(&chat_content).tooltip_text("Show the Chat; the Call Goes On").build();
        chat.set_valign(gtk::Align::Center);
        chat.update_property(&[gtk::accessible::Property::Label("Chat")]);
        let absent = NotThere::new();
        // In a narrow window the name needs the room of their words.
        for (content, word) in [(&chat_content, "Chat"), (&absent.word, "Ring")] {
            let word = move |_: &glib::Binding, narrow: bool| Some(if narrow { "" } else { word });
            header.back.bind_property("visible", content, "label").transform_to(word).sync_create().build();
        }
        let beside = gtk::Box::new(gtk::Orientation::Horizontal, px(4));
        beside.append(&absent.button);
        beside.append(&chat);
        header.end.append(&look::Melts::new(&beside));

        let hue = look::hue_of(conversation);
        let (waiting, waiting_status) = stand_in(NOBODY, conversation, picture);
        let joining_said = said("Joining…");
        joining_said.set_visible(false);

        let stage = Stage::new();
        stage.add_css_class("call-stage");
        stage.set_foot(&absent.row);
        stage.set_ringing(!group);
        let note_text = gtk::Label::builder().ellipsize(gtk::pango::EllipsizeMode::End).build();
        let choose_microphone = gtk::Button::builder().label("Choose Another…").action_name("app.sound").build();
        let close_note = gtk::Button::builder().icon_name("window-close-symbolic").tooltip_text("Hide").build();
        close_note.add_css_class("circular");
        close_note.add_css_class("flat");
        let status = gtk::Box::builder().spacing(px(10)).css_classes(["call-status"]).build();
        status.append(&note_text);
        status.append(&choose_microphone);
        status.append(&close_note);
        let note = gtk::Revealer::builder()
            .child(&look::Melts::new(&status))
            .transition_type(gtk::RevealerTransitionType::Crossfade)
            .transition_duration(180)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Start)
            .can_target(false)
            .build();
        let content = gtk::Overlay::builder().child(&stage).build();
        content.add_overlay(&note);

        let toggle = |icon: &str, class: &str| {
            let button = gtk::ToggleButton::builder().icon_name(icon).halign(gtk::Align::Center).build();
            button.add_css_class("circular");
            button.add_css_class("call-control");
            button.add_css_class(class);
            button
        };
        let microphone = toggle("audio-input-microphone-symbolic", "hears");
        microphone.set_active(true);
        let deafen = toggle("audio-headphones-symbolic", "deafen");
        let camera = toggle("camera-disabled-symbolic", "shows");
        let screen = toggle("video-display-symbolic", "shows");
        let hang_up = gtk::Button::builder().icon_name("call-stop-symbolic").halign(gtk::Align::Center).build();
        hang_up.set_tooltip_text(Some("Leave Call (Ctrl+Shift+H)"));
        for class in ["circular", "call-control", "hang-up"] {
            hang_up.add_css_class(class);
        }
        let settings = gtk::Button::builder()
            .icon_name("pan-up-symbolic")
            .tooltip_text("Sound Settings")
            .action_name("app.sound")
            .valign(gtk::Align::Center)
            .build();
        settings.add_css_class("circular");
        settings.add_css_class("flat");
        settings.add_css_class("call-more");
        let sound = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        sound.append(&captioned(&microphone));
        sound.append(&settings);
        let controls = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .halign(gtk::Align::Center)
            .margin_top(px(10))
            .margin_bottom(px(14))
            .build();
        controls.add_css_class("call-controls");
        controls.append(&sound);
        controls.append(&captioned(&deafen));
        controls.append(&captioned(&camera));
        controls.append(&captioned(&screen));
        let leave = gtk::Box::new(gtk::Orientation::Vertical, px(4));
        leave.append(&hang_up);
        leave.append(&caption("Leave"));
        controls.append(&leave);
        let over_controls = gtk::EventControllerMotion::new();
        controls.add_controller(over_controls.clone());

        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header.root);
        toolbar.set_content(Some(&content));
        toolbar.add_bottom_bar(&controls);
        toolbar.add_css_class("call-window");
        toolbar.set_focusable(true);
        look::wear(&toolbar, hue);

        let (bar, back, bar_name, bar_time) = call_bar(conversation, picture, &microphone, &hang_up);
        let view = Rc::new(Self {
            root: toolbar,
            header: header.root.upcast(),
            chat,
            bar,
            back,
            bar_name,
            bar_time,
            title,
            subtitle,
            stage,
            group,
            absent,
            waiting,
            waiting_status,
            joining: Cell::new(false),
            joining_said,
            known: RefCell::default(),
            order: RefCell::default(),
            pinned: RefCell::default(),
            screen_large: Cell::new(true),
            last_click: RefCell::default(),
            status: RefCell::default(),
            silent: Cell::default(),
            too_slow: Cell::default(),
            silence_known: Cell::default(),
            note,
            note_text,
            choose_microphone,
            close_note,
            microphone,
            deafen,
            camera,
            screen,
            hang_up,
            tiles: RefCell::default(),
            started: Cell::new(None),
            connected: Cell::new(false),
            encrypted: Cell::new(true),
            volume_changed: VolumeChanged::default(),
            mixer: RefCell::default(),
            screen_sound: RefCell::default(),
            full: RefCell::default(),
            asked: RefCell::default(),
            over: RefCell::default(),
            controls,
            over_controls,
            pointer: Cell::new((0.0, 0.0)),
            idle: RefCell::default(),
        });
        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion(clone!(
            #[weak]
            view,
            move |_, x, y| {
                // Things moving under a resting pointer count as motion too.
                if view.pointer.replace((x, y)) != (x, y) && view.full.borrow().is_some() {
                    view.show_controls();
                }
            }
        ));
        view.root.add_controller(motion);
        view.catch_second_clicks();
        let actions = gio::SimpleActionGroup::new();
        let full_screen = gio::SimpleAction::new("full-screen", Some(glib::VariantTy::STRING));
        full_screen.connect_activate(clone!(
            #[weak]
            view,
            move |_, key| {
                view.toggle_full(&key.and_then(|key| key.get::<String>()).unwrap_or_default());
            }
        ));
        actions.add_action(&full_screen);
        view.root.insert_action_group("call", Some(&actions));
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(clone!(
            #[weak]
            view,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, _| {
                let left = key == gdk::Key::Escape && view.leave_full_screen();
                if left { glib::Propagation::Stop } else { glib::Propagation::Proceed }
            }
        ));
        view.root.add_controller(keys);
        view.close_note.connect_clicked(clone!(
            #[weak]
            view,
            move |_| {
                view.silence_known.set(true);
                view.show_note();
            }
        ));
        view.absent.connect_room_changed(clone!(
            #[weak]
            view,
            move || view.place_absent()
        ));
        view.stage.connect_landed(clone!(
            #[weak]
            view,
            move || {
                view.joined();
                view.relayout();
            }
        ));
        view.add_person(ME, my_name, my_picture);
        for (button, words) in [
            (&view.microphone, microphone_words as Words),
            (&view.deafen, deafen_words),
            (&view.camera, camera_words),
            (&view.screen, screen_words),
        ] {
            describe(button, words, button.is_active());
            button.connect_toggled(move |button| describe(button, words, button.is_active()));
        }
        glib::timeout_add_seconds_local(
            1,
            clone!(
                #[weak]
                view,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    view.update_subtitle();
                    view.show_note();
                    glib::ControlFlow::Continue
                }
            ),
        );
        view
    }

    /// You're getting into a call that these are in already, as far as that's
    /// known: their user ids, names and pictures.
    pub fn joins(&self, people: impl IntoIterator<Item = (String, String, Option<gdk::Texture>)>) {
        self.joining.set(true);
        look::shows(&self.joining_said, true);
        for (user_id, name, picture) in people {
            let (member, status) = stand_in(&user_id, &name, picture.as_ref());
            status.set_visible(false);
            self.known.borrow_mut().insert(user_id.clone(), Member { away: false, ..member });
            self.place(&user_id);
        }
        // It doesn't ring anywhere.
        self.stage.set_ringing(false);
        self.relayout();
    }

    pub fn set_status(&self, text: Option<&str>) {
        // A sentence a line. Without one somebody has come, and the last one
        // fades.
        if let Some(text) = text {
            self.waiting_status.set_label(&text.replace(". ", ".\n"));
        }
        *self.status.borrow_mut() = text.map(str::to_owned);
        self.show_note();
    }

    /// Whoever was there hung up: they aren't called any more, nor waited for.
    pub fn hung_up(&self) {
        self.waiting_status.set_label("");
    }

    pub fn set_silent(&self, silent: bool) {
        if self.silent.replace(silent) != silent {
            self.silence_known.set(false);
            self.show_note();
        }
    }

    pub fn set_too_slow(&self, too_slow: bool) {
        self.too_slow.set(too_slow.then(Instant::now));
        self.show_note();
    }

    /// Whoever of the group isn't in the call.
    pub fn show_absent(&self, people: Vec<Away>) {
        self.stage.set_ringing(!self.group || people.iter().any(|one| one.ringing == Ringing::Now));
        self.absent.show(people);
        self.place_absent();
    }

    /// Alone you see their faces, and from then on the button. Also when they
    /// don't all have room.
    fn place_absent(&self) {
        let alone = self.people() == 0;
        let any = !self.absent.is_empty();
        self.stage.show_foot(any && alone);
        look::shows(&self.absent.button, any && !(alone && self.absent.all_in_row()));
    }

    /// The line over the tiles, which takes the name's place in the bar over
    /// the chat.
    fn show_note(&self) {
        // While waiting it's under their name already.
        let alone = self.people() == 0;
        let status = self.status.borrow().clone();
        let silent = !alone && status.is_none() && self.silent.get() && !self.silence_known.get();
        let text = match status {
            _ if alone => None,
            Some(status) => Some(status),
            None if silent => Some("Your microphone is silent".to_owned()),
            None if self.too_slow.get().is_some_and(|since| since.elapsed() >= BAD_FOR) => {
                Some("Your connection is too slow for video right now".to_owned())
            }
            None => self.weak_connection(),
        };
        self.note.set_reveal_child(text.is_some());
        // Unseen, it still is as large, over somebody's picture.
        self.note.set_can_target(text.is_some());
        // While it goes it says what it said.
        if let Some(text) = &text {
            if self.note_text.label() != *text {
                look::turn(&self.note_text);
            }
            self.choose_microphone.set_visible(silent);
            self.close_note.set_visible(silent);
            self.note_text.set_label(text);
        }
        // Nobody should be under it.
        let high = self.note.child().filter(|_| text.is_some());
        self.stage.leave_room(high.map_or(0, |status| status.measure(gtk::Orientation::Vertical, -1).1));
        self.bar_name.set_label(text.as_deref().unwrap_or(&self.title.label()));
    }

    /// Whose connection has been bad for more than a moment.
    fn weak_connection(&self) -> Option<String> {
        let tiles = self.tiles.borrow();
        let bad = |tile: &Tile| tile.bad.get().is_some_and(|since| since.elapsed() >= BAD_FOR);
        if tiles.get(ME).is_some_and(bad) {
            return Some("Your connection is weak: others may not hear you well".to_owned());
        }
        let order = self.order.borrow();
        let names: Vec<&str> =
            order.iter().filter_map(|key| tiles.get(key)).filter(|tile| bad(tile)).map(|tile| &*tile.name).collect();
        whose_connection(&names)
    }

    /// The call is up, with these in it.
    pub fn connected(&self, there: &HashSet<String>) {
        self.connected.set(true);
        self.update_subtitle();
        if self.joining.get() {
            look::shows(&self.joining_said, false);
            self.stage.set_ringing(!self.group);
            // Whoever is there has their own tile in a moment.
            let gone = |user: &String| !there.iter().any(|identity| user_of(identity) == user);
            let gone: Vec<String> = self.known.borrow().keys().filter(|user| gone(user)).cloned().collect();
            self.known.borrow_mut().retain(|user, _| !gone.contains(user));
            self.order.borrow_mut().retain(|key| !gone.contains(key));
            self.joined();
            self.relayout();
        }
    }

    /// The line goes from the others to you, once whoever rang is there.
    fn joined(&self) {
        if self.connected.get() && self.stage.awaited().is_none() {
            self.joining.set(false);
        }
    }

    fn update_subtitle(&self) {
        if !self.connected.get() {
            return;
        }
        let clock = self.clock();
        let people = match self.people() {
            0 | 1 => None,
            others => Some(format!("{} people", others + 1)),
        };
        let lock = if self.encrypted.get() { "End-to-end encrypted" } else { "Encryption problem" };
        let parts: Vec<&str> = [clock.as_deref(), people.as_deref(), Some(lock)].into_iter().flatten().collect();
        self.subtitle.set_label(&parts.join(" · "));
        self.bar_time.set_label(clock.as_deref().unwrap_or(if self.group { "Waiting…" } else { "Calling…" }));
    }

    /// How long the call has been going.
    pub fn clock(&self) -> Option<String> {
        let seconds = self.started.get()?.elapsed().as_secs();
        Some(if seconds >= 3600 {
            format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
        } else {
            format!("{}:{:02}", seconds / 60, seconds % 60)
        })
    }

    pub fn people(&self) -> usize {
        self.tiles.borrow().keys().filter(|key| !key.is_empty() && !key.ends_with("#screen")).count()
    }

    /// A tile for someone; their picture (if any) shows while their camera's off.
    pub fn add_person(self: &Rc<Self>, key: &str, name: &str, picture: Option<&gdk::Texture>) {
        if self.tiles.borrow().contains_key(key) {
            return;
        }
        let (identity, screen) = whose(key);
        let hue = if identity == ME { look::mine() } else { look::hue_of(name) };
        let avatar = pictures::avatar(AVATAR, name, picture);
        avatar.set_valign(gtk::Align::Center);
        avatar.set_halign(gtk::Align::Center);
        let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Contain).can_shrink(true).build();
        if key == ME {
            // You see yourself as in a mirror; everyone else gets the camera's
            // true picture, as they'd see you in person.
            picture.add_css_class("mirrored");
        }
        // Only as large as what's shown in it: a face behind a video asks for
        // no room.
        let stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .transition_duration(200)
            .hhomogeneous(false)
            .vhomogeneous(false)
            .build();
        stack.add_named(&avatar, Some("avatar"));
        stack.add_named(&picture, Some("video"));
        stack.set_visible_child_name("avatar");
        // A video's last picture stays until it has faded.
        stack.connect_transition_running_notify(clone!(
            #[weak]
            picture,
            move |stack| forget_video(stack, &picture)
        ));
        stack.add_css_class("call-picture");
        // With a video they're a tile, without one a picture in a ring.
        stack.connect_visible_child_name_notify(clone!(
            #[weak(rename_to = view)]
            self,
            move |_| view.relayout()
        ));

        let shown = match (identity == ME, screen) {
            (true, true) => "You're sharing".to_owned(),
            (true, false) => "You".to_owned(),
            (false, true) => format!("{name} is sharing"),
            (false, false) => name.to_owned(),
        };
        let label = gtk::Label::builder().label(&shown).ellipsize(gtk::pango::EllipsizeMode::End).build();
        label.set_max_width_chars(if screen { 28 } else { 18 });
        look::dye(&label, hue, true);
        let muted = gtk::Image::from_icon_name("microphone-disabled-symbolic");
        let sharing = gtk::Image::from_icon_name("video-display-symbolic");
        muted.set_tooltip_text(Some("Muted"));
        let connection = gtk::Label::builder().css_classes(["call-connection"]).build();
        let words = gtk::Box::builder().css_classes(["call-name"]).build();
        words.append(&label);
        // They come out from behind the name.
        for sign in [sharing.upcast_ref::<gtk::Widget>(), muted.upcast_ref(), connection.upcast_ref()] {
            words.append(&beside(sign, gtk::RevealerTransitionType::SlideRight));
        }
        // Its room around the words, too.
        let tag = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["call-tag"]).build();
        words.set_halign(gtk::Align::Center);
        let said = gtk::Box::new(gtk::Orientation::Vertical, 0);
        said.append(&words);
        if key == ME {
            said.append(&self.joining_said);
        }
        // And turns into what it says about them next.
        tag.append(&look::Melts::new(&said));
        let warning = gtk::Label::builder()
            .label("Can't decrypt")
            .tooltip_text(
                "Their audio and video can't be decrypted. Their device may be out of date with this conversation.",
            )
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Start)
            .build();
        warning.add_css_class("call-warning");
        look::fade(&warning, false);

        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&stack));
        overlay.add_overlay(&warning);
        // Out of the way until the pointer is on the tile.
        let tools = gtk::Box::builder().css_classes(["call-tools"]).build();
        let volume = (identity != ME).then(|| {
            let button = self.volume_button(key);
            tools.append(&button);
            button
        });
        // Someone's camera or screen can have the whole window.
        let full = (identity != ME).then(|| {
            let button = gtk::Button::builder()
                .icon_name("view-fullscreen-symbolic")
                .tooltip_text("Full Screen")
                .action_name("call.full-screen")
                .action_target(&key.to_variant())
                .build();
            button.add_css_class("call-tool");
            button.update_property(&[gtk::accessible::Property::Label(&format!("Full Screen for {name}"))]);
            // Only with a picture to fill the screen (or to get back out).
            tools.append(&beside(&button, gtk::RevealerTransitionType::SlideLeft));
            stack.connect_visible_child_name_notify(clone!(
                #[weak]
                button,
                move |stack| offer(&button, showing_video(stack) || is_exit(&button))
            ));
            button
        });
        let less = gtk::Button::builder()
            .icon_name("view-grid-symbolic")
            .tooltip_text("As Large as the Others")
            .css_classes(["call-tool"])
            .build();
        less.update_property(&[gtk::accessible::Property::Label("As Large as the Others")]);
        less.connect_clicked(clone!(
            #[weak(rename_to = view)]
            self,
            #[to_owned]
            key,
            move |_| view.clicked(&key)
        ));
        tools.append(&beside(&less, gtk::RevealerTransitionType::SlideLeft));
        if let Some(volume) = &volume {
            // A small tile is all under its buttons.
            for on in [overlay.upcast_ref::<gtk::Widget>(), tools.upcast_ref()] {
                let click = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
                click.connect_pressed(clone!(
                    #[weak]
                    volume,
                    move |_, _, _, _| volume.popup()
                ));
                on.add_controller(click);
            }
        }
        overlay.add_css_class("call-tile");
        overlay.set_overflow(gtk::Overflow::Hidden);
        self.add_click(&overlay, key);
        self.place(key);
        self.tiles.borrow_mut().insert(
            key.to_owned(),
            Tile {
                child: overlay,
                avatar,
                stack,
                picture,
                tag,
                tools: Some(tools),
                hue,
                muted,
                sharing,
                connection,
                bad: Cell::default(),
                warning,
                slot: RefCell::default(),
                shape: Cell::new(WIDE),
                waits: Cell::new(if screen { WAITS } else { 0 }),
                paused: Cell::new(false),
                volume,
                full,
                less,
                name: name.to_owned(),
            },
        );
        if self.started.get().is_none() && self.people() > 0 {
            self.started.set(Some(Instant::now()));
        }
        self.sounds_changed();
        self.update_subtitle();
        self.place_absent();
        self.relayout();
    }

    /// You go last; others in the order they joined. Whoever was known to be
    /// there keeps that place.
    fn place(&self, key: &str) {
        let mut order = self.order.borrow_mut();
        let at = |key: &str| order.iter().position(|other| other == key);
        let (identity, screen) = whose(key);
        let known = Some(user_of(identity)).filter(|user| *user != identity && self.known.borrow().contains_key(*user));
        if let Some((user, at)) = known.and_then(|user| Some((user, at(user)?))) {
            self.known.borrow_mut().remove(user);
            order[at] = key.to_owned();
            return;
        }
        // A screen goes next to whoever shares it.
        let owner = screen.then(|| at(identity)).flatten().map(|at| at + 1).filter(|_| identity != ME);
        let position = if key == ME { order.len() } else { owner.or_else(|| at(ME)).unwrap_or(order.len()) };
        order.insert(position, key.to_owned());
    }

    /// Call `changed` when someone's volume is changed on their tile.
    pub fn connect_volume(&self, changed: impl Fn(&str, bool, f64) + 'static) {
        *self.volume_changed.borrow_mut() = Some(Box::new(changed));
    }

    /// The button on someone's tile for how loud they are, and the screen they
    /// share.
    fn volume_button(self: &Rc<Self>, key: &str) -> gtk::MenuButton {
        let button = gtk::MenuButton::builder().css_classes(["call-volume"]).build();
        dialogs::hush_while_open(&button);
        // What there is to set can be something else each time.
        button.set_create_popup_func(clone!(
            #[weak(rename_to = view)]
            self,
            #[to_owned]
            key,
            move |button| {
                let most = (view.root.height() - px(150)).max(px(180));
                let mixer = Mixer::new(
                    view.sounds(&key),
                    most,
                    clone!(
                        #[weak]
                        view,
                        move |sound, level| {
                            if let Some(changed) = view.volume_changed.borrow().as_ref() {
                                changed(&sound.identity, sound.screen, level);
                            }
                            view.show_volumes();
                        }
                    ),
                );
                button.set_popover(Some(&mixer.popover));
                view.mixer.replace(Some((key.clone(), mixer)));
            }
        ));
        button
    }

    /// What can be turned up or down on that tile: whoever it's about, and in
    /// full screen everybody, as nobody else is in sight there.
    fn sounds(&self, key: &str) -> Vec<Sound> {
        let (tiles, with_sound) = (self.tiles.borrow(), self.screen_sound.borrow());
        let order = self.order.borrow();
        let there = order.iter().filter_map(|key| {
            let (identity, screen) = whose(key);
            let tile = tiles.get(key).filter(|_| identity != ME && (!screen || with_sound.contains(identity)))?;
            Some(Sound { identity: identity.to_owned(), screen, name: tile.name.clone(), hue: tile.hue })
        });
        mixer::together(there.collect(), whose(key), self.full.borrow().is_some())
    }

    /// Say on the tiles how loud they are.
    fn show_volumes(&self) {
        for (key, tile) in self.tiles.borrow().iter() {
            let Some(button) = &tile.volume else { continue };
            let sounds = self.sounds(key);
            button.set_visible(!sounds.is_empty());
            let Some(first) = sounds.first() else { continue };
            button.set_icon_name(mixer::sign(first.level()));
            button.set_tooltip_text(Some(first.title()));
            button.update_property(&[gtk::accessible::Property::Label(&first.label())]);
        }
    }

    /// Somebody came or left, or their screen's sound did.
    fn sounds_changed(&self) {
        self.show_volumes();
        self.open_mixer(|key, mixer| mixer.set(self.sounds(key)));
    }

    /// The volumes that are being set, and the tile that's on, if they are.
    fn open_mixer<R>(&self, with: impl FnOnce(&str, &Mixer) -> R) -> Option<R> {
        let last = self.mixer.borrow();
        let (key, mixer) = last.as_ref().filter(|(_, mixer)| mixer.popover.is_visible())?;
        Some(with(key, mixer))
    }

    /// A click makes a tile large, or everyone the same size again; a double
    /// click puts it on the whole window.
    fn add_click(self: &Rc<Self>, tile: &gtk::Overlay, key: &str) {
        let click = gtk::GestureClick::new();
        let key = key.to_owned();
        click.connect_released(clone!(
            #[weak(rename_to = view)]
            self,
            #[weak]
            tile,
            move |_, _, x, y| {
                let point = tile.compute_point(&view.stage, &graphene::Point::new(x as f32, y as f32));
                let place = point.map_or((0.0, 0.0), |point| (point.x(), point.y()));
                view.released(Some(&key), place);
            }
        ));
        tile.add_controller(click);
    }

    /// The first click of two often takes its tile away from under the pointer,
    /// and the second meets none.
    fn catch_second_clicks(self: &Rc<Self>) {
        let click = gtk::GestureClick::new();
        let beside = Rc::new(Cell::new(false));
        click.connect_pressed(clone!(
            #[weak(rename_to = view)]
            self,
            #[strong]
            beside,
            move |_, _, x, y| {
                let met = view.stage.pick(x, y, gtk::PickFlags::DEFAULT);
                beside.set(met.as_ref() == Some(view.stage.upcast_ref()));
            }
        ));
        click.connect_released(clone!(
            #[weak(rename_to = view)]
            self,
            move |_, _, x, y| {
                if beside.get() {
                    view.released(None, (x as f32, y as f32));
                }
            }
        ));
        self.stage.add_controller(click);
    }

    /// The tiles move with the first click, so the second of two can be on
    /// another one, or on none: what counts is where on the stage they were.
    fn released(self: &Rc<Self>, key: Option<&str>, place: (f32, f32)) {
        let first = self.last_click.take().filter(|first| {
            let soon = Duration::from_millis(self.root.settings().gtk_double_click_time().max(0) as u64);
            first.when.elapsed() <= soon && (first.place.0 - place.0).hypot(first.place.1 - place.1) < 8.0
        });
        if let Some(first) = first {
            // It had already changed something.
            *self.pinned.borrow_mut() = first.pinned;
            self.screen_large.set(first.screen_large);
            self.relayout();
            return self.toggle_full(&first.key);
        }
        let Some(key) = key else { return };
        self.last_click.replace(Some(Click {
            key: key.to_owned(),
            when: Instant::now(),
            place,
            pinned: self.pinned.borrow().clone(),
            screen_large: self.screen_large.get(),
        }));
        if self.full.borrow().is_none() {
            self.clicked(key);
        }
    }

    fn clicked(self: &Rc<Self>, key: &str) {
        // Without a video there's nothing to see larger.
        if self.stage.is_round(key) {
            return self.stage.pluck(key, 330.0);
        }
        if self.large().as_deref() != Some(key) {
            *self.pinned.borrow_mut() = Some(key.to_owned());
            return self.relayout();
        }
        if self.shown().len() <= 2 {
            return;
        }
        // All as large as each other, unless this was the first of two clicks,
        // for full screen: nobody goes anywhere just before that.
        let when = self.last_click.borrow().as_ref().map(|click| click.when);
        let key = key.to_owned();
        glib::timeout_add_local_once(
            SECOND_CLICK,
            clone!(
                #[weak(rename_to = view)]
                self,
                move || {
                    let only = view.last_click.borrow().as_ref().map(|click| click.when) == when;
                    if only && view.large().as_ref() == Some(&key) {
                        view.pinned.take();
                        view.screen_large.set(false);
                        view.relayout();
                    }
                }
            ),
        );
    }

    /// Who is shown larger than the others.
    fn large(&self) -> Option<String> {
        let shown = self.shown();
        match self.layout(&shown) {
            Layout::Spotlight(large) | Layout::Duo { large, .. } => shown.into_iter().nth(large),
            _ => None,
        }
    }

    /// The keys of the tiles there are now, in order.
    fn shown(&self) -> Vec<String> {
        let (tiles, known) = (self.tiles.borrow(), self.known.borrow());
        let has_place =
            |key: &&String| known.contains_key(*key) || tiles.get(*key).is_some_and(|tile| tile.waits.get() == 0);
        let mut shown: Vec<String> = self.order.borrow().iter().filter(has_place).cloned().collect();
        if self.people() == 0 && known.is_empty() {
            shown.insert(0, NOBODY.to_owned());
        }
        shown
    }

    fn layout(&self, shown: &[String]) -> Layout {
        let place = |key: &str| shown.iter().position(|shown| shown == key);
        if let Some(only) = self.full.borrow().as_ref().and_then(|full| place(&full.key)) {
            return Layout::Only(only);
        }
        let pinned = self.pinned.borrow().as_deref().and_then(place);
        // Your own screen is out of the way in a corner, unless you want to
        // see it.
        let mine = place(MY_SCREEN).filter(|mine| pinned != Some(*mine));
        let others: Vec<usize> = (0..shown.len()).filter(|at| Some(*at) != mine).collect();
        if let [first, second] = others[..] {
            let (large, small) = if pinned == Some(second) { (second, first) } else { (first, second) };
            return Layout::Duo { large, small };
        }
        let screen = || {
            let theirs = |key: &String| key.ends_with("#screen") && !key.starts_with('#');
            shown.iter().rposition(theirs).filter(|_| self.screen_large.get())
        };
        // Nobody there yet: whoever is being called stays the main thing.
        match pinned.or_else(screen).or_else(|| place(NOBODY)) {
            Some(large) => Layout::Spotlight(large),
            None => Layout::Grid,
        }
    }

    fn relayout(&self) {
        let shown = self.shown();
        let layout = self.layout(&shown);
        let (tiles, known, awaited) = (self.tiles.borrow(), self.known.borrow(), self.stage.awaited());
        let member = |(index, key): (usize, &String)| {
            let Some(tile) = tiles.get(key) else { return known.get(key).unwrap_or(&self.waiting).clone() };
            let small = match layout {
                Layout::Duo { small, .. } => small == index,
                Layout::Spotlight(large) => large != index,
                _ => false,
            };
            let screen = key.ends_with("#screen");
            // Tiles have their video's shape, except for the small ones with a
            // camera: that fills them.
            let shape = if small && !screen { WIDE } else { tile.shape.get() };
            let full = matches!(layout, Layout::Only(_));
            tile.picture.set_content_fit(if full { gtk::ContentFit::Contain } else { gtk::ContentFit::Cover });
            offer(&tile.sharing, !screen && tiles.contains_key(&format!("{key}#screen")));
            offer(&tile.less, layout == Layout::Spotlight(index) && shown.len() > 2);
            Member {
                key: key.clone(),
                tile: tile.child.clone().upcast(),
                avatar: tile.avatar.clone(),
                tag: tile.tag.clone().upcast(),
                tools: tile.tools.clone().map(Cast::upcast),
                hue: tile.hue,
                kind: match key.as_str() {
                    MY_SCREEN => Kind::Mine(shape),
                    // A screen is large even without a picture.
                    _ if screen => Kind::Video(shape),
                    // It's their picture that flies here.
                    _ if showing_video(&tile.stack) && awaited.as_ref() != Some(key) => Kind::Video(shape),
                    _ => Kind::Picture,
                },
                away: key == ME && self.joining.get(),
            }
        };
        let members = shown.iter().enumerate().map(member).collect();
        self.stage.arrange(members, layout);
    }

    /// Whom the call is about, where that's one: whoever it's with, or the
    /// group for as long as nobody is there.
    fn other(&self) -> Option<String> {
        let first = self.shown().into_iter().next()?;
        (first == NOBODY || !self.group).then_some(first)
    }

    /// Where they are, if they're in a ring.
    pub fn whereabouts(&self, pages: &Pages) -> Option<Whereabouts> {
        self.stage.whereabouts(&self.other()?, pages)
    }

    /// They fly there from another page, or that one of those who are in it.
    pub fn flight(&self, from: Whereabouts, who: Option<&str>) -> Option<Flight> {
        let key = match who {
            Some(who) => self.shown().into_iter().find(|key| user_of(key) == who)?,
            None => self.other()?,
        };
        let (avatar, hue) = match (self.tiles.borrow().get(&key), self.known.borrow().get(&key)) {
            (Some(tile), _) if showing_video(&tile.stack) => return None,
            (Some(tile), _) => (tile.avatar.clone(), tile.hue),
            (None, known) => {
                let member = known.unwrap_or(&self.waiting);
                (member.avatar.clone(), member.hue)
            }
        };
        let picture = pictures::shown_in(&avatar).or_else(|| pictures::face(&avatar.text()?, None))?;
        Some(Flight { from, to: Box::new(self.stage.awaits(&key)), picture, hue, arrived: Box::new(|| ()) })
    }

    /// Full screen for what's large, or back out of it.
    pub fn full_screen_pressed(self: &Rc<Self>) {
        let full = self.full.borrow().as_ref().map(|full| full.key.clone());
        let shown = self.shown();
        let key = full.or_else(|| match self.layout(&shown) {
            Layout::Spotlight(large) | Layout::Duo { large, .. } => Some(shown[large].clone()),
            _ => None,
        });
        if let Some(key) = key {
            self.toggle_full(&key);
        }
    }

    fn toggle_full(self: &Rc<Self>, key: &str) {
        if self.is_full(key) {
            return self.set_full(None);
        }
        // Only what has a picture, and not your own.
        let fits = self.tiles.borrow().get(key).is_some_and(|tile| tile.full.is_some() && showing_video(&tile.stack));
        if fits {
            self.set_full(Some(key));
        }
    }

    /// In full screen: show the buttons (and the pointer) for a moment.
    fn show_controls(self: &Rc<Self>) {
        self.set_idle(false);
        let hide = glib::timeout_add_seconds_local(
            IDLE_SECONDS,
            clone!(
                #[weak(rename_to = view)]
                self,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    // About to press something.
                    if view.over_controls.contains_pointer() || view.open_mixer(|_, _| ()).is_some() {
                        return glib::ControlFlow::Continue;
                    }
                    view.idle.take();
                    if view.full.borrow().is_some() {
                        view.set_idle(true);
                    }
                    glib::ControlFlow::Break
                }
            ),
        );
        self.idle.replace(Some(hide));
    }

    fn set_idle(&self, idle: bool) {
        if let Some(before) = self.idle.take() {
            before.remove();
        }
        self.root.set_reveal_bottom_bars(!idle);
        set_class(&self.root, "idle", idle);
        self.root.set_cursor_from_name(idle.then_some("none"));
    }

    /// Back to everyone's, if somebody is on the whole window.
    fn leave_full_screen(self: &Rc<Self>) -> bool {
        let is_in = self.full.borrow().is_some() || self.asked.borrow().is_some();
        if is_in {
            self.set_full(None);
        }
        is_in
    }

    /// The call is over, and its page goes with `then`: from full screen along
    /// with the window getting its own size again.
    pub fn leave(self: &Rc<Self>, then: impl FnOnce() + 'static) {
        self.over.replace(Some(Box::new(then)));
        if !self.leave_full_screen() {
            self.go();
        }
    }

    fn go(&self) {
        if let Some(over) = self.over.take() {
            over();
        }
    }

    /// Put `key`'s tile on the whole window (full screen), or with `None`
    /// go back to everyone's.
    fn set_full(self: &Rc<Self>, key: Option<&str>) {
        self.asked.take();
        let window = self.root.root().and_downcast::<gtk::Window>();
        let before = self.full.borrow().as_ref().map(|full| full.was_full_screen);
        let was_full_screen = before.unwrap_or_else(|| window.as_ref().is_some_and(|window| window.is_fullscreen()));
        let Some(window) = window.filter(|_| !was_full_screen) else { return self.fill(key, was_full_screen) };
        match key {
            Some(_) => window.fullscreen(),
            None => window.unfullscreen(),
        }
        if window.is_fullscreen() == key.is_some() {
            return self.fill(key, was_full_screen);
        }
        // Until the window is as large as it'll be, the desktop shows the last
        // that was in it. So that stays as it was, and changes along with it.
        let answered = |view: &Self| {
            if let Some(asked) = view.asked.take() {
                view.fill(asked.key.as_deref(), asked.was_full_screen);
            }
        };
        let answer = window.connect_fullscreened_notify(clone!(
            #[strong(rename_to = view)]
            self,
            move |_| answered(&view)
        ));
        let patience = glib::timeout_add_local_once(
            PATIENCE,
            clone!(
                #[strong(rename_to = view)]
                self,
                move || answered(&view)
            ),
        );
        let (key, waiting) = (key.map(str::to_owned), Some((answer, patience)));
        self.asked.replace(Some(Asked { key, was_full_screen, window, waiting }));
    }

    /// The same for what's in the window.
    fn fill(&self, key: Option<&str>, was_full_screen: bool) {
        let mut without_list = self.full.take().and_then(|full| full.without_list);
        let full = key.filter(|key| self.tiles.borrow().contains_key(*key)).map(str::to_owned);
        if self.over.borrow().is_some() {
            look::stretch(&self.root, &look::GoesOn::Nothing);
        } else if look::windows_stretch() {
            let tile = full.as_ref().and_then(|key| Some(self.tiles.borrow().get(key)?.child.clone().upcast()));
            let goes_on = tile.map_or_else(|| look::GoesOn::In(self.stage.clone().upcast()), look::GoesOn::From);
            look::stretch(&self.root, &goes_on);
        }
        self.stage.follow_window();
        if let Some(key) = full.clone() {
            // The conversation list beside the call goes too.
            let without_list = without_list.take().or_else(|| {
                let split = self
                    .root
                    .ancestor(adw::NavigationSplitView::static_type())
                    .and_downcast::<adw::NavigationSplitView>()?;
                split.set_collapsed(true);
                split.set_show_content(true);
                let handler = split.connect_collapsed_notify(|split| {
                    if !split.is_collapsed() {
                        split.set_collapsed(true);
                    }
                });
                Some((split, handler))
            });
            *self.full.borrow_mut() = Some(Full { key, was_full_screen, without_list });
        }
        for (key, tile) in self.tiles.borrow().iter() {
            if let Some(button) = &tile.full {
                let this = full.as_deref() == Some(key.as_str());
                button.set_icon_name(if this { "view-restore-symbolic" } else { "view-fullscreen-symbolic" });
                button.set_tooltip_text(Some(if this { "Exit Full Screen" } else { "Full Screen" }));
                let label = if this { "Exit Full Screen".to_owned() } else { format!("Full Screen for {}", tile.name) };
                button.update_property(&[gtk::accessible::Property::Label(&label)]);
                offer(button, this || showing_video(&tile.stack));
            }
        }
        self.sounds_changed();
        self.header.set_visible(full.is_none());
        // The controls lie over the picture then, while the pointer moves.
        self.root.set_extend_content_to_bottom_edge(full.is_some());
        set_class(&self.controls, "osd", full.is_some());
        self.set_idle(full.is_some());
        if full.is_some() {
            // Escape has to get here.
            self.root.grab_focus();
        }
        set_class(&self.root, "call-full", full.is_some());
        if let Some((split, handler)) = without_list {
            split.disconnect(handler);
            let window = split.root().and_downcast::<adw::ApplicationWindow>();
            split.set_collapsed(window.is_some_and(|window| window.current_breakpoint().is_some()));
        }
        self.relayout();
        self.go();
    }

    /// Whether `key`'s tile is on the whole window, or about to be.
    fn is_full(&self, key: &str) -> bool {
        let asked = self.asked.borrow().as_ref().map(|asked| asked.key.as_deref() == Some(key));
        asked.unwrap_or_else(|| self.full.borrow().as_ref().is_some_and(|full| full.key == key))
    }

    fn remove_tile(self: &Rc<Self>, key: &str) {
        if self.is_full(key) {
            self.set_full(None);
        }
        if self.tiles.borrow_mut().remove(key).is_some() {
            self.order.borrow_mut().retain(|k| k != key);
            self.pinned.borrow_mut().take_if(|pinned| pinned == key);
            self.sounds_changed();
            self.place_absent();
            self.relayout();
        }
    }

    pub fn remove_person(self: &Rc<Self>, key: &str) {
        self.screen_sound.borrow_mut().remove(key);
        self.remove_tile(key);
        self.remove_tile(&format!("{key}#screen"));
    }

    /// Someone's shared screen has its own sound, or no longer has.
    pub fn set_screen_sound(&self, identity: &str, present: bool) {
        if present {
            self.screen_sound.borrow_mut().insert(identity.to_owned());
        } else {
            self.screen_sound.borrow_mut().remove(identity);
        }
        self.sounds_changed();
    }

    pub fn set_muted(&self, key: &str, muted: bool) {
        if let Some(tile) = self.tiles.borrow().get(key) {
            offer(&tile.muted, muted);
            set_class(&tile.child, "muted", muted);
        }
    }

    pub fn set_connection(&self, key: &str, connection: Connection) {
        if let Some(tile) = self.tiles.borrow().get(key) {
            let text = match connection {
                Connection::Fine => "",
                Connection::Weak => "Weak connection",
                Connection::Lost => "Connection lost",
            };
            // While it goes it says what it said.
            if !text.is_empty() && tile.connection.label() != text {
                look::turn(&tile.connection);
                tile.connection.set_label(text);
            }
            offer(&tile.connection, !text.is_empty());
            let since = tile.bad.get().or_else(|| Some(Instant::now()));
            tile.bad.set(since.filter(|_| connection != Connection::Fine));
        }
        self.show_note();
    }

    /// Everyone else in the call, as shown.
    pub fn identities(&self) -> Vec<String> {
        self.tiles.borrow().keys().filter(|key| !key.is_empty() && !key.ends_with("#screen")).cloned().collect()
    }

    /// Every video ended at once: the call is joined afresh.
    pub fn videos_stopped(self: &Rc<Self>) {
        self.too_slow.set(None);
        let keys: Vec<String> = self.tiles.borrow().keys().cloned().collect();
        for key in keys {
            match key.strip_suffix("#screen") {
                Some(identity) => self.video_stopped(identity, true),
                None => self.video_stopped(&key, false),
            }
        }
    }

    /// The shorter side of someone's picture (or shared screen) as shown on the display, in the
    /// display's own pixels; 0 when nobody can see it. Phones held upright
    /// send tall pictures, so go by the picture's real shape.
    pub fn shown_size(&self, identity: &str, screen: bool) -> i32 {
        let tiles = self.tiles.borrow();
        let tile = if screen { tiles.get(&format!("{identity}#screen")) } else { tiles.get(identity) };
        let Some(tile) = tile else { return 0 };
        let waits = tile.waits.get() > 0;
        if !(if waits { self.has_room_for_screen() } else { tile.child.is_mapped() && !out_of_sight(&tile.child) }) {
            return 0;
        }
        // Without a picture so far, as large as it will be with one.
        let room = match (screen, waits) {
            (true, true) => self.stage.room_for_screen(),
            (false, _) if !showing_video(&tile.stack) => self.stage.room_for(identity),
            _ => None,
        };
        let (width, height) = room.unwrap_or_else(|| (tile.child.width(), tile.child.height()));
        let aspect = tile.picture.paintable().map(|picture| picture.intrinsic_aspect_ratio());
        // Until the first one is here a camera could be any shape: rather too
        // big. Most screens are wide.
        let size = match aspect.filter(|aspect| *aspect > 0.0).or(screen.then_some(16.0 / 9.0)) {
            Some(aspect) if tile.picture.content_fit() == gtk::ContentFit::Cover => {
                filled_short_side(width, height, aspect)
            }
            Some(aspect) => fitted_short_side(width, height, aspect),
            None => width.min(height),
        };
        size * tile.child.scale_factor()
    }

    /// Whether a screen would be seen if it came now.
    fn has_room_for_screen(&self) -> bool {
        self.stage.is_mapped() && !out_of_sight(&self.stage) && self.full.borrow().is_none()
    }

    /// Every `LOOKS_EVERY`: a shared screen whose first picture doesn't come
    /// isn't waited for any longer.
    pub fn look_for_screens(&self) {
        if !self.has_room_for_screen() {
            return;
        }
        let late = |(key, tile): (&String, &Tile)| {
            let waits = tile.waits.get();
            if waits > 1 {
                tile.waits.set(waits - 1);
            }
            (waits == 1).then(|| key.clone())
        };
        let late: Vec<String> = self.tiles.borrow().iter().filter_map(late).collect();
        for key in late {
            self.screen_comes(&key);
            self.relayout();
        }
    }

    /// A shared screen gets its place: that's what everyone looks at.
    fn screen_comes(&self, key: &str) {
        if let Some(tile) = self.tiles.borrow().get(key) {
            tile.waits.set(0);
        }
        if whose(key).0 != ME {
            self.screen_large.set(true);
            self.pinned.take();
        }
    }

    /// How loud someone talks right now, from 0 to 1.
    pub fn set_loud(&self, key: &str, loud: f64) {
        self.stage.set_loud(key, loud);
    }

    /// Whether the call can be seen, and not the rest of Tether or nothing.
    pub fn is_shown(&self) -> bool {
        self.stage.is_mapped()
    }

    pub fn set_encryption(&self, key: &str, ok: bool) {
        if let Some(tile) = self.tiles.borrow().get(key) {
            look::fade(&tile.warning, !ok);
        }
        let all_ok = self.tiles.borrow().values().all(|tile| !tile.warning.can_target());
        self.encrypted.set(all_ok);
        self.update_subtitle();
    }

    /// A video started: a screen gets its own tile, a camera replaces the avatar.
    pub fn video_started(self: &Rc<Self>, key: &str, name: &str, screen: bool, slot: FrameSlot) {
        let tile_key = if screen { format!("{key}#screen") } else { key.to_owned() };
        if screen {
            self.add_person(&tile_key, name, None);
        }
        if let Some(tile) = self.tiles.borrow().get(&tile_key) {
            *tile.slot.borrow_mut() = Some(slot);
        }
        // A frame may already be waiting: its "draw me" came before the tile
        // existed, and the slot won't ask again until it's emptied.
        self.video_frame(key, screen);
    }

    /// Draw the newest frame waiting for this video.
    pub fn video_frame(&self, key: &str, screen: bool) {
        let tile_key = if screen { format!("{key}#screen") } else { key.to_owned() };
        let tiles = self.tiles.borrow();
        let Some(tile) = tiles.get(&tile_key) else { return };
        let Some(frame) = tile.slot.borrow().as_ref().and_then(FrameSlot::take) else { return };
        if tile.paused.get() || frame.width.min(frame.height) <= TINY {
            return;
        }
        let picture = texture(frame);
        let shape = f64::from(picture.width()) / f64::from(picture.height().max(1));
        // Somebody turned their phone, or the window they share has another
        // size now.
        let turned = (tile.shape.replace(shape) - shape).abs() > shape * 0.01;
        tile.picture.set_paintable(Some(&picture));
        let (shown, comes) = (tile.stack.clone(), tile.waits.get() > 0);
        drop(tiles);
        if comes {
            self.screen_comes(&tile_key);
        }
        if turned && showing_video(&shown) {
            self.relayout();
        }
        // When there was none before, this lays them out anew. What only comes
        // now has nothing to fade from.
        let fades = if comes { gtk::StackTransitionType::None } else { shown.transition_type() };
        shown.set_visible_child_full("video", fades);
    }

    /// Their camera went off (or came back) without the video going away:
    /// show the avatar instead of the last frame, until frames come again.
    pub fn video_paused(&self, key: &str, screen: bool, paused: bool) {
        let tile_key = if screen { format!("{key}#screen") } else { key.to_owned() };
        let tiles = self.tiles.borrow();
        let Some(tile) = tiles.get(&tile_key) else { return };
        tile.paused.set(paused);
        if paused {
            tile.stack.set_visible_child_name("avatar");
            forget_video(&tile.stack, &tile.picture);
        }
    }

    /// The button to share looks as if it hadn't been pressed while it's still
    /// being asked what to share.
    pub fn set_asking_what_to_share(&self, asking: bool) {
        let shares = self.screen.is_active() && !asking;
        describe(&self.screen, screen_words, shares);
        if shares {
            self.screen.set_state_flags(gtk::StateFlags::CHECKED, false);
        } else {
            self.screen.unset_state_flags(gtk::StateFlags::CHECKED);
        }
    }

    pub fn video_stopped(self: &Rc<Self>, key: &str, screen: bool) {
        if screen {
            self.remove_tile(&format!("{key}#screen"));
            return;
        }
        if let Some(tile) = self.tiles.borrow().get(key) {
            tile.slot.borrow_mut().take();
            tile.stack.set_visible_child_name("avatar");
            forget_video(&tile.stack, &tile.picture);
        }
    }
}

fn set_class(widget: &impl IsA<gtk::Widget>, class: &str, on: bool) {
    if on {
        widget.add_css_class(class);
    } else {
        widget.remove_css_class(class);
    }
}

/// A control's icon, the word under it, and what its tooltip says.
type Words = fn(bool) -> (&'static str, &'static str, &'static str);

fn microphone_words(on: bool) -> (&'static str, &'static str, &'static str) {
    if on {
        ("audio-input-microphone-symbolic", "Mute", "Mute (Ctrl+M)")
    } else {
        ("microphone-disabled-symbolic", "Unmute", "Unmute (Ctrl+M)")
    }
}

fn deafen_words(on: bool) -> (&'static str, &'static str, &'static str) {
    if on {
        ("headphones-disabled-symbolic", "Undeafen", "Undeafen (Ctrl+Shift+M)")
    } else {
        ("audio-headphones-symbolic", "Deafen", "Deafen: Hear Nobody (Ctrl+Shift+M)")
    }
}

fn camera_words(on: bool) -> (&'static str, &'static str, &'static str) {
    if on {
        ("camera-web-symbolic", "Camera", "Turn Camera Off (Ctrl+E)")
    } else {
        ("camera-disabled-symbolic", "Camera", "Turn Camera On (Ctrl+E)")
    }
}

fn screen_words(on: bool) -> (&'static str, &'static str, &'static str) {
    if on {
        ("screen-shared-symbolic", "Stop", "Stop Sharing (Ctrl+Shift+E)")
    } else {
        ("video-display-symbolic", "Share", "Share Screen (Ctrl+Shift+E)")
    }
}

fn describe(button: &gtk::ToggleButton, words: Words, on: bool) {
    let (icon, word, tooltip) = words(on);
    button.set_icon_name(icon);
    button.set_tooltip_text(Some(tooltip));
    let label = tooltip.split_once(" (").map_or(tooltip, |(label, _)| label);
    button.update_property(&[gtk::accessible::Property::Label(label)]);
    if let Some(caption) = button.next_sibling().and_downcast::<gtk::Label>() {
        caption.set_label(word);
    }
}

fn caption(text: &str) -> gtk::Label {
    let caption = gtk::Label::new(Some(text));
    caption.add_css_class("call-caption");
    caption
}

/// A control with room under it for the word that says what pressing it does.
fn captioned(button: &gtk::ToggleButton) -> gtk::Box {
    let both = gtk::Box::new(gtk::Orientation::Vertical, px(4));
    both.append(button);
    both.append(&caption(""));
    both
}

/// What's said about somebody, under their name.
fn said(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .wrap(true)
        .max_width_chars(34)
        .justify(gtk::Justification::Center)
        .css_classes(["call-said"])
        .build()
}

/// Stands in for somebody until they're there: for who's being called, with
/// how that goes, or for whoever is there before you are.
fn stand_in(key: &str, name: &str, picture: Option<&gdk::Texture>) -> (Member, gtk::Label) {
    let (avatar, hue) = (pictures::avatar(AVATAR, name, picture), look::hue_of(name));
    avatar.set_halign(gtk::Align::Center);
    avatar.set_valign(gtk::Align::Center);
    let tile =
        gtk::Overlay::builder().child(&avatar).css_classes(["call-tile"]).overflow(gtk::Overflow::Hidden).build();
    let name = gtk::Label::builder()
        .label(name)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .max_width_chars(24)
        .css_classes(["call-name"])
        .build();
    look::dye(&name, hue, true);
    let status = said("");
    let tag = gtk::Box::builder().orientation(gtk::Orientation::Vertical).css_classes(["call-tag"]).build();
    tag.append(&name);
    tag.append(&status);
    let member = Member {
        key: key.to_owned(),
        tile: tile.upcast(),
        avatar,
        tag: tag.upcast(),
        tools: None,
        hue,
        kind: Kind::Picture,
        away: true,
    };
    (member, status)
}

/// The bar over a chat while the call goes on: back to it, or mute and leave
/// from there. Its buttons are the call's own, once more.
fn call_bar(
    conversation: &str,
    picture: Option<&gdk::Texture>,
    microphone: &gtk::ToggleButton,
    hang_up: &gtk::Button,
) -> (gtk::Box, gtk::Button, gtk::Label, gtk::Label) {
    let name = gtk::Label::builder()
        .label(conversation)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .xalign(0.0)
        .hexpand(true)
        .build();
    name.add_css_class("heading");
    let time = gtk::Label::new(None);
    time.add_css_class("numeric");
    let inside = gtk::Box::new(gtk::Orientation::Horizontal, px(8));
    inside.append(&pictures::tied(26, conversation, picture));
    inside.append(&name);
    inside.append(&time);
    let back = gtk::Button::builder().child(&inside).tooltip_text("Back to Call").hexpand(true).build();
    back.add_css_class("flat");
    back.update_property(&[gtk::accessible::Property::Label("Back to Call")]);
    let mute = gtk::ToggleButton::new();
    mute.add_css_class("circular");
    mute.add_css_class("flat");
    microphone.bind_property("active", &mute, "active").bidirectional().sync_create().build();
    microphone.bind_property("sensitive", &mute, "sensitive").sync_create().build();
    describe(&mute, microphone_words, mute.is_active());
    mute.connect_toggled(|button| describe(button, microphone_words, button.is_active()));
    let leave =
        gtk::Button::builder().icon_name("call-stop-symbolic").tooltip_text("Leave Call (Ctrl+Shift+H)").build();
    leave.add_css_class("circular");
    leave.add_css_class("hang-up");
    leave.connect_clicked(clone!(
        #[weak]
        hang_up,
        move |_| hang_up.emit_clicked()
    ));
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, px(6));
    bar.add_css_class("call-bar");
    look::wear(&bar, look::hue_of(conversation));
    bar.append(&back);
    bar.append(&mute);
    bar.append(&leave);
    (bar, back, name, time)
}

/// Says that these people's connections are weak.
fn whose_connection(names: &[&str]) -> Option<String> {
    match names {
        [] => None,
        [one] => Some(format!("{one}'s connection is weak")),
        [one, two] => Some(format!("{one} and {two} have a weak connection")),
        [first, others @ ..] => Some(format!("{first} and {} others have a weak connection", others.len())),
    }
}

/// Once nothing is seen of a video any more, its last picture goes.
fn forget_video(stack: &gtk::Stack, picture: &gtk::Picture) {
    if !showing_video(stack) && !stack.is_transition_running() {
        picture.set_paintable(None::<&gdk::Paintable>);
    }
}

fn showing_video(stack: &gtk::Stack) -> bool {
    stack.visible_child_name().as_deref() == Some("video")
}

/// One more sign or button next to others. Those only make room for it while
/// there's something for it to say or do.
fn beside(widget: &impl IsA<gtk::Widget>, comes: gtk::RevealerTransitionType) -> gtk::Revealer {
    widget.as_ref().set_margin_start(px(6));
    let beside = gtk::Revealer::builder().child(widget).transition_type(comes).transition_duration(150).build();
    offer(widget, false);
    beside
}

fn offer(widget: &impl IsA<gtk::Widget>, offered: bool) {
    let widget = widget.as_ref();
    if let Some(beside) = widget.parent().and_downcast::<gtk::Revealer>() {
        beside.set_reveal_child(offered);
        widget.update_state(&[gtk::accessible::State::Hidden(!offered)]);
    }
}

/// The tile's button leads out of full screen.
fn is_exit(button: &gtk::Button) -> bool {
    button.icon_name().as_deref() == Some("view-restore-symbolic")
}

/// Whose tile that is, and whether it's the screen they share.
fn whose(key: &str) -> (&str, bool) {
    key.strip_suffix("#screen").map_or((key, false), |identity| (identity, true))
}

pub fn texture(frame: Frame) -> gdk::MemoryTexture {
    let bytes = glib::Bytes::from_owned(frame.rgba);
    gdk::MemoryTexture::new(
        frame.width as i32,
        frame.height as i32,
        gdk::MemoryFormat::R8g8b8a8,
        &bytes,
        frame.width as usize * 4,
    )
}

/// Whether nobody can see this one's window: it's minimised, on another
/// workspace, or behind the lock screen.
fn out_of_sight(widget: &impl IsA<gtk::Widget>) -> bool {
    let Some(window) = widget.root().and_downcast::<gtk::Window>() else { return true };
    let state = window.surface().and_downcast::<gdk::Toplevel>().map(|surface| surface.state());
    window.is_suspended() || state.is_some_and(|state| state.contains(gdk::ToplevelState::MINIMIZED))
}

/// The shorter side of a picture that fits whole into a tile.
fn fitted_short_side(width: i32, height: i32, aspect: f64) -> i32 {
    let shown_width = f64::from(width).min(f64::from(height) * aspect);
    shown_width.min(shown_width / aspect).round() as i32
}

/// The shorter side of a picture that fills a tile, cut off where it's too long.
fn filled_short_side(width: i32, height: i32, aspect: f64) -> i32 {
    let shown_width = f64::from(width).max(f64::from(height) * aspect);
    shown_width.min(shown_width / aspect).round() as i32
}

#[cfg(test)]
mod tests {
    use super::{filled_short_side, fitted_short_side, whose_connection};

    #[test]
    fn says_whose_connection_it_is() {
        assert_eq!(whose_connection(&[]), None);
        assert_eq!(whose_connection(&["leo"]).as_deref(), Some("leo's connection is weak"));
        assert_eq!(whose_connection(&["leo", "sam"]).as_deref(), Some("leo and sam have a weak connection"));
        let three = whose_connection(&["leo", "sam", "kim"]);
        assert_eq!(three.as_deref(), Some("leo and 2 others have a weak connection"));
    }

    #[test]
    fn a_picture_that_fills_its_tile_counts_what_is_cut_off() {
        assert_eq!(filled_short_side(160, 90, 9.0 / 16.0), 160);
        assert_eq!(filled_short_side(160, 90, 16.0 / 9.0), 90);
    }

    #[test]
    fn upright_pictures_count_by_their_width() {
        // A narrow tile: a wide picture is a small strip, a tall one fills it.
        assert_eq!(fitted_short_side(360, 640, 16.0 / 9.0), 203);
        assert_eq!(fitted_short_side(360, 640, 9.0 / 16.0), 360);
        assert_eq!(fitted_short_side(1920, 1080, 16.0 / 9.0), 1080);
        assert_eq!(fitted_short_side(0, 0, 16.0 / 9.0), 0);
    }
}
