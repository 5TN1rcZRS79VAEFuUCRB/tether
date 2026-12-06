//! One open conversation: its messages and the composer.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use adw::prelude::*;
use gtk::{
    gdk, gio,
    glib::{self, clone},
};
use tether_core::{Attachment, Conversation, ConversationKind, ConversationState, Message, MessageBody, MessageStatus};

use crate::{dialogs, pictures, rt, ui::Ui, voice};

/// Images up to this size are shown inline.
const INLINE_IMAGE_LIMIT: u64 = 20 * 1024 * 1024;

pub struct ConversationView {
    pub id: String,
    ui: Weak<Ui>,
    root: adw::ToolbarView,
    title: adw::WindowTitle,
    menu: gtk::MenuButton,
    call: gtk::Button,
    video_call: gtk::Button,
    request: adw::Banner,
    warning: adw::Banner,
    left: adw::Banner,
    messages: gtk::Box,
    scroller: gtk::ScrolledWindow,
    composer: gtk::Box,
    input: gtk::TextView,
    stick_to_bottom: Cell<bool>,
    /// The adjustment's height and page as last laid out.
    laid_out: Cell<(f64, f64)>,
    /// Gliding to the newest message, or the conversation just opened and
    /// jumps there instead.
    gliding: Cell<bool>,
    opened_at: Instant,
    /// The app is moving the scrollbar, not the person.
    placing: Cell<bool>,
    /// What's drawn, in order. Only what changed is drawn again.
    rows: RefCell<Vec<Row>>,
    typing: gtk::Label,
    reply_bar: gtk::Revealer,
    reply_label: gtk::Label,
    /// The message the next one answers.
    replying_to: RefCell<Option<String>>,
    attach: gtk::Button,
    frame: gtk::Box,
    mic: gtk::Button,
    recording: gtk::Box,
    record_label: gtk::Label,
    recorder: RefCell<Option<voice::Recorder>>,
    playing: RefCell<Option<Rc<Playing>>>,
    /// The bubble of each message on screen, to jump to from a reply.
    bubbles: RefCell<HashMap<String, gtk::Box>>,
}

/// A message on screen, and what it was drawn from.
struct Row {
    shown: Shown,
    widget: gtk::Widget,
}

#[derive(PartialEq)]
struct Shown {
    message: Message,
    /// When it was sent, as shown: yesterday's reads differently from today's.
    time: String,
    heading: bool,
    /// What's under it: edited, not sent yet, seen.
    notes: String,
    picture: Option<gdk::Texture>,
}

/// The voice message being played.
struct Playing {
    blob_id: String,
    player: voice::Player,
    paused: Cell<bool>,
    /// The bubble's controls; replaced when the messages are redrawn.
    button: RefCell<gtk::Button>,
    label: RefCell<gtk::Label>,
    total: String,
}

impl ConversationView {
    pub fn new(ui: &Rc<Ui>, id: &str) -> tether_core::Result<Rc<Self>> {
        let conversation = ui.client.conversation(id)?;
        let title = adw::WindowTitle::new(&conversation.title, "");
        let menu = gtk::MenuButton::builder().icon_name("view-more-symbolic").tooltip_text("Conversation Menu").build();
        let header = adw::HeaderBar::new();
        header.set_title_widget(Some(&title));
        header.pack_end(&menu);
        let call = gtk::Button::builder().icon_name("call-start-symbolic").tooltip_text("Call").build();
        header.pack_end(&call);
        let video_call = gtk::Button::builder().icon_name("camera-web-symbolic").tooltip_text("Video Call").build();
        header.pack_end(&video_call);

        let request = adw::Banner::builder().button_label("Accept").build();
        let warning = adw::Banner::new("");
        let left = adw::Banner::new("You're no longer in this conversation.");

        let messages = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .margin_top(4)
            .margin_bottom(12)
            .valign(gtk::Align::End)
            .build();
        let clamp = adw::Clamp::builder().maximum_size(1000).tightening_threshold(600).child(&messages).build();
        let scroller = gtk::ScrolledWindow::builder()
            .child(&clamp)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();

        let input = gtk::TextView::builder()
            .wrap_mode(gtk::WrapMode::WordChar)
            .accepts_tab(false)
            .hexpand(true)
            .top_margin(2)
            .bottom_margin(2)
            .build();
        input.update_property(&[gtk::accessible::Property::Label("Message")]);
        let frame = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        frame.add_css_class("composer-frame");
        frame.set_hexpand(true);
        frame.append(&input);
        let emoji = gtk::Button::builder()
            .icon_name("face-smile-symbolic")
            .tooltip_text("Insert an Emoji")
            .valign(gtk::Align::End)
            .build();
        emoji.add_css_class("circular");
        emoji.add_css_class("flat");
        emoji.add_css_class("composer-emoji");
        // GTK's own emoji chooser, which types into the message at the cursor.
        emoji.connect_clicked(clone!(
            #[weak]
            input,
            move |_| {
                input.grab_focus();
                input.emit_insert_emoji();
            }
        ));
        frame.append(&emoji);
        let attach = gtk::Button::builder()
            .icon_name("mail-attachment-symbolic")
            .tooltip_text("Send a File")
            .valign(gtk::Align::End)
            .build();
        attach.add_css_class("circular");
        attach.add_css_class("flat");
        let mic = gtk::Button::builder()
            .icon_name("audio-input-microphone-symbolic")
            .tooltip_text("Record a Voice Message")
            .valign(gtk::Align::End)
            .build();
        mic.add_css_class("circular");
        mic.add_css_class("flat");
        let cancel_recording =
            gtk::Button::builder().icon_name("user-trash-symbolic").tooltip_text("Throw Away the Recording").build();
        cancel_recording.add_css_class("circular");
        cancel_recording.add_css_class("flat");
        let dot = gtk::Label::new(Some("●"));
        dot.add_css_class("recording-dot");
        let record_label = gtk::Label::builder().label("Recording 0:00").xalign(0.0).hexpand(true).build();
        let recording = gtk::Box::builder().spacing(8).hexpand(true).visible(false).build();
        recording.append(&cancel_recording);
        recording.append(&dot);
        recording.append(&record_label);
        let send =
            gtk::Button::builder().icon_name("mail-send-symbolic").tooltip_text("Send").valign(gtk::Align::End).build();
        send.add_css_class("circular");
        send.add_css_class("suggested-action");
        let composer = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(6)
            .margin_top(6)
            .margin_bottom(8)
            .margin_start(8)
            .margin_end(8)
            .build();
        composer.append(&attach);
        composer.append(&frame);
        composer.append(&recording);
        composer.append(&mic);
        composer.append(&send);

        let typing = gtk::Label::builder().xalign(0.0).margin_start(20).margin_top(4).visible(false).build();
        typing.add_css_class("typing");
        typing.add_css_class("dim-label");
        let reply_label =
            gtk::Label::builder().xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build();
        let cancel_reply =
            gtk::Button::builder().icon_name("window-close-symbolic").tooltip_text("Cancel Reply").build();
        cancel_reply.add_css_class("flat");
        cancel_reply.add_css_class("circular");
        let reply_line = gtk::Box::builder().spacing(6).margin_start(16).margin_end(8).margin_top(6).build();
        reply_line.add_css_class("replying");
        reply_line.append(&reply_label);
        reply_line.append(&cancel_reply);
        let reply_bar = gtk::Revealer::builder().child(&reply_line).build();
        let bottom = gtk::Box::new(gtk::Orientation::Vertical, 0);
        bottom.append(&typing);
        bottom.append(&reply_bar);
        bottom.append(&composer);
        let composer_clamp = adw::Clamp::builder().maximum_size(860).child(&bottom).build();

        let root = adw::ToolbarView::new();
        root.add_top_bar(&header);
        root.add_top_bar(&request);
        root.add_top_bar(&warning);
        root.add_top_bar(&left);
        root.set_content(Some(&scroller));
        root.add_bottom_bar(&composer_clamp);

        let view = Rc::new(Self {
            id: id.to_owned(),
            ui: Rc::downgrade(ui),
            root,
            title,
            menu,
            call,
            video_call,
            request,
            warning,
            left,
            messages,
            scroller,
            composer,
            input,
            stick_to_bottom: Cell::new(true),
            laid_out: Cell::new((0.0, 0.0)),
            gliding: Cell::new(false),
            opened_at: Instant::now(),
            placing: Cell::new(false),
            rows: RefCell::default(),
            typing,
            reply_bar,
            reply_label,
            replying_to: RefCell::default(),
            attach: attach.clone(),
            frame,
            mic,
            recording,
            record_label,
            recorder: RefCell::default(),
            playing: RefCell::default(),
            bubbles: RefCell::default(),
        });
        view.mic.connect_clicked(clone!(
            #[weak]
            view,
            move |_| view.start_recording()
        ));
        cancel_recording.connect_clicked(clone!(
            #[weak]
            view,
            move |_| drop(view.stop_recording())
        ));
        cancel_reply.connect_clicked(clone!(
            #[weak]
            view,
            move |_| view.set_reply(None)
        ));
        // Tell the others while there's text in the box.
        view.input.buffer().connect_changed(clone!(
            #[weak]
            view,
            move |buffer| {
                let Some(ui) = view.ui.upgrade() else { return };
                let typing = buffer.char_count() > 0;
                let (client, id) = (ui.client.clone(), view.id.clone());
                rt::runtime().spawn(async move {
                    let _ = client.set_typing(&id, typing).await;
                });
            }
        ));

        // Stay at the newest message unless the user scrolled up.
        let adjustment = view.scroller.vadjustment();
        adjustment.connect_value_changed(clone!(
            #[weak]
            view,
            move |adjustment| {
                // Not when it moved because the messages or the window changed size.
                let same = view.laid_out.get() == (adjustment.upper(), adjustment.page_size());
                if same && !view.placing.get() {
                    let bottom = adjustment.upper() - adjustment.page_size();
                    view.stick_to_bottom.set(adjustment.value() >= bottom - 24.0);
                }
            }
        ));
        adjustment.connect_changed(clone!(
            #[weak]
            view,
            move |adjustment| {
                view.laid_out.set((adjustment.upper(), adjustment.page_size()));
                view.follow();
            }
        ));

        // Capture phase: the text view would otherwise take Enter as a newline first.
        let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        keys.connect_key_pressed(clone!(
            #[weak]
            view,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, state| {
                let enter = matches!(key, gdk::Key::Return | gdk::Key::KP_Enter);
                if enter && !state.contains(gdk::ModifierType::SHIFT_MASK) {
                    view.send_text();
                    return glib::Propagation::Stop;
                }
                if key == gdk::Key::Escape && view.replying_to.borrow().is_some() {
                    view.set_reply(None);
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
        ));
        view.input.add_controller(keys);
        send.connect_clicked(clone!(
            #[weak]
            view,
            move |_| view.send_text()
        ));
        attach.connect_clicked(clone!(
            #[weak]
            view,
            move |_| {
                glib::spawn_future_local(async move { view.send_file().await });
            }
        ));
        view.request.connect_button_clicked(clone!(
            #[weak]
            view,
            move |_| {
                if let Some(ui) = view.ui.upgrade() {
                    match ui.client.accept_request(&view.id) {
                        Ok(()) => {
                            ui.read(&view.id);
                            view.refresh_header();
                            view.focus_composer();
                        }
                        Err(error) => ui.toast(&error.to_string()),
                    }
                }
            }
        ));
        view.call.connect_clicked(clone!(
            #[weak]
            view,
            move |_| {
                if let Some(ui) = view.ui.upgrade() {
                    ui.calls.start(&view.id, false);
                }
            }
        ));
        view.video_call.connect_clicked(clone!(
            #[weak]
            view,
            move |_| {
                if let Some(ui) = view.ui.upgrade() {
                    ui.calls.start(&view.id, true);
                }
            }
        ));
        view.add_actions(&conversation);
        view.refresh_header();
        view.reload();
        view.refresh_typing();
        Ok(view)
    }

    fn start_recording(self: &Rc<Self>) {
        let Some(ui) = self.ui.upgrade() else { return };
        let recorder = match voice::Recorder::start() {
            Ok(recorder) => recorder,
            Err(error) => return ui.toast(&format!("Couldn't record: {error}")),
        };
        *self.recorder.borrow_mut() = Some(recorder);
        self.show_recording(true);
        self.record_label.set_label("Recording 0:00");
        glib::timeout_add_local(
            Duration::from_millis(250),
            clone!(
                #[weak(rename_to = view)]
                self,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    let Some(recorder) = view.recorder.borrow().as_ref().map(|recorder| recorder.elapsed()) else {
                        return glib::ControlFlow::Break;
                    };
                    view.record_label
                        .set_label(&format!("Recording {}", tether_core::format_duration(recorder.as_millis() as u64)));
                    glib::ControlFlow::Continue
                }
            ),
        );
    }

    /// Stop recording and throw it away (or hand it back).
    fn stop_recording(&self) -> Option<voice::Recorder> {
        self.show_recording(false);
        self.recorder.borrow_mut().take()
    }

    fn show_recording(&self, recording: bool) {
        self.attach.set_visible(!recording);
        self.frame.set_visible(!recording);
        self.mic.set_visible(!recording);
        self.recording.set_visible(recording);
    }

    fn send_recording(self: &Rc<Self>, recorder: voice::Recorder) {
        let Some(ui) = self.ui.upgrade() else { return };
        if recorder.elapsed() < voice::SHORTEST {
            return ui.toast("Too short to send.");
        }
        self.stick_to_bottom.set(true);
        let (client, id) = (ui.client.clone(), self.id.clone());
        glib::spawn_future_local(async move {
            let result = rt::run(async move {
                let (bytes, duration) = tokio::task::spawn_blocking(move || recorder.finish())
                    .await
                    .map_err(|error| tether_core::Error::Invalid(error.to_string()))?
                    .map_err(|error| tether_core::Error::Invalid(error.to_string()))?;
                client.send_voice(&id, &bytes, "audio/ogg", duration.as_millis() as u64).await
            })
            .await;
            if let Err(error) = result {
                ui.toast(&format!("Not sent: {error}"));
            }
        });
    }

    /// A voice message: play/pause, and where it's at.
    fn voice_widget(self: &Rc<Self>, ui: &Rc<Ui>, attachment: &Attachment) -> gtk::Widget {
        let total = attachment.duration_ms.map(tether_core::format_duration).unwrap_or_default();
        let button = gtk::Button::builder().icon_name("media-playback-start-symbolic").tooltip_text("Play").build();
        button.add_css_class("circular");
        let label = gtk::Label::builder().label(format!("🎤 {total}")).xalign(0.0).build();
        label.add_css_class("numeric");
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        line.append(&button);
        line.append(&label);
        // Redrawn while playing: take over the new controls.
        if let Some(playing) = self.playing.borrow().as_ref().filter(|playing| playing.blob_id == attachment.blob_id) {
            *playing.button.borrow_mut() = button.clone();
            *playing.label.borrow_mut() = label.clone();
            if !playing.paused.get() {
                button.set_icon_name("media-playback-pause-symbolic");
            }
        }
        let attachment = attachment.clone();
        button.connect_clicked(clone!(
            #[weak(rename_to = view)]
            self,
            #[weak]
            ui,
            #[weak]
            label,
            move |button| {
                let current = view.playing.borrow().clone();
                if let Some(playing) = current.filter(|playing| playing.blob_id == attachment.blob_id) {
                    if playing.paused.replace(!playing.paused.get()) {
                        playing.player.play();
                        button.set_icon_name("media-playback-pause-symbolic");
                    } else {
                        playing.player.pause();
                        button.set_icon_name("media-playback-start-symbolic");
                    }
                    return;
                }
                view.stop_playing();
                let (attachment, button, total) = (
                    attachment.clone(),
                    button.clone(),
                    attachment.duration_ms.map(tether_core::format_duration).unwrap_or_default(),
                );
                glib::spawn_future_local(clone!(
                    #[weak]
                    view,
                    #[weak]
                    ui,
                    #[weak]
                    label,
                    async move {
                        let Some(bytes) = fetch(&ui, &attachment).await else { return };
                        let ended = Rc::downgrade(&view);
                        let player = match voice::Player::new(bytes, move || {
                            if let Some(view) = ended.upgrade() {
                                view.stop_playing();
                            }
                        }) {
                            Ok(player) => player,
                            Err(error) => return ui.toast(&format!("Couldn't play it: {error}")),
                        };
                        player.play();
                        button.set_icon_name("media-playback-pause-symbolic");
                        let playing = Rc::new(Playing {
                            blob_id: attachment.blob_id.clone(),
                            player,
                            paused: Cell::new(false),
                            button: RefCell::new(button),
                            label: RefCell::new(label),
                            total,
                        });
                        *view.playing.borrow_mut() = Some(playing.clone());
                        let weak = Rc::downgrade(&playing);
                        glib::timeout_add_local(Duration::from_millis(250), move || {
                            let Some(playing) = weak.upgrade() else { return glib::ControlFlow::Break };
                            let at = tether_core::format_duration(playing.player.position().as_millis() as u64);
                            playing.label.borrow().set_label(&format!("🎤 {at} / {}", playing.total));
                            glib::ControlFlow::Continue
                        });
                    }
                ));
            }
        ));
        line.upcast()
    }

    /// Stop the voice message that's playing, if any.
    fn stop_playing(&self) {
        if let Some(playing) = self.playing.borrow_mut().take() {
            playing.player.rewind();
            playing.button.borrow().set_icon_name("media-playback-start-symbolic");
            playing.label.borrow().set_label(&format!("🎤 {}", playing.total));
        }
    }

    /// Show who's typing, under the messages.
    pub fn refresh_typing(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let names = ui.client.typing(&self.id);
        let text = match names.as_slice() {
            [] => String::new(),
            [one] => format!("{one} is typing…"),
            [one, two] => format!("{one} and {two} are typing…"),
            _ => "Several people are typing…".into(),
        };
        self.typing.set_label(&text);
        self.typing.set_visible(!names.is_empty());
    }

    /// Answer `message` with the next one, or stop (`None`).
    fn set_reply(&self, message: Option<&Message>) {
        match message {
            Some(message) => {
                let who = if message.outgoing { "yourself".to_owned() } else { message.sender_username.clone() };
                self.reply_label.set_markup(&format!(
                    "Replying to <b>{}</b>: {}",
                    glib::markup_escape_text(&who),
                    glib::markup_escape_text(&message.body.preview())
                ));
                *self.replying_to.borrow_mut() = Some(message.id.clone());
                self.reply_bar.set_reveal_child(true);
                self.input.grab_focus();
            }
            None => {
                self.replying_to.borrow_mut().take();
                self.reply_bar.set_reveal_child(false);
            }
        }
    }

    pub fn root(&self) -> &adw::ToolbarView {
        &self.root
    }

    pub fn title(&self) -> String {
        self.title.title().to_string()
    }

    pub fn focus_composer(&self) {
        self.input.grab_focus();
    }

    fn conversation(&self) -> Option<Conversation> {
        self.ui.upgrade()?.client.conversation(&self.id).ok()
    }

    pub fn refresh_header(&self) {
        let Some(conversation) = self.conversation() else {
            return;
        };
        self.title.set_title(&conversation.title);
        let subtitle = match conversation.kind {
            ConversationKind::Group => format!("{} people", conversation.members.len() + 1),
            _ if conversation.members.iter().all(|member| member.verified) && !conversation.members.is_empty() => {
                "Safety number verified".into()
            }
            _ => String::new(),
        };
        self.title.set_subtitle(&subtitle);
        let names: Vec<&str> = conversation.members.iter().map(|member| member.username.as_str()).collect();
        self.request.set_title(&format!(
            "{} {} in your contacts. Accept to reply, or block from the menu.",
            names.join(", "),
            if names.len() == 1 { "isn't" } else { "aren't" }
        ));
        self.request.set_revealed(conversation.state == ConversationState::Request);
        self.warning.set_title(conversation.warning.as_deref().unwrap_or(""));
        self.warning.set_revealed(conversation.warning.is_some());
        self.left.set_revealed(conversation.state == ConversationState::Left);
        // Replying waits for Accept; leaving ends it.
        self.composer.set_sensitive(conversation.state == ConversationState::Active);
        let has_picture = self.ui.upgrade().and_then(|ui| ui.picture(&self.id)).is_some();
        self.menu.set_menu_model(Some(&menu_for(&conversation, has_picture)));
        self.call.set_sensitive(conversation.state == ConversationState::Active);
        self.video_call.set_sensitive(conversation.state == ConversationState::Active);
    }

    /// Glide to the newest message, unless the person scrolled up. Moving
    /// waits for the next frame: during layout it would be lost.
    fn follow(self: &Rc<Self>) {
        if !self.stick_to_bottom.get() || self.gliding.replace(true) {
            return;
        }
        let view = Rc::downgrade(self);
        self.scroller.add_tick_callback(move |scroller, _| {
            let Some(view) = view.upgrade() else { return glib::ControlFlow::Break };
            let adjustment = scroller.vadjustment();
            let bottom = adjustment.upper() - adjustment.page_size();
            let left = bottom - adjustment.value();
            if !view.stick_to_bottom.get() || left.abs() < 0.5 {
                view.gliding.set(false);
                return glib::ControlFlow::Break;
            }
            let jump = left < 2.0
                || left > adjustment.page_size()
                || view.opened_at.elapsed() < Duration::from_secs(1)
                || !scroller.settings().is_gtk_enable_animations();
            view.placing.set(true);
            adjustment.set_value(if jump { bottom } else { adjustment.value() + left * 0.25 });
            view.placing.set(false);
            glib::ControlFlow::Continue
        });
    }

    pub fn reload(self: &Rc<Self>) {
        let Some(ui) = self.ui.upgrade() else { return };
        let messages = match ui.client.messages(&self.id, None, 300) {
            Ok(messages) => messages,
            Err(error) => return ui.toast(&error.to_string()),
        };
        let group = self.conversation().is_some_and(|conversation| conversation.kind == ConversationKind::Group);
        let first = self.rows.borrow().is_empty();
        let mut old: HashMap<String, Row> =
            self.rows.take().into_iter().map(|row| (row.shown.message.id.clone(), row)).collect();
        let mut rows = Vec::with_capacity(messages.len());
        let mut above: Option<gtk::Widget> = None;
        let mut slow = false;
        // "Seen" goes under your newest message only.
        let newest_mine = messages.iter().rposition(|message| message.outgoing);
        let mut previous: Option<&Message> = None;
        for (index, message) in messages.iter().enumerate() {
            // Messages from the same person close together share one heading.
            let continues = previous.is_some_and(|previous| {
                previous.sender_user_id == message.sender_user_id
                    && !matches!(previous.body, MessageBody::Notice { .. })
                    && message.sent_at - previous.sent_at < RUN_GAP_MS
                    && same_day(previous.sent_at, message.sent_at)
            });
            slow |= message.status == MessageStatus::Sending && !sending_slowly(message);
            // Leaving out what changes without looking any different.
            let status = match message.status {
                MessageStatus::Sending if !sending_slowly(message) => MessageStatus::Sent,
                status => status,
            };
            let shown = Shown {
                message: Message { received_at: 0, seen_by: 0, status, ..message.clone() },
                time: format_time(message.sent_at),
                heading: !continues,
                notes: notes(message, newest_mine == Some(index), group),
                picture: if continues { None } else { ui.picture(&message.sender_user_id) },
            };
            let row = match old.remove(&message.id) {
                Some(row) if row.shown == shown => row,
                before => {
                    let noted = before.as_ref().is_some_and(|row| row.shown.notes.is_empty());
                    let widget = self.message_widget(&ui, &shown, noted);
                    if let Some(before) = before {
                        self.messages.remove(&before.widget);
                    } else if !first {
                        widget.add_css_class("arriving");
                    }
                    self.messages.append(&widget);
                    Row { shown, widget }
                }
            };
            if row.widget.prev_sibling() != above {
                self.messages.reorder_child_after(&row.widget, above.as_ref());
            }
            above = Some(row.widget.clone());
            rows.push(row);
            previous = Some(message);
        }
        for (id, row) in old {
            self.messages.remove(&row.widget);
            self.bubbles.borrow_mut().remove(&id);
        }
        *self.rows.borrow_mut() = rows;
        // Look again in case it's still sending by then.
        if slow {
            let view = Rc::downgrade(self);
            glib::timeout_add_local_once(SLOW_SEND + Duration::from_millis(100), move || {
                if let Some(view) = view.upgrade() {
                    view.reload();
                }
            });
        }
    }

    /// One message, in a flat list: a heading with the sender and time
    /// when a new run of messages starts, then the message itself.
    fn message_widget(
        self: &Rc<Self>,
        ui: &Rc<Ui>,
        shown: &Shown,
        // The line under it is new, so it fades in.
        noted: bool,
    ) -> gtk::Widget {
        let Shown { message, time, heading, notes, picture } = shown;
        if let MessageBody::Notice { text } = &message.body {
            let label = gtk::Label::builder()
                .label(text)
                .wrap(true)
                .justify(gtk::Justification::Center)
                .margin_top(10)
                .margin_bottom(4)
                .build();
            label.add_css_class("dim-label");
            label.add_css_class("notice");
            return label.upcast();
        }
        let row = gtk::Box::new(gtk::Orientation::Vertical, 0);
        if *heading {
            row.set_margin_top(12);
        }

        // The message itself: the part that's highlighted, focused and right-clicked.
        // The first of a run from one person starts with their picture, name and time.
        let bubble = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        bubble.add_css_class("message");
        bubble.set_tooltip_text(Some(time));
        let name = if message.sender_username.is_empty() { "You" } else { &message.sender_username };
        if *heading {
            let avatar = pictures::avatar(AVATAR, name, picture.as_ref());
            avatar.set_valign(gtk::Align::Start);
            avatar.set_margin_top(2);
            bubble.append(&avatar);
        } else {
            bubble.append(&gtk::Box::builder().width_request(AVATAR).build());
        }
        let content = gtk::Box::new(gtk::Orientation::Vertical, 2);
        content.set_hexpand(true);
        bubble.append(&content);
        if *heading {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            line.add_css_class("message-heading");
            let sender = gtk::Label::builder().label(name).xalign(0.0).build();
            sender.add_css_class("sender");
            if message.outgoing {
                sender.add_css_class("mine");
            }
            line.append(&sender);
            let time = gtk::Label::builder().label(time).valign(gtk::Align::Baseline).build();
            time.add_css_class("meta");
            line.append(&time);
            content.append(&line);
        }
        if let Some(quote) = &message.reply {
            let quoted = gtk::Box::new(gtk::Orientation::Vertical, 0);
            quoted.add_css_class("quote");
            if !quote.sender_username.is_empty() {
                let who = gtk::Label::builder().label(&quote.sender_username).xalign(0.0).build();
                who.add_css_class("sender");
                quoted.append(&who);
            }
            quoted.append(
                &gtk::Label::builder()
                    .label(&quote.preview)
                    .xalign(0.0)
                    .ellipsize(gtk::pango::EllipsizeMode::End)
                    .max_width_chars(60)
                    .build(),
            );
            // A button, so it can be reached and pressed from the keyboard too.
            let jump = gtk::Button::builder()
                .child(&quoted)
                .tooltip_text("Show the Message")
                .halign(gtk::Align::Start)
                .build();
            jump.add_css_class("flat");
            jump.add_css_class("quote-button");
            jump.update_property(&[gtk::accessible::Property::Label(&format!("Reply to: {}", quote.preview))]);
            let original = quote.message_id.clone();
            jump.connect_clicked(clone!(
                #[weak(rename_to = view)]
                self,
                move |_| view.show_message(&original)
            ));
            content.append(&jump);
        }
        let text_label = |text: &str| {
            gtk::Label::builder()
                .label(text)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .xalign(0.0)
                .hexpand(true)
                .build()
        };
        let mut selectable = None;
        match &message.body {
            MessageBody::Text { text, .. } => {
                // Drag to select part of it; the message menu copies that, or all of it.
                let label = text_label(text);
                label.set_selectable(true);
                label.add_css_class("message-text");
                content.append(&label);
                selectable = Some(label);
            }
            MessageBody::Attachment(attachment) if attachment.voice => {
                content.append(&self.voice_widget(ui, attachment))
            }
            MessageBody::Attachment(attachment) => content.append(&self.attachment_widget(ui, attachment)),
            MessageBody::Call { video, ended: true, .. } => {
                let label = text_label(if *video { "📹 Video call ended" } else { "📞 Call ended" });
                label.add_css_class("dim-label");
                content.append(&label);
            }
            MessageBody::Call { call_id, video, ended: false } => {
                let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                let label = text_label(if *video { "📹 Video call" } else { "📞 Call" });
                label.set_hexpand(false);
                line.append(&label);
                let join = gtk::Button::builder().label("Join").valign(gtk::Align::Center).build();
                join.add_css_class("pill");
                join.add_css_class("small");
                let (conversation_id, call_id) = (self.id.clone(), call_id.clone());
                join.connect_clicked(clone!(
                    #[weak]
                    ui,
                    move |_| ui.calls.join(&conversation_id, &call_id)
                ));
                line.append(&join);
                content.append(&line);
            }
            MessageBody::Deleted => {
                let label = text_label("Message deleted");
                label.add_css_class("dim-label");
                content.append(&label);
            }
            MessageBody::Notice { .. } => unreachable!(),
        }
        if !notes.is_empty() {
            let meta = gtk::Label::builder().label(notes).xalign(0.0).build();
            meta.add_css_class("meta");
            if noted {
                meta.add_css_class("appearing");
            }
            if message.status == MessageStatus::Failed {
                meta.add_css_class("error");
            }
            content.append(&meta);
        }
        if !message.reactions.is_empty() {
            let pills = gtk::Box::new(gtk::Orientation::Horizontal, 4);
            pills.set_halign(gtk::Align::Start);
            pills.set_margin_top(2);
            for reaction in &message.reactions {
                let label = if reaction.count > 1 {
                    format!("{} {}", reaction.emoji, reaction.count)
                } else {
                    reaction.emoji.clone()
                };
                let pill = gtk::Button::builder()
                    .label(&label)
                    .tooltip_text(if reaction.mine { "Take Back" } else { "React the Same" })
                    .build();
                pill.add_css_class("reaction");
                if reaction.mine {
                    pill.add_css_class("mine");
                }
                let (id, emoji, mine) = (message.id.clone(), reaction.emoji.clone(), reaction.mine);
                pill.connect_clicked(clone!(
                    #[weak(rename_to = view)]
                    self,
                    move |_| view.react(&id, (!mine).then(|| emoji.clone()))
                ));
                pills.append(&pill);
            }
            content.append(&pills);
        }
        self.add_message_menu(&bubble, message, selectable);
        row.append(&bubble);
        self.bubbles.borrow_mut().insert(message.id.clone(), bubble);
        row.upcast()
    }

    /// Send (or with `None`, take back) this account's reaction.
    fn react(self: &Rc<Self>, message_id: &str, emoji: Option<String>) {
        let Some(ui) = self.ui.upgrade() else { return };
        let (client, id, message_id) = (ui.client.clone(), self.id.clone(), message_id.to_owned());
        glib::spawn_future_local(async move {
            if let Err(error) = rt::run(async move { client.react(&id, &message_id, emoji.as_deref()).await }).await {
                ui.toast(&error.to_string());
            }
        });
    }

    fn attachment_widget(self: &Rc<Self>, ui: &Rc<Ui>, attachment: &Attachment) -> gtk::Widget {
        let column = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let image = mime_of(attachment).starts_with("image/");
        if image && attachment.size <= INLINE_IMAGE_LIMIT {
            let picture = gtk::Picture::builder()
                .content_fit(gtk::ContentFit::Contain)
                .can_shrink(true)
                .halign(gtk::Align::Start)
                .width_request(160)
                .height_request(120)
                .build();
            // At most 320 pixels either way.
            let tall =
                adw::Clamp::builder().orientation(gtk::Orientation::Vertical).maximum_size(320).child(&picture).build();
            column.append(
                &adw::Clamp::builder()
                    .maximum_size(320)
                    .tightening_threshold(320)
                    .halign(gtk::Align::Start)
                    .child(&tall)
                    .build(),
            );
            let attachment = attachment.clone();
            glib::spawn_future_local(clone!(
                #[weak]
                ui,
                #[weak]
                picture,
                async move {
                    if let Some(bytes) = fetch(&ui, &attachment).await
                        && let Ok(texture) = gdk::Texture::from_bytes(&bytes)
                    {
                        picture.set_size_request(-1, -1);
                        picture.set_paintable(Some(&texture));
                    }
                }
            ));
        }
        let icon =
            gtk::Image::from_icon_name(if image { "image-x-generic-symbolic" } else { "text-x-generic-symbolic" });
        let name = gtk::Label::builder()
            .label(format!("{} ({})", attachment.name, glib::format_size(attachment.size)))
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .max_width_chars(40)
            .xalign(0.0)
            .hexpand(true)
            .build();
        let save = gtk::Button::builder().icon_name("document-save-symbolic").tooltip_text("Save").build();
        save.add_css_class("flat");
        save.add_css_class("circular");
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        line.append(&icon);
        line.append(&name);
        line.append(&save);
        column.append(&line);
        if let Some(caption) = &attachment.caption {
            column.append(&gtk::Label::builder().label(caption).wrap(true).xalign(0.0).build());
        }
        let attachment = attachment.clone();
        save.connect_clicked(clone!(
            #[weak]
            ui,
            move |_| {
                let attachment = attachment.clone();
                glib::spawn_future_local(async move { save_attachment(ui, attachment).await });
            }
        ));
        column.upcast()
    }

    /// Scroll to a message and flash it, as when following a reply.
    fn show_message(self: &Rc<Self>, id: &str) {
        let Some(bubble) = self.bubbles.borrow().get(id).cloned() else {
            if let Some(ui) = self.ui.upgrade() {
                ui.toast("That message is too far back to show.");
            }
            return;
        };
        let Some(point) = bubble.compute_point(&self.messages, &gtk::graphene::Point::zero()) else { return };
        let adjustment = self.scroller.vadjustment();
        self.stick_to_bottom.set(false);
        // A little below the top, so what led up to it shows too.
        adjustment.set_value((f64::from(point.y()) - adjustment.page_size() / 4.0).max(0.0));
        bubble.add_css_class("found");
        glib::timeout_add_local_once(
            Duration::from_millis(1500),
            clone!(
                #[weak]
                bubble,
                move || bubble.remove_css_class("found")
            ),
        );
    }

    fn add_message_menu(self: &Rc<Self>, bubble: &gtk::Box, message: &Message, selectable: Option<gtk::Label>) {
        let actions = gio::SimpleActionGroup::new();
        let menu = gio::Menu::new();
        let active = self.composer.is_sensitive();
        let answerable = matches!(message.body, MessageBody::Text { .. } | MessageBody::Attachment(_));
        if active && answerable && message.status != MessageStatus::Failed {
            // Any emoji, from GTK's picker.
            let react = gio::SimpleAction::new("react", None);
            let (id, mine) = (
                message.id.clone(),
                message.reactions.iter().find(|reaction| reaction.mine).map(|reaction| reaction.emoji.clone()),
            );
            react.connect_activate(clone!(
                #[weak(rename_to = view)]
                self,
                #[weak]
                bubble,
                move |_, _| {
                    let chooser = gtk::EmojiChooser::new();
                    chooser.set_parent(&bubble);
                    let (id, mine) = (id.clone(), mine.clone());
                    chooser.connect_emoji_picked(clone!(
                        #[weak]
                        view,
                        move |_, emoji| {
                            // Choosing your current reaction again takes it back.
                            view.react(&id, (mine.as_deref() != Some(emoji)).then(|| emoji.to_owned()));
                        }
                    ));
                    chooser.connect_closed(|chooser| {
                        // Unparent once it's done closing, not from inside its own signal.
                        let chooser = chooser.clone();
                        glib::idle_add_local_once(move || chooser.unparent());
                    });
                    chooser.popup();
                }
            ));
            actions.add_action(&react);
            menu.append(Some("React…"), Some("msg.react"));

            let reply = gio::SimpleAction::new("reply", None);
            let message = message.clone();
            reply.connect_activate(clone!(
                #[weak(rename_to = view)]
                self,
                move |_, _| view.set_reply(Some(&message))
            ));
            actions.add_action(&reply);
            menu.append(Some("Reply"), Some("msg.reply"));
        }
        if let MessageBody::Text { text, .. } = &message.body {
            let copy = gio::SimpleAction::new("copy", None);
            let (whole, label) = (text.clone(), selectable.clone());
            copy.connect_activate(clone!(
                #[weak]
                bubble,
                move |_, _| bubble.clipboard().set_text(&selected_or(label.as_ref(), &whole))
            ));
            actions.add_action(&copy);
            menu.append(Some("Copy Text"), Some("msg.copy"));
            if message.outgoing && message.status != MessageStatus::Failed {
                let edit = gio::SimpleAction::new("edit", None);
                let (id, current) = (message.id.clone(), text_of(message));
                edit.connect_activate(clone!(
                    #[weak(rename_to = view)]
                    self,
                    move |_, _| {
                        let (id, current) = (id.clone(), current.clone());
                        glib::spawn_future_local(async move { view.edit(id, current).await });
                    }
                ));
                actions.add_action(&edit);
                menu.append(Some("Edit"), Some("msg.edit"));
            }
        }
        if message.outgoing && message.body != MessageBody::Deleted && message.status != MessageStatus::Failed {
            let delete = gio::SimpleAction::new("delete", None);
            let id = message.id.clone();
            delete.connect_activate(clone!(
                #[weak(rename_to = view)]
                self,
                move |_, _| {
                    let id = id.clone();
                    glib::spawn_future_local(async move { view.delete(id).await });
                }
            ));
            actions.add_action(&delete);
            menu.append(Some("Delete for Everyone"), Some("msg.delete"));
        }
        if menu.n_items() == 0 {
            return;
        }
        bubble.insert_action_group("msg", Some(&actions));
        let popup = Rc::new(move |bubble: &gtk::Box, x: i32, y: i32| {
            let popover = gtk::PopoverMenu::from_model(Some(&menu));
            popover.set_parent(bubble);
            popover.set_has_arrow(false);
            popover.set_pointing_to(Some(&gdk::Rectangle::new(x, y, 1, 1)));
            popover.connect_closed(|popover| {
                // Unparent after any chosen action has run.
                glib::idle_add_local_once(clone!(
                    #[weak]
                    popover,
                    move || popover.unparent()
                ));
            });
            popover.popup();
        });
        // Ahead of the text's own copy menu, which this one includes.
        let click = gtk::GestureClick::builder()
            .button(gdk::BUTTON_SECONDARY)
            .propagation_phase(gtk::PropagationPhase::Capture)
            .build();
        click.connect_pressed(clone!(
            #[weak]
            bubble,
            #[strong]
            popup,
            move |gesture, _, x, y| {
                gesture.set_state(gtk::EventSequenceState::Claimed);
                popup(&bubble, x as i32, y as i32)
            }
        ));
        bubble.add_controller(click);
        // Touchscreens: press and hold.
        let hold = gtk::GestureLongPress::builder().touch_only(true).build();
        hold.connect_pressed(clone!(
            #[weak]
            bubble,
            #[strong]
            popup,
            move |_, x, y| popup(&bubble, x as i32, y as i32)
        ));
        bubble.add_controller(hold);
        // Keyboard: the Menu key or Shift+F10 on a focused message.
        bubble.set_focusable(true);
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(clone!(
            #[weak]
            bubble,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, state| {
                let menu_key =
                    key == gdk::Key::Menu || (key == gdk::Key::F10 && state.contains(gdk::ModifierType::SHIFT_MASK));
                if !menu_key {
                    return glib::Propagation::Proceed;
                }
                popup(&bubble, bubble.width() / 2, bubble.height() / 2);
                glib::Propagation::Stop
            }
        ));
        bubble.add_controller(keys);
    }

    async fn edit(self: Rc<Self>, message_id: String, current: String) {
        let Some(ui) = self.ui.upgrade() else { return };
        let Some(text) = dialogs::ask_text(&ui.window, "Edit Message", "", "Message", &current, "Save").await else {
            return;
        };
        let (client, id) = (ui.client.clone(), self.id.clone());
        if let Err(error) = rt::run(async move { client.edit_message(&id, &message_id, &text).await }).await {
            ui.toast(&error.to_string());
        }
    }

    async fn delete(self: Rc<Self>, message_id: String) {
        let Some(ui) = self.ui.upgrade() else { return };
        if !dialogs::confirm(
            &ui.window,
            "Delete for Everyone?",
            "It disappears for everyone in this conversation.",
            "Delete",
        )
        .await
        {
            return;
        }
        let (client, id) = (ui.client.clone(), self.id.clone());
        if let Err(error) = rt::run(async move { client.delete_message(&id, &message_id).await }).await {
            ui.toast(&error.to_string());
        }
    }

    fn send_text(self: &Rc<Self>) {
        if let Some(recorder) = self.stop_recording() {
            return self.send_recording(recorder);
        }
        let Some(ui) = self.ui.upgrade() else { return };
        let buffer = self.input.buffer();
        let (start, end) = buffer.bounds();
        let text = buffer.text(&start, &end, false).trim().to_owned();
        if text.is_empty() {
            return;
        }
        buffer.set_text("");
        self.stick_to_bottom.set(true);
        self.follow();
        let reply_to = self.replying_to.borrow().clone();
        self.set_reply(None);
        let (client, id) = (ui.client.clone(), self.id.clone());
        glib::spawn_future_local(async move {
            let sent = rt::run(async move { client.send_reply(&id, &text, reply_to.as_deref()).await }).await;
            if let Err(error) = sent {
                ui.toast(&format!("Not sent: {error}"));
            }
        });
    }

    async fn send_file(self: Rc<Self>) {
        let Some(ui) = self.ui.upgrade() else { return };
        let Ok(file) = gtk::FileDialog::builder().title("Send a File").build().open_future(Some(&ui.window)).await
        else {
            return;
        };
        let Some(path) = file.path() else { return };
        let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("file").to_owned();
        let (content_type, _) = gio::content_type_guess(Some(&path), None::<&[u8]>);
        let mime = gio::content_type_get_mime_type(&content_type)
            .map(|mime| mime.to_string())
            .unwrap_or_else(|| "application/octet-stream".into());
        self.stick_to_bottom.set(true);
        ui.toast(&format!("Sending {name}…"));
        let (client, id) = (ui.client.clone(), self.id.clone());
        let result = rt::run(async move {
            let bytes = tokio::fs::read(&path).await.map_err(|error| tether_core::Error::Invalid(error.to_string()))?;
            client.send_attachment(&id, &bytes, &mime, &name, None).await
        })
        .await;
        if let Err(error) = result {
            ui.toast(&format!("Not sent: {error}"));
        }
    }

    /// Set (or with `None`, remove) this group's picture.
    async fn set_group_picture(&self, ui: &Rc<Ui>, image: Option<Vec<u8>>) {
        let (client, id) = (ui.client.clone(), self.id.clone());
        match rt::run(async move { client.set_group_picture(&id, image.as_deref(), "image/png").await }).await {
            Ok(()) => {
                ui.pictures.forget(&self.id);
                self.refresh_header();
                ui.queue_refresh();
            }
            Err(error) => ui.toast(&format!("Couldn't change the group's picture: {error}")),
        }
    }

    fn add_actions(self: &Rc<Self>, conversation: &Conversation) {
        let actions = gio::SimpleActionGroup::new();
        let add = |name: &str, run: fn(Rc<ConversationView>, Rc<Ui>)| {
            let action = gio::SimpleAction::new(name, None);
            action.connect_activate(clone!(
                #[weak(rename_to = view)]
                self,
                move |_, _| {
                    if let Some(ui) = view.ui.upgrade() {
                        run(view, ui);
                    }
                }
            ));
            actions.add_action(&action);
        };
        add("safety", |view, ui| view.show_safety(&ui));
        add("add-people", |view, ui| {
            glib::spawn_future_local(async move {
                let Some(names) = dialogs::ask_text(
                    &ui.window,
                    "Add People",
                    "Usernames, separated by spaces.",
                    "Usernames",
                    "",
                    "Add",
                )
                .await
                else {
                    return;
                };
                let names: Vec<String> =
                    names.split_whitespace().map(|name| name.trim_start_matches('@').to_owned()).collect();
                let (client, id) = (ui.client.clone(), view.id.clone());
                if let Err(error) = rt::run(async move { client.add_members(&id, &names).await }).await {
                    ui.toast(&error.to_string());
                }
            });
        });
        add("rename", |view, ui| {
            glib::spawn_future_local(async move {
                let current = view.title();
                let Some(name) =
                    dialogs::ask_text(&ui.window, "Rename Group", "", "Group name", &current, "Rename").await
                else {
                    return;
                };
                let (client, id) = (ui.client.clone(), view.id.clone());
                if let Err(error) = rt::run(async move { client.rename_group(&id, &name).await }).await {
                    ui.toast(&error.to_string());
                }
            });
        });
        add("picture", |view, ui| {
            glib::spawn_future_local(async move {
                match crate::pictures::choose(&ui.window).await {
                    Some(Ok(image)) => view.set_group_picture(&ui, Some(image.to_vec())).await,
                    Some(Err(problem)) => ui.toast(&problem),
                    None => {}
                }
            });
        });
        add("remove-picture", |view, ui| {
            glib::spawn_future_local(async move { view.set_group_picture(&ui, None).await });
        });
        add("leave", |view, ui| {
            glib::spawn_future_local(async move {
                if !dialogs::confirm(&ui.window, "Leave Group?", "You won't get its messages any more.", "Leave").await
                {
                    return;
                }
                let (client, id) = (ui.client.clone(), view.id.clone());
                match rt::run(async move { client.leave(&id).await }).await {
                    Ok(()) => ui.close_conversation(),
                    Err(error) => ui.toast(&error.to_string()),
                }
            });
        });
        add("block", |view, ui| {
            glib::spawn_future_local(async move {
                let Some(conversation) = view.conversation() else {
                    return;
                };
                let Some(person) = conversation.members.first().cloned() else {
                    return;
                };
                if !dialogs::confirm(
                    &ui.window,
                    &format!("Block {}?", person.username),
                    "They won't be able to add you to conversations, and this conversation is hidden.",
                    "Block",
                )
                .await
                {
                    return;
                }
                let client = ui.client.clone();
                match rt::run(async move { client.block(&person.user_id).await }).await {
                    Ok(()) => ui.close_conversation(),
                    Err(error) => ui.toast(&error.to_string()),
                }
            });
        });
        let _ = conversation;
        self.root.insert_action_group("conv", Some(&actions));
    }

    fn show_safety(&self, ui: &Rc<Ui>) {
        let Some(conversation) = self.conversation() else {
            return;
        };
        let list = gtk::ListBox::new();
        list.add_css_class("boxed-list");
        list.set_selection_mode(gtk::SelectionMode::None);
        for person in &conversation.members {
            let number = ui.client.safety_number(&person.user_id).unwrap_or_else(|_| "Unknown".into());
            let row = adw::ActionRow::builder().title(&person.username).subtitle(&number).build();
            row.add_css_class("property");
            let verified = gtk::Switch::builder()
                .active(person.verified)
                .valign(gtk::Align::Center)
                .tooltip_text("Verified")
                .build();
            let user_id = person.user_id.clone();
            verified.connect_active_notify(clone!(
                #[weak]
                ui,
                move |switch| {
                    if let Err(error) = ui.client.set_verified(&user_id, switch.is_active()) {
                        ui.toast(&error.to_string());
                    }
                }
            ));
            row.add_suffix(&verified);
            list.append(&row);
        }
        let dialog = adw::AlertDialog::new(
            Some("Safety Numbers"),
            Some(
                "Compare these numbers with each person, in person or on a call. If they match, turn on Verified. You'll be warned if they ever change.",
            ),
        );
        dialog.set_extra_child(Some(&list));
        dialog.add_response("close", "Done");
        dialog.present(Some(&ui.window));
    }
}

fn menu_for(conversation: &Conversation, has_picture: bool) -> gio::Menu {
    let menu = gio::Menu::new();
    let left = conversation.state == ConversationState::Left;
    match conversation.kind {
        ConversationKind::Group => {
            menu.append(Some("Safety Numbers"), Some("conv.safety"));
            if !left {
                menu.append(Some("Add People…"), Some("conv.add-people"));
                menu.append(Some("Rename…"), Some("conv.rename"));
                menu.append(Some("Change Picture…"), Some("conv.picture"));
                if has_picture {
                    menu.append(Some("Remove Picture"), Some("conv.remove-picture"));
                }
                menu.append(Some("Leave Group…"), Some("conv.leave"));
            }
        }
        _ => {
            menu.append(Some("Safety Number"), Some("conv.safety"));
            menu.append(Some("Block…"), Some("conv.block"));
        }
    }
    menu
}

/// The attachment's type, guessed from its name when the sender didn't say.
/// Sending usually takes a moment; only say so when it takes longer.
const SLOW_SEND: Duration = Duration::from_millis(1500);

fn sending_slowly(message: &Message) -> bool {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as i64;
    message.status == MessageStatus::Sending && now - message.sent_at >= SLOW_SEND.as_millis() as i64
}

/// What goes under a message. Only what's worth saying: edited, not sent
/// yet, or (with `newest`, your newest message) seen.
fn notes(message: &Message, newest: bool, group: bool) -> String {
    let mut notes = Vec::new();
    if message.edited {
        notes.push("edited".to_owned());
    }
    match message.status {
        MessageStatus::Sending if sending_slowly(message) => notes.push("sending…".to_owned()),
        MessageStatus::Failed => notes.push("not sent".to_owned()),
        MessageStatus::Sent if newest && message.seen_by > 0 && group => {
            notes.push(format!("seen by {}", message.seen_by));
        }
        MessageStatus::Sent if newest && message.seen_by > 0 => notes.push("seen".to_owned()),
        _ => {}
    }
    notes.join(" · ")
}

fn mime_of(attachment: &Attachment) -> String {
    if !attachment.mime.is_empty() && attachment.mime != "application/octet-stream" {
        return attachment.mime.clone();
    }
    let (content_type, _) = gio::content_type_guess(Some(attachment.name.as_str()), None::<&[u8]>);
    gio::content_type_get_mime_type(&content_type).map(|mime| mime.to_string()).unwrap_or_default()
}

fn text_of(message: &Message) -> String {
    match &message.body {
        MessageBody::Text { text, .. } => text.clone(),
        _ => String::new(),
    }
}

/// Messages further apart than this start a new run, with its own heading.
const RUN_GAP_MS: i64 = 5 * 60 * 1000;

/// The size of the pictures beside messages.
const AVATAR: i32 = 36;

fn same_day(a: i64, b: i64) -> bool {
    let day = |milliseconds: i64| {
        glib::DateTime::from_unix_local(milliseconds / 1000).ok().map(|time| (time.year(), time.day_of_year()))
    };
    day(a) == day(b)
}

/// The part of `label` that's selected, or all of `whole` when nothing is.
fn selected_or(label: Option<&gtk::Label>, whole: &str) -> String {
    let Some((start, end)) = label.and_then(|label| label.selection_bounds()) else { return whole.to_owned() };
    let (start, end) = (start.min(end) as usize, start.max(end) as usize);
    let text = label.map(|label| label.text().to_string()).unwrap_or_default();
    let part: String = text.chars().skip(start).take(end - start).collect();
    if part.is_empty() { whole.to_owned() } else { part }
}

fn format_time(milliseconds: i64) -> String {
    let Ok(time) = glib::DateTime::from_unix_local(milliseconds / 1000) else {
        return String::new();
    };
    let today = glib::DateTime::now_local().ok().map(|now| (now.year(), now.day_of_year()));
    let clock = crate::clock::time(&time);
    if today == Some((time.year(), time.day_of_year())) {
        clock
    } else {
        format!("{}, {clock}", time.format("%b %-e").map(|day| day.to_string()).unwrap_or_default())
    }
}

/// The decrypted bytes of an attachment, from the cache or the server.
async fn fetch(ui: &Rc<Ui>, attachment: &Attachment) -> Option<glib::Bytes> {
    if let Some(bytes) = ui.files.borrow().get(&attachment.blob_id) {
        return Some(bytes.clone());
    }
    let (client, wanted) = (ui.client.clone(), attachment.clone());
    match rt::run(async move { client.download_attachment(&wanted).await }).await {
        Ok(bytes) => {
            let bytes = glib::Bytes::from_owned(bytes);
            ui.files.borrow_mut().insert(attachment.blob_id.clone(), bytes.clone());
            Some(bytes)
        }
        Err(error) => {
            ui.toast(&format!("Couldn't get {}: {error}", attachment.name));
            None
        }
    }
}

async fn save_attachment(ui: Rc<Ui>, attachment: Attachment) {
    let dialog = gtk::FileDialog::builder().title("Save File").initial_name(attachment.name.as_str()).build();
    let Ok(file) = dialog.save_future(Some(&ui.window)).await else {
        return;
    };
    let Some(path) = file.path() else { return };
    let Some(bytes) = fetch(&ui, &attachment).await else {
        return;
    };
    let data = bytes.to_vec();
    match rt::run(async move { tokio::fs::write(&path, data).await }).await {
        Ok(()) => ui.toast(&format!("Saved {}", attachment.name)),
        Err(error) => ui.toast(&format!("Couldn't save: {error}")),
    }
}
