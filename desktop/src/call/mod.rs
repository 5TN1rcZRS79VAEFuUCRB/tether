//! Calls: starting, ringing, answering and leaving them.
//!
//! One call at a time. The media lives in [`engine`] on the tokio runtime;
//! this side owns the window and decides when a call ends.

mod capture;
pub mod engine;
mod ring;
mod screen;
mod view;
mod volume;

pub use view::texture;

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
    sync::Arc,
};

use adw::prelude::*;
use gtk::{
    gio,
    glib::{self, clone},
};
use tether_core::{CallJoin, ConversationKind};

use self::{
    engine::{Engine, Update},
    ring::Ringer,
    view::{CallWindow, ME},
};
use crate::{rt, ui::Ui};

/// How long an incoming call rings, and how long an outgoing one waits for an answer.
const RING_SECONDS: u32 = 45;
const NO_ANSWER_SECONDS: u32 = 60;

pub struct Calls {
    ui: RefCell<Weak<Ui>>,
    active: RefCell<Option<Rc<Active>>>,
    ringing: RefCell<Option<Ringing>>,
}

struct Active {
    conversation_id: String,
    dm: bool,
    call_id: RefCell<Option<String>>,
    /// This device's identity in the room.
    identity: RefCell<String>,
    engine: RefCell<Option<Arc<Engine>>>,
    window: Rc<CallWindow>,
    names: RefCell<HashMap<String, String>>,
    someone_came: Cell<bool>,
    over: Cell<bool>,
    /// The microphone was on when deafening muted it: undeafening turns it back on.
    mic_before_deafen: Cell<bool>,
}

struct Ringing {
    conversation_id: String,
    call_id: String,
    caller: String,
    video: bool,
    dialog: adw::AlertDialog,
    _ringer: Option<Ringer>,
    timeout: Option<glib::SourceId>,
}

impl Calls {
    pub fn new() -> Rc<Self> {
        Rc::new(Self { ui: RefCell::default(), active: RefCell::default(), ringing: RefCell::default() })
    }

    pub fn attach(&self, ui: &Rc<Ui>) {
        *self.ui.borrow_mut() = Rc::downgrade(ui);
    }

    fn ui(&self) -> Option<Rc<Ui>> {
        self.ui.borrow().upgrade()
    }

    /// The microphone settings changed; a call that's on follows.
    pub fn microphone_changed(&self, change: crate::microphone::Change) {
        let engine = self.active.borrow().as_ref().and_then(|active| active.engine.borrow().clone());
        if let Some(engine) = engine {
            rt::runtime().spawn_blocking(move || engine.microphone_changed(change));
        }
    }

    /// Call everyone in a conversation.
    pub fn start(self: &Rc<Self>, conversation_id: &str, video: bool) {
        self.open(conversation_id, None, video);
    }

    /// Join a call someone started. Answering a video call turns your camera on.
    pub fn join(self: &Rc<Self>, conversation_id: &str, call_id: &str) {
        let video = self.ringing.borrow().as_ref().is_some_and(|ringing| ringing.call_id == call_id && ringing.video);
        self.stop_ringing(false);
        self.open(conversation_id, Some(call_id.to_owned()), video);
    }

    fn open(self: &Rc<Self>, conversation_id: &str, call_id: Option<String>, video: bool) {
        let Some(ui) = self.ui() else { return };
        if let Some(active) = self.active.borrow().as_ref() {
            ui.show_call();
            if active.conversation_id != conversation_id {
                ui.toast("Leave the current call first.");
            }
            return;
        }
        let conversation = match ui.client.conversation(conversation_id) {
            Ok(conversation) => conversation,
            Err(error) => return ui.toast(&error.to_string()),
        };
        let me = ui.client.account();
        let window = CallWindow::new(&conversation.title, &me.username, ui.picture(&me.user_id).as_ref());
        let active = Rc::new(Active {
            conversation_id: conversation_id.to_owned(),
            dm: conversation.kind == ConversationKind::Dm,
            call_id: RefCell::new(call_id.clone()),
            identity: RefCell::default(),
            engine: RefCell::default(),
            window,
            names: RefCell::default(),
            someone_came: Cell::new(false),
            over: Cell::new(false),
            mic_before_deafen: Cell::new(false),
        });
        active.window.set_status(Some(if call_id.is_some() { "Joining…" } else { "Calling…" }));
        active.window.chat.connect_clicked(clone!(
            #[weak]
            ui,
            move |_| ui.show_chat()
        ));
        active.window.connect_volume(clone!(
            #[weak]
            active,
            move |identity, screen, level| {
                if let Some(engine) = active.engine.borrow().as_ref() {
                    engine.set_volume(identity, screen, level);
                }
            }
        ));
        active.window.hang_up.connect_clicked(clone!(
            #[weak(rename_to = calls)]
            self,
            move |_| calls.hang_up(None)
        ));
        active.window.microphone.connect_toggled(clone!(
            #[weak]
            active,
            move |button| {
                if let Some(engine) = active.engine.borrow().as_ref() {
                    engine.set_microphone(button.is_active());
                }
                active.window.set_muted(ME, !button.is_active());
                // Talking means listening too.
                if button.is_active() && active.window.deafen.is_active() {
                    active.mic_before_deafen.set(false);
                    active.window.deafen.set_active(false);
                }
            }
        ));
        active.window.deafen.connect_toggled(clone!(
            #[weak]
            active,
            move |button| {
                let deafened = button.is_active();
                let microphone = &active.window.microphone;
                // As in other call apps: deafened, you're muted as well.
                if deafened {
                    active.mic_before_deafen.set(microphone.is_active());
                    microphone.set_active(false);
                } else if active.mic_before_deafen.replace(false) {
                    microphone.set_active(true);
                }
                if let Some(engine) = active.engine.borrow().as_ref() {
                    engine.set_deafened(deafened);
                }
            }
        ));
        active.window.camera.connect_toggled(clone!(
            #[weak(rename_to = calls)]
            self,
            #[weak]
            active,
            move |button| calls.camera_toggled(&active, button.is_active())
        ));
        active.window.screen.connect_toggled(clone!(
            #[weak(rename_to = calls)]
            self,
            #[weak]
            active,
            move |button| calls.screen_toggled(&active, button.is_active())
        ));
        ui.set_call(Some((active.window.root.clone().upcast(), conversation.title.clone())));
        *self.active.borrow_mut() = Some(active.clone());

        let calls = self.clone();
        glib::spawn_future_local(async move {
            let client = ui.client.clone();
            let id = active.conversation_id.clone();
            let joined: tether_core::Result<CallJoin> = match call_id {
                Some(call_id) => rt::run(async move { client.join_call(&id, &call_id).await }).await,
                None => rt::run(async move { client.start_call(&id, video).await }).await,
            };
            let join = match joined {
                Ok(join) => join,
                Err(error) => {
                    ui.toast(&format!("Couldn't start the call: {error}"));
                    calls.hang_up(None);
                    return;
                }
            };
            *active.call_id.borrow_mut() = Some(join.call_id.clone());
            *active.identity.borrow_mut() = join.identity.clone();
            if active.over.get() {
                // Hung up while setting up.
                calls.send_end(&active);
                return;
            }
            let connected = rt::run(async move { Engine::connect(&join).await }).await;
            let (engine, updates) = match connected {
                Ok(connected) => connected,
                Err(error) => {
                    ui.toast(&format!("Couldn't connect the call: {error:#}"));
                    calls.hang_up(None);
                    return;
                }
            };
            *active.engine.borrow_mut() = Some(engine.clone());
            // Pressed while it was connecting.
            engine.set_microphone(active.window.microphone.is_active());
            engine.set_deafened(active.window.deafen.is_active());
            if active.over.get() {
                rt::run(async move { engine.leave().await }).await;
                return;
            }
            if !engine.has_microphone() {
                active.window.microphone.set_sensitive(false);
                active.window.set_muted(ME, true);
                ui.toast("No microphone found. Others can't hear you.");
            }
            active.window.connected();
            if video {
                active.window.camera.set_active(true);
            }
            if active.dm && active.window.people() == 0 {
                active.window.set_status(Some(if active.someone_came.get() { "" } else { "Calling…" }));
                calls.no_answer_timer(&active);
            } else if active.window.people() == 0 {
                active.window.set_status(Some("Waiting for others…"));
            } else {
                active.window.set_status(None);
            }
            while let Ok(update) = updates.recv().await {
                if active.over.get() {
                    break;
                }
                calls.apply(&active, update);
            }
        });
    }

    fn camera_toggled(self: &Rc<Self>, active: &Rc<Active>, on: bool) {
        let Some(engine) = active.engine.borrow().clone() else {
            // Not connected yet: the button waits.
            if on {
                active.window.camera.set_active(false);
            }
            return;
        };
        let calls = self.clone();
        let active = active.clone();
        glib::spawn_future_local(async move {
            let result = rt::run(async move { engine.set_camera(on).await }).await;
            if let Err(error) = result {
                tracing::warn!("camera: {error:#}");
                if let Some(ui) = calls.ui() {
                    ui.toast(&error.to_string());
                }
                if on {
                    active.window.camera.set_active(false);
                }
            }
        });
    }

    fn screen_toggled(self: &Rc<Self>, active: &Rc<Active>, on: bool) {
        let Some(engine) = active.engine.borrow().clone() else {
            if on {
                active.window.screen.set_active(false);
            }
            return;
        };
        let calls = self.clone();
        let active = active.clone();
        glib::spawn_future_local(async move {
            let choice = if on {
                // Windows asks here; Linux's picker comes from the system.
                match screen::pick(&active.window.root).await {
                    Some(choice) => Some(choice),
                    None => {
                        active.window.screen.set_active(false);
                        return;
                    }
                }
            } else {
                None
            };
            let result = rt::run(async move { engine.set_screen(choice).await }).await;
            let Some(ui) = calls.ui() else { return };
            match result {
                Ok(false) if on => {
                    ui.toast("Sharing your screen without sound: couldn't record this computer's sound.")
                }
                Ok(_) => {}
                Err(error) => {
                    if error.downcast_ref::<engine::Cancelled>().is_none() {
                        tracing::warn!("screen share: {error:#}");
                        ui.toast(&format!("Couldn't share the screen: {error}"));
                    }
                    if on {
                        active.window.screen.set_active(false);
                    }
                }
            }
        });
    }

    fn no_answer_timer(self: &Rc<Self>, active: &Rc<Active>) {
        glib::timeout_add_seconds_local_once(
            NO_ANSWER_SECONDS,
            clone!(
                #[weak(rename_to = calls)]
                self,
                #[weak]
                active,
                move || {
                    if !active.over.get() && !active.someone_came.get() {
                        if let Some(ui) = calls.ui() {
                            ui.toast("No answer.");
                        }
                        calls.hang_up(None);
                    }
                }
            ),
        );
    }

    fn key_for(active: &Active, identity: &str) -> String {
        if *active.identity.borrow() == identity { ME.to_owned() } else { identity.to_owned() }
    }

    fn apply(self: &Rc<Self>, active: &Rc<Active>, update: Update) {
        let window = &active.window;
        match update {
            Update::Joined { identity, name } => {
                active.names.borrow_mut().insert(identity.clone(), name.clone());
                // Identities are "<user>:<device>".
                let user = identity.split_once(':').map_or(identity.as_str(), |(user, _)| user);
                let picture = self.ui().and_then(|ui| ui.picture(user));
                window.add_person(&identity, &name, picture.as_ref());
                active.someone_came.set(true);
                window.set_status(None);
            }
            Update::Left { identity } => {
                window.remove_person(&identity);
                if window.people() == 0 {
                    if active.dm {
                        if let Some(ui) = self.ui() {
                            ui.toast("Call ended.");
                        }
                        self.hang_up(None);
                    } else {
                        window.set_status(Some("Waiting for others…"));
                    }
                }
            }
            Update::Muted { identity, muted } => window.set_muted(&Self::key_for(active, &identity), muted),
            Update::Speaking { identities } => {
                let keys: Vec<String> = identities.iter().map(|identity| Self::key_for(active, identity)).collect();
                window.set_speaking(&keys);
            }
            Update::Encryption { identity, ok } => window.set_encryption(&Self::key_for(active, &identity), ok),
            Update::VideoStarted { identity, screen, slot } => {
                let name = active.names.borrow().get(&identity).cloned().unwrap_or_default();
                window.video_started(&Self::key_for(active, &identity), &name, screen, slot);
            }
            Update::VideoFrame { identity, screen } => window.video_frame(&Self::key_for(active, &identity), screen),
            Update::VideoStopped { identity, screen } => {
                window.video_stopped(&Self::key_for(active, &identity), screen)
            }
            Update::ScreenSound { identity, present } => window.set_screen_sound(&identity, present),
            Update::VideoPaused { identity, screen, paused } => {
                window.video_paused(&Self::key_for(active, &identity), screen, paused)
            }
            Update::CaptureEnded { screen, why } => {
                if let (Some(why), Some(ui)) = (why, self.ui()) {
                    ui.toast(why);
                }
                // The button's handler tidies up the rest.
                if screen {
                    window.screen.set_active(false);
                } else {
                    window.camera.set_active(false);
                }
            }
            Update::Reconnecting => window.set_status(Some("Reconnecting…")),
            Update::Reconnected => window.set_status(None),
            Update::Ended { reason } => {
                tracing::info!(%reason, "call disconnected");
                if let Some(ui) = self.ui() {
                    ui.toast("The call was disconnected.");
                }
                self.hang_up(None);
            }
        }
    }

    /// Leave the current call. In a DM, or as the last one in the room, end
    /// it so nobody keeps ringing.
    pub fn hang_up(self: &Rc<Self>, _reason: Option<&str>) {
        let Some(active) = self.active.borrow_mut().take() else { return };
        active.over.set(true);
        if let Some(ui) = self.ui() {
            ui.set_call(None);
        }
        let engine = active.engine.borrow_mut().take();
        let calls = self.clone();
        glib::spawn_future_local(async move {
            let alone = match engine {
                Some(engine) => {
                    let others = engine.others();
                    rt::run(async move { engine.leave().await }).await;
                    others == 0
                }
                None => true,
            };
            if active.dm || alone {
                calls.send_end(&active);
            }
        });
    }

    fn send_end(&self, active: &Active) {
        let (Some(ui), Some(call_id)) = (self.ui(), active.call_id.borrow().clone()) else { return };
        let (client, id) = (ui.client.clone(), active.conversation_id.clone());
        glib::spawn_future_local(async move {
            if let Err(error) = rt::run(async move { client.end_call(&id, &call_id, false).await }).await {
                tracing::warn!("couldn't send the end of the call: {error}");
            }
        });
    }

    /// Someone is calling.
    pub fn ring(self: &Rc<Self>, conversation_id: &str, call_id: &str, from_user_id: &str, video: bool) {
        let Some(ui) = self.ui() else { return };
        let caller = ui.client.person(from_user_id).map(|person| person.username).unwrap_or_else(|_| "Someone".into());
        let Ok(conversation) = ui.client.conversation(conversation_id) else { return };
        let heading = if conversation.kind == ConversationKind::Group {
            format!("{caller} in {}", conversation.title)
        } else {
            caller.clone()
        };
        if let Some(active) = self.active.borrow().as_ref() {
            if active.call_id.borrow().as_deref() != Some(call_id) {
                self.notify_missed(&ui, conversation_id, &format!("{heading} called while you were in a call"));
            }
            return;
        }
        self.stop_ringing(false);
        let kind = if video { "video call" } else { "call" };
        let dialog = adw::AlertDialog::new(Some(&heading), Some(&format!("Incoming {kind}")));
        dialog.add_responses(&[("decline", "Decline"), ("answer", "Answer")]);
        dialog.set_response_appearance("decline", adw::ResponseAppearance::Destructive);
        dialog.set_response_appearance("answer", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("answer"));
        dialog.set_close_response("decline");
        let (conversation, call) = (conversation_id.to_owned(), call_id.to_owned());
        dialog.connect_response(
            None,
            clone!(
                #[weak(rename_to = calls)]
                self,
                move |_, response| {
                    // Ignore the response of a dialog closed because ringing stopped.
                    let current = calls.ringing.borrow().as_ref().is_some_and(|ringing| ringing.call_id == call);
                    if !current {
                        return;
                    }
                    if response == "answer" {
                        calls.join(&conversation, &call);
                    } else {
                        calls.decline(&conversation, &call);
                    }
                }
            ),
        );
        ui.window.present();
        dialog.present(Some(&ui.window));

        let notification = gio::Notification::new(&heading);
        notification.set_body(Some(&format!("Incoming {kind}")));
        notification.set_priority(gio::NotificationPriority::Urgent);
        let target = format!("{conversation_id} {call_id}").to_variant();
        notification.add_button_with_target_value("Decline", "app.decline-call", Some(&target));
        notification.add_button_with_target_value("Answer", "app.answer-call", Some(&target));
        notification.set_default_action_and_target_value("app.open-conversation", Some(&conversation_id.to_variant()));
        ui.application.send_notification(Some("call"), &notification);

        let timeout = glib::timeout_add_seconds_local_once(
            RING_SECONDS,
            clone!(
                #[weak(rename_to = calls)]
                self,
                move || {
                    if let Some(ringing) = calls.ringing.borrow_mut().as_mut() {
                        ringing.timeout = None;
                    }
                    calls.stop_ringing(true);
                }
            ),
        );
        *self.ringing.borrow_mut() = Some(Ringing {
            conversation_id: conversation_id.to_owned(),
            call_id: call_id.to_owned(),
            caller: heading,
            video,
            dialog,
            _ringer: Ringer::start(),
            timeout: Some(timeout),
        });
    }

    /// Stop ringing; `missed` leaves a notification behind.
    fn stop_ringing(&self, missed: bool) {
        let Some(ringing) = self.ringing.borrow_mut().take() else { return };
        if let Some(timeout) = ringing.timeout {
            timeout.remove();
        }
        ringing.dialog.close();
        if let Some(ui) = self.ui() {
            ui.application.withdraw_notification("call");
            if missed {
                self.notify_missed(&ui, &ringing.conversation_id, &format!("Missed call from {}", ringing.caller));
            }
        }
    }

    fn notify_missed(&self, ui: &Ui, conversation_id: &str, text: &str) {
        let notification = gio::Notification::new(text);
        notification.set_default_action_and_target_value("app.open-conversation", Some(&conversation_id.to_variant()));
        ui.application.send_notification(Some(&format!("missed-{conversation_id}")), &notification);
    }

    pub fn decline(self: &Rc<Self>, conversation_id: &str, call_id: &str) {
        self.stop_ringing(false);
        let Some(ui) = self.ui() else { return };
        let (client, id, call) = (ui.client.clone(), conversation_id.to_owned(), call_id.to_owned());
        glib::spawn_future_local(async move {
            if let Err(error) = rt::run(async move { client.end_call(&id, &call, true).await }).await {
                tracing::warn!("couldn't decline the call: {error}");
            }
        });
    }

    /// The caller hung up (or, in a DM, the other side declined).
    pub fn ended(self: &Rc<Self>, conversation_id: &str, call_id: &str, declined: bool) {
        let rang = self.ringing.borrow().as_ref().is_some_and(|ringing| ringing.call_id == call_id);
        if rang {
            self.stop_ringing(true);
        }
        let empty = self.active.borrow().as_ref().is_some_and(|active| {
            active.conversation_id == conversation_id
                && active.call_id.borrow().as_deref() == Some(call_id)
                && active.window.people() == 0
        });
        if empty {
            if let Some(ui) = self.ui() {
                ui.toast(if declined { "Declined." } else { "Call ended." });
            }
            self.hang_up(None);
        }
    }

    /// Answered or declined on another of your devices.
    pub fn handled(&self, call_id: &str) {
        if self.ringing.borrow().as_ref().is_some_and(|ringing| ringing.call_id == call_id) {
            self.stop_ringing(false);
        }
    }

    pub fn in_call(&self) -> bool {
        self.active.borrow().is_some()
    }

    /// The conversation's keys changed: the call switches to the new key.
    pub fn epoch_changed(&self, conversation_id: &str) {
        let Some(ui) = self.ui() else { return };
        let active = self.active.borrow();
        let Some(active) = active.as_ref().filter(|active| active.conversation_id == conversation_id) else { return };
        let (Some(call_id), Some(engine)) = (active.call_id.borrow().clone(), active.engine.borrow().clone()) else {
            return;
        };
        match ui.client.call_key(conversation_id, &call_id) {
            Ok((key, index)) => engine.set_key(key, index),
            Err(error) => tracing::warn!("couldn't update the call key: {error}"),
        }
    }
}
