//! The call window: a tile for each person, and the call controls.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::Instant,
};

use adw::prelude::*;
use gtk::{
    gdk,
    glib::{self, clone},
};

use super::engine::{Frame, FrameSlot};

/// The tile key for the local person.
pub const ME: &str = "";

struct Tile {
    child: gtk::Overlay,
    stack: gtk::Stack,
    picture: gtk::Picture,
    muted: gtk::Image,
    warning: gtk::Label,
    slot: RefCell<Option<FrameSlot>>,
    /// Their camera is off for now (muted, not gone): show the avatar.
    paused: Cell<bool>,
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
    pub camera: gtk::ToggleButton,
    pub screen: gtk::ToggleButton,
    pub hang_up: gtk::Button,
    tiles: RefCell<HashMap<String, Tile>>,
    started: Cell<Option<Instant>>,
    encrypted: Cell<bool>,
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
        controls.append(&microphone);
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
            camera,
            screen,
            hang_up,
            tiles: RefCell::default(),
            started: Cell::new(None),
            encrypted: Cell::new(true),
        });
        view.add_person(ME, &format!("{my_name} (you)"), my_picture);
        view.microphone.connect_toggled(|button| {
            let on = button.is_active();
            button.set_icon_name(if on { "audio-input-microphone-symbolic" } else { "microphone-disabled-symbolic" });
            button.set_tooltip_text(Some(if on { "Mute" } else { "Unmute" }));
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
            Tile { child: overlay, stack, picture, muted, warning, slot: RefCell::default(), paused: Cell::new(false) },
        );
        self.relayout();
    }

    /// Lay the tiles out in a near-square grid that fills the window.
    fn relayout(&self) {
        while let Some(child) = self.grid.first_child() {
            self.grid.remove(&child);
        }
        let order = self.order.borrow();
        let tiles = self.tiles.borrow();
        let count = order.len().max(1);
        let columns = (count as f64).sqrt().ceil() as usize;
        for (index, key) in order.iter().enumerate() {
            if let Some(tile) = tiles.get(key) {
                self.grid.attach(&tile.child, (index % columns) as i32, (index / columns) as i32, 1, 1);
            }
        }
    }

    fn remove_tile(&self, key: &str) {
        if self.tiles.borrow_mut().remove(key).is_some() {
            self.order.borrow_mut().retain(|k| k != key);
            self.relayout();
        }
    }

    pub fn remove_person(&self, key: &str) {
        self.remove_tile(key);
        self.remove_tile(&format!("{key}#screen"));
    }

    pub fn set_muted(&self, key: &str, muted: bool) {
        if let Some(tile) = self.tiles.borrow().get(key) {
            tile.muted.set_visible(muted);
        }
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

fn texture(frame: Frame) -> gdk::MemoryTexture {
    let bytes = glib::Bytes::from_owned(frame.rgba);
    gdk::MemoryTexture::new(
        frame.width as i32,
        frame.height as i32,
        gdk::MemoryFormat::R8g8b8a8,
        &bytes,
        frame.width as usize * 4,
    )
}
