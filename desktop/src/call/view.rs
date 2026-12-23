//! The call window: a tile for each person, and the call controls.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
    time::Instant,
};

use adw::prelude::*;
use gtk::{
    gdk, gio,
    glib::{self, clone},
};

use super::{
    engine::{Connection, Frame, FrameSlot},
    volume,
};

/// Called with a tile's identity, whether it's a shared screen, and the new volume.
type VolumeChanged = Rc<RefCell<Option<Box<dyn Fn(&str, bool, f64)>>>>;

/// The tile key for the local person.
pub const ME: &str = "";

struct Tile {
    child: gtk::Overlay,
    stack: gtk::Stack,
    picture: gtk::Picture,
    muted: gtk::Image,
    /// Says so when their connection is weak or gone.
    connection: gtk::Label,
    warning: gtk::Label,
    slot: RefCell<Option<FrameSlot>>,
    /// Their camera is off for now (muted, not gone): show the avatar.
    paused: Cell<bool>,
    /// How loud they (or their screen's sound) play; not on your own tiles.
    volume: Option<gtk::MenuButton>,
    /// Puts the tile on the whole window; not on your own tiles.
    full: Option<gtk::Button>,
    name: String,
}

/// The call, shown in the main window's content side.
pub struct CallWindow {
    pub root: adw::ToolbarView,
    /// Back to the conversations, leaving the call running.
    pub chat: gtk::Button,
    title: adw::WindowTitle,
    grid: gtk::Grid,
    /// Tile keys in display order; you come last.
    order: RefCell<Vec<String>>,
    status: gtk::Label,
    pub microphone: gtk::ToggleButton,
    /// On: hearing nobody.
    pub deafen: gtk::ToggleButton,
    pub camera: gtk::ToggleButton,
    pub screen: gtk::ToggleButton,
    pub hang_up: gtk::Button,
    tiles: RefCell<HashMap<String, Tile>>,
    started: Cell<Option<Instant>>,
    encrypted: Cell<bool>,
    volume_changed: VolumeChanged,
    /// Identities whose shared screen has its own sound.
    screen_sound: RefCell<HashSet<String>>,
    /// The tile on the whole window, if any.
    full: RefCell<Option<Full>>,
}

/// A tile on the whole window, and how the window was before.
struct Full {
    key: String,
    was_full_screen: bool,
    /// Whether the conversation list was hidden already.
    was_collapsed: Option<bool>,
}

impl CallWindow {
    pub fn new(conversation_title: &str, my_name: &str, my_picture: Option<&gdk::Texture>) -> Rc<Self> {
        let title = adw::WindowTitle::new(conversation_title, "Connecting…");
        let header = adw::HeaderBar::new();
        header.set_title_widget(Some(&title));
        let chat_content = adw::ButtonContent::builder().icon_name("mail-unread-symbolic").label("Chat").build();
        let chat = gtk::Button::builder().child(&chat_content).tooltip_text("Show the Chat; the Call Goes On").build();
        header.pack_end(&chat);

        let grid = gtk::Grid::builder()
            .row_homogeneous(true)
            .column_homogeneous(true)
            .row_spacing(8)
            .column_spacing(8)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(8)
            .margin_end(8)
            .valign(gtk::Align::Fill)
            .vexpand(true)
            .build();
        let status = gtk::Label::builder().visible(false).margin_bottom(4).build();
        status.add_css_class("dim-label");
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.append(&grid);
        content.append(&status);

        let microphone = gtk::ToggleButton::builder()
            .icon_name("audio-input-microphone-symbolic")
            .tooltip_text("Mute")
            .active(true)
            .build();
        microphone.add_css_class("circular");
        microphone.add_css_class("call-control");
        let deafen = gtk::ToggleButton::builder().icon_name("audio-headphones-symbolic").tooltip_text("Deafen").build();
        deafen.update_property(&[gtk::accessible::Property::Label("Deafen")]);
        deafen.add_css_class("circular");
        deafen.add_css_class("call-control");
        let camera =
            gtk::ToggleButton::builder().icon_name("camera-disabled-symbolic").tooltip_text("Turn Camera On").build();
        camera.add_css_class("circular");
        camera.add_css_class("call-control");
        let screen =
            gtk::ToggleButton::builder().icon_name("video-display-symbolic").tooltip_text("Share Screen").build();
        screen.add_css_class("circular");
        screen.add_css_class("call-control");
        let hang_up = gtk::Button::builder().icon_name("call-stop-symbolic").tooltip_text("Leave Call").build();
        hang_up.add_css_class("circular");
        hang_up.add_css_class("destructive-action");
        hang_up.add_css_class("call-control");
        let controls = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(18)
            .halign(gtk::Align::Center)
            .margin_top(10)
            .margin_bottom(14)
            .build();
        let settings = gtk::Button::builder()
            .icon_name("pan-up-symbolic")
            .tooltip_text("Microphone Settings")
            .action_name("app.microphone")
            .valign(gtk::Align::Center)
            .build();
        settings.add_css_class("circular");
        settings.add_css_class("flat");
        let sound = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        sound.append(&microphone);
        sound.append(&settings);
        controls.append(&sound);
        controls.append(&deafen);
        controls.append(&camera);
        controls.append(&screen);
        controls.append(&hang_up);

        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(&content));
        toolbar.add_bottom_bar(&controls);
        toolbar.add_css_class("call-window");

        let view = Rc::new(Self {
            root: toolbar,
            chat,
            title,
            grid,
            order: RefCell::default(),
            status,
            microphone,
            deafen,
            camera,
            screen,
            hang_up,
            tiles: RefCell::default(),
            started: Cell::new(None),
            encrypted: Cell::new(true),
            volume_changed: VolumeChanged::default(),
            screen_sound: RefCell::default(),
            full: RefCell::default(),
        });
        let actions = gio::SimpleActionGroup::new();
        let full_screen = gio::SimpleAction::new("full-screen", Some(glib::VariantTy::STRING));
        full_screen.connect_activate(clone!(
            #[weak]
            view,
            move |_, key| {
                let key = key.and_then(|key| key.get::<String>()).unwrap_or_default();
                let showing = view.full.borrow().as_ref().is_some_and(|full| full.key == key);
                view.set_full(if showing { None } else { Some(&key) });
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
                if key == gdk::Key::Escape && view.full.borrow().is_some() {
                    view.set_full(None);
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
        ));
        view.root.add_controller(keys);
        view.add_person(ME, &format!("{my_name} (you)"), my_picture);
        view.microphone.connect_toggled(|button| {
            let on = button.is_active();
            button.set_icon_name(if on { "audio-input-microphone-symbolic" } else { "microphone-disabled-symbolic" });
            button.set_tooltip_text(Some(if on { "Mute" } else { "Unmute" }));
        });
        view.deafen.connect_toggled(|button| {
            let on = button.is_active();
            button.set_icon_name(if on { "headphones-disabled-symbolic" } else { "audio-headphones-symbolic" });
            let label = if on { "Undeafen" } else { "Deafen" };
            button.set_tooltip_text(Some(label));
            button.update_property(&[gtk::accessible::Property::Label(label)]);
        });
        view.camera.connect_toggled(|button| {
            let on = button.is_active();
            button.set_icon_name(if on { "camera-web-symbolic" } else { "camera-disabled-symbolic" });
            button.set_tooltip_text(Some(if on { "Turn Camera Off" } else { "Turn Camera On" }));
        });
        view.screen.connect_toggled(|button| {
            let on = button.is_active();
            button.set_icon_name(if on { "screen-shared-symbolic" } else { "video-display-symbolic" });
            button.set_tooltip_text(Some(if on { "Stop Sharing" } else { "Share Screen" }));
        });
        glib::timeout_add_seconds_local(
            1,
            clone!(
                #[weak]
                view,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    view.update_subtitle();
                    glib::ControlFlow::Continue
                }
            ),
        );
        view
    }

    pub fn set_status(&self, text: Option<&str>) {
        self.status.set_label(text.unwrap_or(""));
        self.status.set_visible(text.is_some());
    }

    /// The call is up: start the clock.
    pub fn connected(&self) {
        if self.started.get().is_none() {
            self.started.set(Some(Instant::now()));
        }
        self.update_subtitle();
    }

    fn update_subtitle(&self) {
        let Some(started) = self.started.get() else { return };
        let seconds = started.elapsed().as_secs();
        let clock = if seconds >= 3600 {
            format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
        } else {
            format!("{}:{:02}", seconds / 60, seconds % 60)
        };
        let lock = if self.encrypted.get() { "End-to-end encrypted" } else { "Encryption problem" };
        self.title.set_subtitle(&format!("{lock} · {clock}"));
    }

    pub fn people(&self) -> usize {
        self.tiles.borrow().keys().filter(|key| !key.is_empty() && !key.ends_with("#screen")).count()
    }

    /// A tile for someone; their picture (if any) shows while their camera's off.
    pub fn add_person(&self, key: &str, name: &str, picture: Option<&gdk::Texture>) {
        if self.tiles.borrow().contains_key(key) {
            return;
        }
        let avatar = crate::pictures::avatar(96, name.trim_end_matches(" (you)"), picture);
        avatar.set_valign(gtk::Align::Center);
        avatar.set_halign(gtk::Align::Center);
        let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Contain).can_shrink(true).build();
        if key == ME {
            // You see yourself as in a mirror; everyone else gets the camera's
            // true picture, as they'd see you in person.
            picture.add_css_class("mirrored");
        }
        let stack = gtk::Stack::new();
        stack.add_named(&avatar, Some("avatar"));
        stack.add_named(&picture, Some("video"));
        stack.set_visible_child_name("avatar");

        let label = gtk::Label::new(Some(name));
        let muted = gtk::Image::from_icon_name("microphone-disabled-symbolic");
        muted.set_visible(false);
        let name_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        name_box.add_css_class("call-name");
        name_box.set_halign(gtk::Align::Start);
        name_box.set_valign(gtk::Align::End);
        name_box.append(&muted);
        name_box.append(&label);
        let connection = gtk::Label::builder().visible(false).build();
        connection.add_css_class("call-connection");
        name_box.append(&connection);
        let warning = gtk::Label::builder()
            .label("Can't decrypt")
            .tooltip_text(
                "Their audio and video can't be decrypted. Their device may be out of date with this conversation.",
            )
            .halign(gtk::Align::End)
            .valign(gtk::Align::Start)
            .visible(false)
            .build();
        warning.add_css_class("call-warning");

        let overlay = gtk::Overlay::new();
        overlay.set_child(Some(&stack));
        overlay.add_overlay(&name_box);
        overlay.add_overlay(&warning);
        let (identity, screen) = key.strip_suffix("#screen").map_or((key, false), |identity| (identity, true));
        let volume = (identity != ME).then(|| {
            let button = self.volume_button(identity, screen);
            button.set_visible(!screen || self.screen_sound.borrow().contains(identity));
            overlay.add_overlay(&button);
            button
        });
        // Someone's camera or screen can have the whole window.
        let full = (identity != ME).then(|| {
            let button = gtk::Button::builder()
                .icon_name("view-fullscreen-symbolic")
                .tooltip_text("Full Screen")
                .action_name("call.full-screen")
                .action_target(&key.to_variant())
                .halign(gtk::Align::End)
                .valign(gtk::Align::End)
                .margin_end(8)
                .margin_bottom(8)
                .build();
            button.add_css_class("circular");
            button.add_css_class("osd");
            button.update_property(&[gtk::accessible::Property::Label(&format!("Full Screen for {name}"))]);
            overlay.add_overlay(&button);
            // Only with a picture to fill the screen (or to get back out).
            button.set_visible(false);
            stack.connect_visible_child_name_notify(clone!(
                #[weak]
                button,
                move |stack| button.set_visible(showing_video(stack) || is_exit(&button))
            ));
            button
        });
        overlay.add_css_class("call-tile");
        overlay.set_overflow(gtk::Overflow::Hidden);
        overlay.set_size_request(240, 160);
        overlay.set_hexpand(true);
        overlay.set_vexpand(true);
        // You go last; others in the order they joined.
        {
            let mut order = self.order.borrow_mut();
            let position =
                if key == ME { order.len() } else { order.iter().position(|k| k == ME).unwrap_or(order.len()) };
            order.insert(position, key.to_owned());
        }
        self.tiles.borrow_mut().insert(
            key.to_owned(),
            Tile {
                child: overlay,
                stack,
                picture,
                muted,
                connection,
                warning,
                slot: RefCell::default(),
                paused: Cell::new(false),
                volume,
                full,
                name: name.to_owned(),
            },
        );
        self.relayout();
    }

    /// Call `changed` when someone's volume is changed on their tile.
    pub fn connect_volume(&self, changed: impl Fn(&str, bool, f64) + 'static) {
        *self.volume_changed.borrow_mut() = Some(Box::new(changed));
    }

    /// The button on someone's tile for how loud their voice plays, or on
    /// their screen's tile for its sound.
    fn volume_button(&self, identity: &str, screen: bool) -> gtk::MenuButton {
        let title = if screen { "Stream Volume" } else { "Volume" };
        let level = volume::get(identity, screen);
        let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, volume::LOUDEST * 100.0, 5.0);
        scale.set_value(level * 100.0);
        scale.set_draw_value(true);
        scale.set_value_pos(gtk::PositionType::Right);
        scale.set_format_value_func(|_, value| format!("{value:.0}%"));
        scale.add_mark(volume::NORMAL * 100.0, gtk::PositionType::Bottom, None);
        scale.set_size_request(220, -1);
        scale.update_property(&[gtk::accessible::Property::Label(title)]);
        let reset = gtk::Button::with_label("Reset");
        reset.add_css_class("flat");
        let heading = gtk::Label::builder().label(title).halign(gtk::Align::Start).hexpand(true).build();
        heading.add_css_class("heading");
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        top.append(&heading);
        top.append(&reset);
        let content = gtk::Box::new(gtk::Orientation::Vertical, 6);
        content.append(&top);
        content.append(&scale);
        let popover = gtk::Popover::builder().child(&content).build();
        let button = gtk::MenuButton::builder()
            .icon_name(volume_icon(level))
            .tooltip_text(title)
            .popover(&popover)
            .halign(gtk::Align::Start)
            .valign(gtk::Align::Start)
            .margin_start(6)
            .margin_top(6)
            .build();
        button.add_css_class("call-volume");
        reset.connect_clicked(clone!(
            #[weak]
            scale,
            move |_| scale.set_value(volume::NORMAL * 100.0)
        ));
        let changed = self.volume_changed.clone();
        let identity = identity.to_owned();
        scale.connect_value_changed(clone!(
            #[weak]
            button,
            move |scale| {
                let level = scale.value() / 100.0;
                button.set_icon_name(volume_icon(level));
                if let Some(changed) = changed.borrow().as_ref() {
                    changed(&identity, screen, level);
                }
            }
        ));
        button
    }

    /// Lay the tiles out in a near-square grid that fills the window.
    fn relayout(&self) {
        while let Some(child) = self.grid.first_child() {
            self.grid.remove(&child);
        }
        let order = self.order.borrow();
        let tiles = self.tiles.borrow();
        if let Some(tile) = self.full.borrow().as_ref().and_then(|full| tiles.get(&full.key)) {
            self.grid.attach(&tile.child, 0, 0, 1, 1);
            return;
        }
        let count = order.len().max(1);
        let columns = (count as f64).sqrt().ceil() as usize;
        for (index, key) in order.iter().enumerate() {
            if let Some(tile) = tiles.get(key) {
                self.grid.attach(&tile.child, (index % columns) as i32, (index / columns) as i32, 1, 1);
            }
        }
    }

    /// Put `key`'s tile on the whole window (full screen), or with `None`
    /// go back to everyone's.
    fn set_full(&self, key: Option<&str>) {
        let window = self.root.root().and_downcast::<gtk::Window>();
        // The conversation list beside the call goes too.
        let split =
            self.root.ancestor(adw::NavigationSplitView::static_type()).and_downcast::<adw::NavigationSplitView>();
        let before = self.full.borrow_mut().take();
        let (was_full_screen, was_collapsed) = match &before {
            Some(full) => (full.was_full_screen, full.was_collapsed),
            None => (
                window.as_ref().is_some_and(|window| window.is_fullscreen()),
                split.as_ref().map(|split| split.is_collapsed()),
            ),
        };
        if let Some(key) = key.filter(|key| self.tiles.borrow().contains_key(*key)) {
            *self.full.borrow_mut() = Some(Full { key: key.to_owned(), was_full_screen, was_collapsed });
        }
        let full = self.full.borrow().as_ref().map(|full| full.key.clone());
        for (key, tile) in self.tiles.borrow().iter() {
            if let Some(button) = &tile.full {
                let this = full.as_deref() == Some(key.as_str());
                button.set_icon_name(if this { "view-restore-symbolic" } else { "view-fullscreen-symbolic" });
                button.set_tooltip_text(Some(if this { "Exit Full Screen" } else { "Full Screen" }));
                let label = if this { "Exit Full Screen".to_owned() } else { format!("Full Screen for {}", tile.name) };
                button.update_property(&[gtk::accessible::Property::Label(&label)]);
                button.set_visible(this || showing_video(&tile.stack));
            }
        }
        self.root.set_reveal_top_bars(full.is_none());
        self.root.set_reveal_bottom_bars(full.is_none());
        if full.is_some() {
            self.root.add_css_class("call-full");
        } else {
            self.root.remove_css_class("call-full");
        }
        if let Some(split) = split {
            match (full.is_some(), was_collapsed) {
                (true, _) => {
                    split.set_collapsed(true);
                    split.set_show_content(true);
                }
                (false, Some(collapsed)) => split.set_collapsed(collapsed),
                (false, None) => {}
            }
        }
        if let Some(window) = window
            && !was_full_screen
        {
            if full.is_some() {
                window.fullscreen();
            } else {
                window.unfullscreen();
            }
        }
        self.relayout();
    }

    fn remove_tile(&self, key: &str) {
        if self.full.borrow().as_ref().is_some_and(|full| full.key == key) {
            self.set_full(None);
        }
        if self.tiles.borrow_mut().remove(key).is_some() {
            self.order.borrow_mut().retain(|k| k != key);
            self.relayout();
        }
    }

    pub fn remove_person(&self, key: &str) {
        self.screen_sound.borrow_mut().remove(key);
        self.remove_tile(key);
        self.remove_tile(&format!("{key}#screen"));
    }

    /// Someone's shared screen has its own sound (or no longer has): its
    /// tile's volume button shows only then.
    pub fn set_screen_sound(&self, identity: &str, present: bool) {
        if present {
            self.screen_sound.borrow_mut().insert(identity.to_owned());
        } else {
            self.screen_sound.borrow_mut().remove(identity);
        }
        if let Some(button) =
            self.tiles.borrow().get(&format!("{identity}#screen")).and_then(|tile| tile.volume.as_ref())
        {
            button.set_visible(present);
        }
    }

    pub fn set_muted(&self, key: &str, muted: bool) {
        if let Some(tile) = self.tiles.borrow().get(key) {
            tile.muted.set_visible(muted);
        }
    }

    pub fn set_connection(&self, key: &str, connection: Connection) {
        if let Some(tile) = self.tiles.borrow().get(key) {
            let text = match connection {
                Connection::Fine => "",
                Connection::Weak => "Weak connection",
                Connection::Lost => "Connection lost",
            };
            tile.connection.set_label(text);
            tile.connection.set_visible(!text.is_empty());
        }
    }

    /// Everyone else in the call, as shown.
    pub fn identities(&self) -> Vec<String> {
        self.tiles.borrow().keys().filter(|key| !key.is_empty() && !key.ends_with("#screen")).cloned().collect()
    }

    /// Every video ended at once: the call is joined afresh.
    pub fn videos_stopped(&self) {
        let keys: Vec<String> = self.tiles.borrow().keys().cloned().collect();
        for key in keys {
            match key.strip_suffix("#screen") {
                Some(identity) => self.video_stopped(identity, true),
                None => self.video_stopped(&key, false),
            }
        }
    }

    /// The shorter side of someone's picture as shown on the display, in the
    /// display's own pixels; 0 when it isn't visible. Phones held upright
    /// send tall pictures, so go by the picture's real shape.
    pub fn shown_size(&self, identity: &str) -> i32 {
        let tiles = self.tiles.borrow();
        let Some(tile) = tiles.get(identity).filter(|tile| tile.child.is_mapped()) else { return 0 };
        let (width, height) = (tile.child.width(), tile.child.height());
        let aspect = tile.picture.paintable().map(|picture| picture.intrinsic_aspect_ratio());
        // Until the first one is here it could be any shape: rather too big.
        let size = match aspect.filter(|aspect| *aspect > 0.0) {
            Some(aspect) => fitted_short_side(width, height, aspect),
            None => width.min(height),
        };
        size * tile.child.scale_factor()
    }

    pub fn set_speaking(&self, keys: &[String]) {
        for (key, tile) in self.tiles.borrow().iter() {
            let speaking = keys.iter().any(|speaker| speaker == key);
            if speaking {
                tile.child.add_css_class("speaking");
            } else {
                tile.child.remove_css_class("speaking");
            }
        }
    }

    pub fn set_encryption(&self, key: &str, ok: bool) {
        if let Some(tile) = self.tiles.borrow().get(key) {
            tile.warning.set_visible(!ok);
        }
        let all_ok = self.tiles.borrow().values().all(|tile| !tile.warning.is_visible());
        self.encrypted.set(all_ok);
        self.update_subtitle();
    }

    /// A video started: a screen gets its own tile, a camera replaces the avatar.
    pub fn video_started(&self, key: &str, name: &str, screen: bool, slot: FrameSlot) {
        let tile_key = if screen { format!("{key}#screen") } else { key.to_owned() };
        if screen {
            let label = if key == ME { "Your screen".to_owned() } else { format!("{name}'s screen") };
            self.add_person(&tile_key, &label, None);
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
        if tile.paused.get() {
            return;
        }
        tile.picture.set_paintable(Some(&texture(frame)));
        tile.stack.set_visible_child_name("video");
    }

    /// Their camera went off (or came back) without the video going away:
    /// show the avatar instead of the last frame, until frames come again.
    pub fn video_paused(&self, key: &str, screen: bool, paused: bool) {
        let tile_key = if screen { format!("{key}#screen") } else { key.to_owned() };
        let tiles = self.tiles.borrow();
        let Some(tile) = tiles.get(&tile_key) else { return };
        tile.paused.set(paused);
        if paused {
            tile.picture.set_paintable(None::<&gdk::Paintable>);
            tile.stack.set_visible_child_name("avatar");
        }
    }

    pub fn video_stopped(&self, key: &str, screen: bool) {
        if screen {
            self.remove_tile(&format!("{key}#screen"));
            return;
        }
        if let Some(tile) = self.tiles.borrow().get(key) {
            tile.slot.borrow_mut().take();
            tile.picture.set_paintable(None::<&gdk::Paintable>);
            tile.stack.set_visible_child_name("avatar");
        }
    }
}

fn showing_video(stack: &gtk::Stack) -> bool {
    stack.visible_child_name().as_deref() == Some("video")
}

/// The tile's button leads out of full screen.
fn is_exit(button: &gtk::Button) -> bool {
    button.icon_name().as_deref() == Some("view-restore-symbolic")
}

fn volume_icon(level: f64) -> &'static str {
    match level {
        level if level <= 0.0 => "audio-volume-muted-symbolic",
        level if level < 0.5 => "audio-volume-low-symbolic",
        level if level <= volume::NORMAL => "audio-volume-medium-symbolic",
        _ => "audio-volume-high-symbolic",
    }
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

/// The shorter side of a picture that fits whole into a tile.
fn fitted_short_side(width: i32, height: i32, aspect: f64) -> i32 {
    let shown_width = f64::from(width).min(f64::from(height) * aspect);
    shown_width.min(shown_width / aspect).round() as i32
}

#[cfg(test)]
mod tests {
    use super::fitted_short_side;

    #[test]
    fn upright_pictures_count_by_their_width() {
        // A narrow tile: a wide picture is a small strip, a tall one fills it.
        assert_eq!(fitted_short_side(360, 640, 16.0 / 9.0), 203);
        assert_eq!(fitted_short_side(360, 640, 9.0 / 16.0), 360);
        assert_eq!(fitted_short_side(1920, 1080, 16.0 / 9.0), 1080);
        assert_eq!(fitted_short_side(0, 0, 16.0 / 9.0), 0);
    }
}
