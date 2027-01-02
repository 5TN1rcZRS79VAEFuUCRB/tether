//! Calls: starting, ringing, answering and leaving them.
//!
//! One call at a time. The media lives in [`engine`] on the tokio runtime;
//! this side owns the window and decides when a call ends.

mod absent;
mod capture;
mod card;
pub mod engine;
pub mod hearing;
pub mod keys;
pub mod loud;
mod mixer;
mod network;
pub mod pixels;
#[cfg(target_os = "linux")]
mod portal;
pub mod priority;
pub mod ring;
mod screen;
mod stage;
mod view;
mod volume;

pub use view::{CallWindow, texture};

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::{Rc, Weak},
    sync::Arc,
    time::{Duration, Instant},
};

use adw::prelude::*;
use anyhow::Context as _;
use gtk::glib::{self, clone};
use tether_core::{
    Announcement, AnnouncementKind, CallJoin, ConversationKind, Person,
    call::absent::{Absent, Ringing as Rung},
};

use self::{
    absent::Away,
    card::Card,
    engine::{Connection, Engine, Switches, Update},
    ring::{Ringer, Sound},
    view::ME,
};
use crate::{dialogs, look::Whereabouts, memory, rt, ui::Ui};

/// How long an incoming call rings, and how long an outgoing one waits for an answer.
const RING_SECONDS: u32 = 45;
const NO_ANSWER_SECONDS: u32 = 60;
/// How long a DM's call waits for the other side when their connection drops:
/// their Tether tries for about this long to get back in.
const COME_BACK_SECONDS: u32 = 90;
/// They hung up, says the call server; Tether's own word for it follows.
const HUNG_UP_SECONDS: u32 = 5;
/// LiveKit's own reconnecting gets this long before Tether joins afresh; it
/// would try for a minute. It gives up at once when the server says that the
/// room is gone, as it is after the server was restarted.
const RECONNECT_FOR: Duration = Duration::from_secs(12);
/// How long to try joining again after losing the call.
const REJOIN_FOR: Duration = Duration::from_secs(90);
/// One try at joining takes no longer than this.
const REJOIN_TRY: Duration = Duration::from_secs(20);
/// Getting in the first time: no more tries after this.
const JOIN_FOR: Duration = Duration::from_secs(20);
/// How many seconds it's said in the window that a group has a call, and for
/// how many more after they were on that.
const TOLD_SECONDS: (u32, u32) = (9, 4);
/// Quitting in a call takes no longer than this.
const QUIT_WITHIN: Duration = Duration::from_millis(1_500);

pub struct Calls {
    ui: RefCell<Weak<Ui>>,
    active: RefCell<Option<Rc<Active>>>,
    ringing: RefCell<Option<Ringing>>,
    told: RefCell<Option<Told>>,
    /// Leaving, and telling the others: quitting waits for it.
    finishing: RefCell<Vec<tokio::task::JoinHandle<()>>>,
    /// Keys that work whatever has the keyboard, during a call.
    keys: RefCell<Option<keys::Held>>,
    /// Says that you left a call, and offers to go back.
    left: RefCell<Option<(String, adw::Toast)>>,
}

/// What the main window shows of a call.
#[derive(Clone)]
pub struct CallPage {
    pub window: Rc<CallWindow>,
    /// The conversation's.
    pub title: String,
    /// Its id.
    pub chat: String,
}

/// The call's buttons, for the keyboard.
#[derive(Clone, Copy)]
pub enum Press {
    Mute,
    Deafen,
    Camera,
    Share,
    Leave,
    FullScreen,
}

/// In a call's room, with what happens there.
type Connected = (Arc<Engine>, async_channel::Receiver<Update>);

struct Active {
    conversation_id: String,
    dm: bool,
    /// Joined a call that was there, rather than started one.
    joined: bool,
    /// This device is the one that started it, not finding one going on.
    started: Cell<bool>,
    call_id: RefCell<Option<String>>,
    /// This device's identity in the room.
    identity: RefCell<String>,
    engine: RefCell<Option<Arc<Engine>>>,
    switches: Arc<Switches>,
    window: Rc<CallWindow>,
    names: RefCell<HashMap<String, String>>,
    /// Who of the group is being rung.
    absent: RefCell<Absent>,
    /// Whom this device rang.
    wanted: RefCell<HashSet<String>>,
    /// Looks again who's still being rung.
    absent_timer: RefCell<Option<glib::SourceId>>,
    someone_came: Cell<bool>,
    over: Cell<bool>,
    /// Told when it's over, so that joining it stops.
    hung_up: Arc<tokio::sync::Notify>,
    /// The other side ended it: when they're gone from the room, that's it.
    ended: Cell<bool>,
    /// The connection was lost for good and this device is joining again.
    rejoining: Cell<bool>,
    /// Counts who comes and goes, so a wait for someone to come back knows
    /// that it's out of date.
    comings: Cell<u32>,
    /// When this device last got into the room.
    connected: Cell<Option<Instant>>,
    /// Heard while it rings at the other end.
    ringback: RefCell<Option<Ringer>>,
    /// The microphone was on when deafening muted it: undeafening turns it back on.
    mic_before_deafen: Cell<bool>,
    /// Says why others can't hear you, for as long as they can't.
    unheard: RefCell<Option<adw::Toast>>,
    /// Says that others can't see the game you share, until you stop.
    hidden: RefCell<Option<adw::Toast>>,
}

impl Active {
    /// Says why others can't hear you until they can again, or it's closed.
    fn say_unheard(&self, why: Option<(Rc<Ui>, &str)>) {
        let toast = why.map(|(ui, why)| {
            let toast = dialogs::toast(why);
            toast.set_button_label(Some("Settings"));
            toast.set_action_name(Some("app.sound"));
            toast.set_timeout(0);
            toast.set_priority(adw::ToastPriority::High);
            ui.add_toast(toast.clone());
            toast
        });
        if let Some(before) = self.unheard.replace(toast) {
            before.dismiss();
        }
    }

    /// Said once a share, and it stays: they're in the game just then.
    fn say_hidden(&self, ui: Option<Rc<Ui>>) {
        let mut hidden = self.hidden.borrow_mut();
        match ui {
            Some(ui) if hidden.is_none() => {
                let toast = dialogs::toast("Others can't see your game in full screen. Set it to borderless window.");
                toast.set_timeout(0);
                toast.set_priority(adw::ToastPriority::High);
                ui.add_toast(toast.clone());
                *hidden = Some(toast);
            }
            Some(_) => {}
            None => {
                if let Some(toast) = hidden.take() {
                    toast.dismiss();
                }
            }
        }
    }
}

struct Ringing {
    conversation_id: String,
    call_id: String,
    /// Who rang.
    caller: String,
    video: bool,
    /// There as long as this is.
    card: Card,
    _ringer: Option<Ringer>,
    timeout: Option<glib::SourceId>,
}

/// The window says that somebody started a call in a group.
struct Told {
    conversation_id: String,
    message_id: String,
    call_id: String,
    /// Who started it.
    caller: String,
    card: Card,
}

impl Calls {
    pub fn new() -> Rc<Self> {
        Rc::new(Self {
            ui: RefCell::default(),
            active: RefCell::default(),
            ringing: RefCell::default(),
            told: RefCell::default(),
            finishing: RefCell::default(),
            keys: RefCell::default(),
            left: RefCell::default(),
        })
    }

    pub fn attach(&self, ui: &Rc<Ui>) {
        *self.ui.borrow_mut() = Rc::downgrade(ui);
    }

    fn ui(&self) -> Option<Rc<Ui>> {
        self.ui.borrow().upgrade()
    }

    /// The sound settings changed; a call that's on follows.
    pub fn sound_changed(&self, change: crate::microphone::Change) {
        if change == crate::microphone::Change::Device {
            hearing::start();
        }
        let engine = self.active.borrow().as_ref().and_then(|active| active.engine.borrow().clone());
        if let Some(engine) = engine {
            rt::runtime().spawn_blocking(move || engine.sound_changed(change));
        }
    }

    /// Call everyone in a conversation.
    pub fn start(self: &Rc<Self>, conversation_id: &str, video: bool) {
        self.open(conversation_id, None, video, None);
    }

    /// Join a call someone started. Answering a video call turns your camera on.
    pub fn join(self: &Rc<Self>, conversation_id: &str, call_id: &str) {
        let video = self.ringing.borrow().as_ref().is_some_and(|ringing| ringing.call_id == call_id && ringing.video);
        self.join_with(conversation_id, call_id, video);
    }

    fn join_with(self: &Rc<Self>, conversation_id: &str, call_id: &str, video: bool) {
        // Whoever rang, or started it, goes into the call from there. Under a
        // large photo nobody would see them on their way.
        let from = |its: &str, caller: &str, card: &Card| {
            let ui = self.ui().filter(|ui| its == call_id && ui.viewer.borrow().is_none())?;
            Some((caller.to_owned(), card.leaves(&ui.pages)?))
        };
        let rang = self.ringing.borrow().as_ref().and_then(|rang| from(&rang.call_id, &rang.caller, &rang.card));
        let told = self.told.borrow().as_ref().and_then(|told| from(&told.call_id, &told.caller, &told.card));
        self.stop_ringing(false);
        self.open(conversation_id, Some(call_id.to_owned()), video, rang.or(told));
    }

    /// `from`: somebody who's in it, and where they are in the window so far.
    fn open(
        self: &Rc<Self>,
        conversation_id: &str,
        call_id: Option<String>,
        video: bool,
        from: Option<(String, Whereabouts)>,
    ) {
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
        volume::recall(&ui.client);
        let me = ui.client.account();
        self.told.take();
        let dm = conversation.kind == ConversationKind::Dm;
        let window = CallWindow::new(
            (&conversation.title, !dm),
            ui.picture_of(&conversation).as_ref(),
            &me.username,
            ui.picture(&me.user_id).as_ref(),
        );
        let active = Rc::new(Active {
            conversation_id: conversation_id.to_owned(),
            dm,
            joined: call_id.is_some(),
            started: Cell::default(),
            call_id: RefCell::new(call_id.clone()),
            identity: RefCell::default(),
            engine: RefCell::default(),
            switches: Arc::default(),
            window,
            names: RefCell::default(),
            absent: RefCell::default(),
            wanted: RefCell::default(),
            absent_timer: RefCell::default(),
            someone_came: Cell::new(false),
            over: Cell::new(false),
            hung_up: Arc::default(),
            ended: Cell::new(false),
            rejoining: Cell::new(false),
            comings: Cell::new(0),
            connected: Cell::new(None),
            ringback: RefCell::default(),
            mic_before_deafen: Cell::new(false),
            unheard: RefCell::default(),
            hidden: RefCell::default(),
        });
        match &call_id {
            Some(call_id) => {
                let known = ui.client.ongoing_calls().unwrap_or_default().remove(conversation_id);
                let known = known.filter(|call| call.call_id == *call_id).map(|call| call.people).unwrap_or_default();
                let there = match dm {
                    true => conversation.members.clone(),
                    false => who_is_there(&conversation.members, &known, from.as_ref().map(|(caller, _)| &**caller)),
                };
                active.window.joins(there.into_iter().map(|one| {
                    let picture = ui.picture(&one.user_id);
                    (one.user_id, one.username, picture)
                }));
            }
            None => active.window.set_status(Some(if dm { "Calling…" } else { WAITING })),
        }
        active.window.absent.connect_ring(clone!(
            #[weak(rename_to = calls)]
            self,
            #[weak]
            active,
            move |user_id| calls.ring_somebody(&active, user_id)
        ));
        // The chat with who's in the call, whichever was open when it rang.
        let chat = conversation_id.to_owned();
        active.window.chat.connect_clicked(clone!(
            #[weak]
            ui,
            move |_| {
                ui.view(&chat);
            }
        ));
        active.window.back.connect_clicked(clone!(
            #[weak]
            ui,
            move |_| ui.show_call()
        ));
        active.window.connect_volume(clone!(
            #[weak]
            active,
            #[weak]
            ui,
            move |identity, screen, level| {
                volume::set(identity, screen, level);
                if let Some(engine) = active.engine.borrow().as_ref() {
                    engine.volume_changed(identity, screen);
                }
                // For the next calls, once it stays like this.
                let identity = identity.to_owned();
                glib::timeout_add_local_once(Duration::from_millis(500), move || {
                    if volume::get(&identity, screen) == level {
                        volume::remember(&ui.client, &identity, screen);
                    }
                });
            }
        ));
        active.window.hang_up.connect_clicked(clone!(
            #[weak(rename_to = calls)]
            self,
            move |_| calls.leave()
        ));
        active.window.microphone.connect_toggled(clone!(
            #[weak]
            active,
            move |button| {
                active.switches.set_microphone(button.is_active());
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
                active.switches.set_deafened(deafened);
                if let Some(engine) = active.engine.borrow().as_ref() {
                    engine.deafened();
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
        // Before it's shown: the chat's own button says that this is in it.
        *self.active.borrow_mut() = Some(active.clone());
        let flight = from.and_then(|(caller, from)| active.window.flight(from, Some(&caller)));
        ui.set_call(
            Some(CallPage {
                window: active.window.clone(),
                title: conversation.title.clone(),
                chat: conversation_id.to_owned(),
            }),
            flight,
        );
        self.show_absent(&active);
        self.hold_keys();
        if let Some((_, toast)) = self.left.take() {
            toast.dismiss();
        }

        let calls = self.clone();
        let pressed = Instant::now();
        glib::spawn_future_local(async move {
            let mut started = None;
            if call_id.is_none() {
                let (client, id) = (ui.client.clone(), active.conversation_id.clone());
                let join = match rt::run(async move { client.start_call(&id, video).await }).await {
                    Ok(join) => join,
                    Err(error) => {
                        ui.toast(&format!("Couldn't start the call: {error}"));
                        calls.hang_up(None);
                        return;
                    }
                };
                *active.call_id.borrow_mut() = Some(join.call_id.clone());
                active.started.set(join.started);
                if active.over.get() {
                    // Hung up while setting up.
                    if active.dm || join.started {
                        calls.send_end(&active);
                    }
                    return;
                }
                started = Some(join);
            }
            let (engine, mut updates) = match calls.connect(&active, started).await {
                Ok(connected) => connected,
                Err(_) if active.over.get() => return,
                Err(error) => {
                    tracing::warn!("couldn't get into the call: {error:#}");
                    ui.toast(&match error.downcast_ref::<tether_core::Error>() {
                        Some(error) => format!("Couldn't join the call: {error}"),
                        None => "Couldn't get into the call. Check your connection.".to_owned(),
                    });
                    calls.hang_up(None);
                    return;
                }
            };
            if active.over.get() {
                rt::run(async move { engine.leave().await }).await;
                return;
            }
            tracing::info!("in the call after {} ms", pressed.elapsed().as_millis());
            *active.engine.borrow_mut() = Some(engine.clone());
            // Pressed just as it connected.
            engine.deafened();
            if !engine.has_microphone() {
                active.window.microphone.set_sensitive(false);
                active.window.set_muted(ME, true);
                ui.toast("No microphone found. Others can't hear you.");
            }
            active.window.connected(&engine.identities());
            active.connected.set(Some(Instant::now()));
            calls.watch_sizes(&active);
            Self::watch_microphone(&active);
            Self::watch_voices(&active);
            Self::watch_memory(&active);
            if video {
                active.window.camera.set_active(true);
            }
            if active.dm && engine.identities().is_empty() {
                if !active.joined {
                    *active.ringback.borrow_mut() = Ringer::start(Sound::Ringback);
                }
                calls.no_answer_timer(&active);
            }
            // Of whoever is there already it's told in a moment.
            if engine.identities().is_empty() {
                calls.show_status(&active);
            }
            calls.show_absent(&active);
            drop(engine);
            loop {
                let mut rejoin = false;
                let mut reconnecting: Option<Instant> = None;
                loop {
                    let update = match reconnecting {
                        None => updates.recv().await,
                        Some(since) => {
                            let left = RECONNECT_FOR.saturating_sub(since.elapsed());
                            match glib::future_with_timeout(left, updates.recv()).await {
                                Ok(update) => update,
                                Err(_) => {
                                    rejoin = true;
                                    break;
                                }
                            }
                        }
                    };
                    let Ok(update) = update else { break };
                    if active.over.get() {
                        return;
                    }
                    match update {
                        Update::Reconnecting => reconnecting = reconnecting.or(Some(Instant::now())),
                        Update::Reconnected => reconnecting = None,
                        _ => {}
                    }
                    if let Update::Ended { rejoin: worth_it } = update {
                        rejoin = worth_it;
                        break;
                    }
                    calls.apply(&active, update);
                }
                if active.over.get() {
                    return;
                }
                let again = if rejoin { calls.rejoin(&active).await } else { None };
                match again {
                    Some(again) => updates = again,
                    None if active.over.get() => return,
                    None => {
                        ui.toast("The call was disconnected.");
                        calls.hang_up(None);
                        return;
                    }
                }
            }
        });
    }

    /// Get into the call the first time, which takes more than one try on a
    /// bad connection.
    async fn connect(&self, active: &Rc<Active>, started: Option<CallJoin>) -> anyhow::Result<Connected> {
        let until = Instant::now() + JOIN_FOR;
        let mut join = started;
        let mut wait = 1;
        loop {
            let error = match self.try_joining(active, join.take()).await {
                Ok(connected) => return Ok(connected),
                Err(error) => error,
            };
            // "No" from the server stays "no".
            let refused = error.downcast_ref::<tether_core::Error>().is_some_and(|error| !error.is_temporary());
            if refused || active.over.get() || Instant::now() >= until {
                return Err(error);
            }
            tracing::info!("joining the call: {error:#}");
            glib::timeout_future_seconds(wait).await;
            if active.over.get() {
                return Err(error);
            }
            wait = (wait * 2).min(5);
        }
    }

    /// One go at getting into the call's room.
    async fn try_joining(&self, active: &Active, started: Option<CallJoin>) -> anyhow::Result<Connected> {
        let client = self.ui().context("the window is gone")?.client.clone();
        let id = active.conversation_id.clone();
        let call_id = active.call_id.borrow().clone().context("no call")?;
        let (switches, hung_up) = (active.switches.clone(), active.hung_up.clone());
        let (identity, connected) = rt::run(async move {
            let joining = tokio::time::timeout(REJOIN_TRY, async move {
                let join = match started {
                    Some(join) => join,
                    None => client.join_call(&id, &call_id).await?,
                };
                anyhow::Ok((join.identity.clone(), Engine::connect(&join, switches).await?))
            });
            tokio::select! {
                joined = joining => joined.unwrap_or_else(|_| Err(anyhow::anyhow!("it took too long"))),
                () = hung_up.notified() => Err(anyhow::anyhow!("hung up meanwhile")),
            }
        })
        .await?;
        *active.identity.borrow_mut() = identity;
        Ok(connected)
    }

    /// The connection was lost and LiveKit gave up on it: join the same call
    /// again with everything as it was, trying for a while. Meanwhile
    /// everyone stays on screen.
    async fn rejoin(self: &Rc<Self>, active: &Rc<Active>) -> Option<async_channel::Receiver<Update>> {
        tracing::info!("lost the call; joining it again");
        let until = Instant::now() + REJOIN_FOR;
        let window = &active.window;
        active.rejoining.set(true);
        self.show_status(active);
        let camera = window.camera.is_active();
        let old = active.engine.borrow_mut().take();
        // The microphone and camera are needed again; the screen goes on
        // being captured, or the system would ask again what to share.
        let share = match old {
            Some(old) => {
                rt::run(async move {
                    let share = old.keep_screen().await;
                    old.leave().await;
                    share
                })
                .await
            }
            None => None,
        };
        // With no engine, the buttons only change how they look.
        if window.screen.is_active() && share.is_none() {
            window.screen.set_active(false);
            if let Some(ui) = self.ui() {
                ui.toast("Screen sharing stopped: the call's connection was lost.");
            }
        }
        let mut wait = 1;
        let back = loop {
            if active.over.get() {
                break None;
            }
            match self.try_joining(active, None).await {
                Ok(connected) => break Some(connected),
                Err(error) => tracing::info!("joining the call again: {error:#}"),
            }
            if Instant::now() >= until {
                break None;
            }
            glib::timeout_future_seconds(wait).await;
            wait = (wait * 2).min(5);
        };
        let (engine, updates) = match back {
            Some(connected) if !active.over.get() => connected,
            back => {
                rt::run(async move {
                    if let Some((engine, _)) = back {
                        engine.leave().await;
                    }
                    if let Some(share) = share {
                        share.close().await;
                    }
                })
                .await;
                return None;
            }
        };
        tracing::info!("back in the call");
        engine.deafened();
        window.videos_stopped();
        let here = engine.identities();
        *active.engine.borrow_mut() = Some(engine.clone());
        active.connected.set(Some(Instant::now()));
        active.rejoining.set(false);
        for gone in window.identities().iter().filter(|identity| !here.contains(*identity)) {
            window.remove_person(gone);
        }
        if window.people() == 0 {
            self.nobody_left(active, false);
        } else {
            self.show_status(active);
        }
        self.show_absent(active);
        if camera {
            // Already on, so its handler has to hear of it again.
            window.camera.set_active(true);
            self.camera_toggled(active, true);
        }
        if let Some(share) = share {
            // Unless Stop was pressed meanwhile.
            let on = window.screen.is_active();
            let shared = rt::run(async move {
                if on {
                    return engine.carry_on_screen(share).await;
                }
                share.close().await;
                Ok(())
            })
            .await;
            if let Err(error) = shared {
                tracing::warn!("sharing the screen again: {error:#}");
                window.screen.set_active(false);
                if let Some(ui) = self.ui() {
                    ui.toast("Screen sharing stopped: the call's connection was lost.");
                }
            }
        }
        Some(updates)
    }

    /// The line under the tiles.
    fn show_status(&self, active: &Active) {
        let status = if active.rejoining.get() {
            Some("Connection lost. Joining again…")
        } else if active.window.people() > 0 {
            None
        } else if active.dm && active.someone_came.get() {
            Some("They lost their connection. Waiting for them…")
        } else if active.dm {
            Some(if active.joined { "Waiting for them…" } else { "Calling…" })
        } else {
            Some(WAITING)
        };
        active.window.set_status(status);
    }

    /// Show who of the group isn't in the call, as soon as it's known who is.
    fn show_absent(self: &Rc<Self>, active: &Rc<Active>) {
        if let Some(before) = active.absent_timer.take() {
            before.remove();
        }
        let known = !active.joined || active.connected.get().is_some();
        let Some(ui) = self.ui().filter(|_| known && !active.dm && !active.over.get()) else { return };
        let members = match ui.client.conversation(&active.conversation_id) {
            Ok(conversation) => conversation.members,
            Err(error) => return tracing::warn!("couldn't tell who isn't in the call: {error}"),
        };
        let there: HashSet<String> =
            active.window.identities().iter().map(|identity| user_of(identity).into()).collect();
        let (absent, now) = (active.absent.borrow(), Instant::now());
        let away = members.into_iter().filter(|member| !member.blocked && !there.contains(&member.user_id));
        let away = away.map(|member| Away {
            picture: ui.picture(&member.user_id),
            ringing: absent.of(&member.user_id, now),
            user_id: member.user_id,
            name: member.username,
        });
        active.window.show_absent(away.collect());
        // Heard until somebody's there.
        let rings = there.is_empty() && absent.rings(now) && active.connected.get().is_some();
        let mut ringback = active.ringback.borrow_mut();
        if !rings {
            ringback.take();
        } else if ringback.is_none() {
            *ringback = Ringer::start(Sound::Ringback);
        }
        if let Some(after) = absent.changes_in(now) {
            let look = clone!(
                #[weak(rename_to = calls)]
                self,
                #[weak]
                active,
                move || {
                    // It's gone by now, and can't be removed any more.
                    active.absent_timer.take();
                    calls.show_absent(&active);
                }
            );
            let timer = glib::timeout_add_local_once(after + Duration::from_millis(20), look);
            active.absent_timer.replace(Some(timer));
        }
    }

    /// Have it ring where somebody of the group is.
    fn ring_somebody(self: &Rc<Self>, active: &Rc<Active>, user_id: &str) {
        if !active.absent.borrow_mut().ring(user_id, Instant::now()) {
            return;
        }
        active.wanted.borrow_mut().insert(user_id.to_owned());
        self.show_absent(active);
        let (calls, active, user) = (self.clone(), active.clone(), user_id.to_owned());
        glib::spawn_future_local(async move {
            // Just started, it has no id yet.
            while active.call_id.borrow().is_none() && !active.over.get() {
                glib::timeout_future(Duration::from_millis(50)).await;
            }
            let Some(ui) = calls.ui().filter(|_| !active.over.get()) else { return };
            let Some(call) = active.call_id.borrow().clone() else { return };
            let (client, id, whom) = (ui.client.clone(), active.conversation_id.clone(), user.clone());
            if let Err(error) = rt::run(async move { client.ring(&id, &call, &whom).await }).await {
                let name = ui.client.person(&user).map_or_else(|_| "them".to_owned(), |person| person.username);
                ui.toast(&format!("Couldn't ring {name}: {error}"));
                active.absent.borrow_mut().stop(&user);
                calls.show_absent(&active);
            }
        });
    }

    /// The call this computer is in, if it's that one.
    fn in_this(&self, conversation_id: &str, call_id: &str) -> Option<Rc<Active>> {
        let active = self.active.borrow().clone()?;
        let this = active.conversation_id == conversation_id && active.call_id.borrow().as_deref() == Some(call_id);
        this.then_some(active)
    }

    /// Somebody else in the call rings them.
    pub fn rung(self: &Rc<Self>, conversation_id: &str, call_id: &str, user_ids: &[String]) {
        let Some(active) = self.in_this(conversation_id, call_id) else { return };
        for user in user_ids {
            active.absent.borrow_mut().ring(user, Instant::now());
        }
        self.show_absent(&active);
    }

    /// Whoever was rung doesn't want to join now.
    pub fn turned_down(self: &Rc<Self>, conversation_id: &str, call_id: &str, user_id: &str) {
        let Some(active) = self.in_this(conversation_id, call_id) else { return };
        active.absent.borrow_mut().turned_down(user_id, Instant::now());
        let declined = active.absent.borrow().of(user_id, Instant::now()) == Rung::TurnedDown;
        self.show_absent(&active);
        // It's below their face or in the list, if one of those can be seen.
        let unseen = declined && active.wanted.borrow_mut().remove(user_id) && !active.window.absent.is_seen();
        if let Some(ui) = self.ui().filter(|_| unseen)
            && let Ok(person) = ui.client.person(user_id)
        {
            ui.toast(&format!("{} declined.", person.username));
        }
    }

    /// Who's in the group, or how they look, has changed.
    pub fn people_changed(self: &Rc<Self>) {
        let active = self.active.borrow().clone();
        if let Some(active) = active {
            self.show_absent(&active);
        }
    }

    /// Everyone else is gone. A group's call goes on; a DM's is over if they
    /// hung up, but not when their connection dropped: they get a while to
    /// come back.
    fn nobody_left(self: &Rc<Self>, active: &Rc<Active>, hung_up: bool) {
        if !active.dm {
            return self.show_status(active);
        }
        if active.ended.get() {
            if let Some(ui) = self.ui() {
                ui.toast(&ended_text(active));
            }
            return self.hang_up(None);
        }
        if hung_up {
            active.window.hung_up();
        } else {
            self.show_status(active);
        }
        let coming = active.comings.get();
        glib::timeout_add_seconds_local_once(
            if hung_up { HUNG_UP_SECONDS } else { COME_BACK_SECONDS },
            clone!(
                #[weak(rename_to = calls)]
                self,
                #[weak]
                active,
                move || {
                    if active.over.get() || active.rejoining.get() || active.comings.get() != coming {
                        return;
                    }
                    if let Some(ui) = calls.ui() {
                        if hung_up {
                            ui.toast(&ended_text(&active));
                        } else {
                            ui.toast("Call ended: they didn't come back.");
                        }
                    }
                    calls.hang_up(None);
                }
            ),
        );
    }

    /// Keep asking for everyone's camera and screen in the size it's shown at.
    fn watch_sizes(&self, active: &Rc<Active>) {
        glib::timeout_add_local(
            view::LOOKS_EVERY,
            clone!(
                #[weak]
                active,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    if active.over.get() {
                        return glib::ControlFlow::Break;
                    }
                    active.window.look_for_screens();
                    if let Some(engine) = active.engine.borrow().as_ref() {
                        for identity in active.window.identities() {
                            for screen in [false, true] {
                                engine.set_shown_size(&identity, screen, active.window.shown_size(&identity, screen));
                            }
                        }
                    }
                    glib::ControlFlow::Continue
                }
            ),
        );
    }

    /// What pictures needed goes back to the computer every minute. With a
    /// shared screen that's more than the call itself takes.
    fn watch_memory(active: &Rc<Active>) {
        glib::timeout_add_seconds_local(
            60,
            clone!(
                #[weak]
                active,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    if active.over.get() {
                        return glib::ControlFlow::Break;
                    }
                    memory::give_back();
                    glib::ControlFlow::Continue
                }
            ),
        );
    }

    /// Tell someone whose microphone is silent. They'd wonder why nobody
    /// answers.
    fn watch_microphone(active: &Rc<Active>) {
        hearing::start();
        glib::timeout_add_seconds_local(
            1,
            clone!(
                #[weak]
                active,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    if active.over.get() {
                        return glib::ControlFlow::Break;
                    }
                    let microphone = &active.window.microphone;
                    let on = microphone.is_active() && microphone.is_sensitive();
                    if !on {
                        hearing::muted();
                    }
                    active.window.set_silent(on && hearing::silent());
                    glib::ControlFlow::Continue
                }
            ),
        );
    }

    /// The line trembles with everybody's voice, as they talk.
    fn watch_voices(active: &Rc<Active>) {
        glib::timeout_add_local(
            Duration::from_millis(20),
            clone!(
                #[weak]
                active,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    if active.over.get() {
                        return glib::ControlFlow::Break;
                    }
                    let window = &active.window;
                    if window.is_shown()
                        && let Some(engine) = active.engine.borrow().as_ref()
                    {
                        for identity in window.identities() {
                            window.set_loud(&identity, engine.loudness(&identity));
                        }
                        let on = window.microphone.is_active() && window.microphone.is_sensitive();
                        window.set_loud(ME, if on { engine.my_loudness() } else { 0.0 });
                    }
                    glib::ControlFlow::Continue
                }
            ),
        );
    }

    /// Someone came or went. Not for those already there on joining.
    fn chime(active: &Active, sound: Sound) {
        let settled = active.connected.get().is_some_and(|at| at.elapsed() > Duration::from_secs(2));
        if settled && !active.window.deafen.is_active() {
            ring::play(sound);
        }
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
        // On Windows it's asked here what to share, on Linux by the system
        // when the capture starts.
        active.window.set_asking_what_to_share(on);
        glib::spawn_future_local(async move {
            let choice = if on {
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
            active.window.set_asking_what_to_share(false);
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
                let user = user_of(&identity);
                let picture = self.ui().and_then(|ui| ui.picture(user));
                let new = !window.identities().contains(&identity);
                window.add_person(&identity, &name, picture.as_ref());
                active.someone_came.set(true);
                active.comings.set(active.comings.get() + 1);
                active.ringback.borrow_mut().take();
                active.absent.borrow_mut().stop(user);
                if new {
                    Self::chime(active, Sound::Joined);
                }
                self.show_status(active);
                self.show_absent(active);
            }
            Update::Left { identity, hung_up } => {
                window.remove_person(&identity);
                active.comings.set(active.comings.get() + 1);
                Self::chime(active, Sound::Left);
                if window.people() == 0 {
                    self.nobody_left(active, hung_up);
                }
                self.show_absent(active);
            }
            Update::Connection { identity, connection } => {
                window.set_connection(&Self::key_for(active, &identity), connection)
            }
            Update::Muted { identity, muted } => window.set_muted(&Self::key_for(active, &identity), muted),
            Update::Encryption { identity, ok } => window.set_encryption(&Self::key_for(active, &identity), ok),
            Update::VideoStarted { identity, screen, slot } => {
                let name = active.names.borrow().get(&identity).cloned().unwrap_or_default();
                window.video_started(&Self::key_for(active, &identity), &name, screen, slot);
            }
            Update::VideoFrame { identity, screen } => window.video_frame(&Self::key_for(active, &identity), screen),
            Update::VideoStopped { identity, screen } => {
                let whose = Self::key_for(active, &identity);
                window.video_stopped(&whose, screen);
                if screen && whose == ME {
                    active.say_hidden(None);
                }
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
            Update::ScreenHidden => active.say_hidden(self.ui()),
            Update::TooSlow(too_slow) => window.set_too_slow(too_slow),
            Update::Microphone { trouble } => {
                active.say_unheard(trouble.and_then(|trouble| Some((self.ui()?, trouble))));
            }
            Update::Reconnecting => window.set_status(Some("Reconnecting…")),
            Update::Reconnected => {
                window.set_connection(ME, Connection::Fine);
                self.show_status(active);
            }
            // Handled where the updates come in.
            Update::Ended { .. } => {}
        }
    }

    /// Leave because someone pressed it. If the others go on without them,
    /// it may have been a slip: there's a way back in.
    fn leave(self: &Rc<Self>) {
        let Some(active) = self.active.borrow().clone() else { return };
        let call_id = active.call_id.borrow().clone().filter(|_| !active.dm && active.window.people() > 0);
        self.hang_up(None);
        let (Some(call_id), Some(ui)) = (call_id, self.ui()) else { return };
        let conversation_id = active.conversation_id.clone();
        let toast = adw::Toast::builder().title("You left the call").button_label("Join Again").timeout(8).build();
        toast.connect_button_clicked(clone!(
            #[weak(rename_to = calls)]
            self,
            #[to_owned]
            call_id,
            move |_| calls.join(&conversation_id, &call_id)
        ));
        self.left.replace(Some((call_id, toast.clone())));
        ui.add_toast(toast);
    }

    /// Leave the current call. In a DM, or as the last one in the room, end
    /// it so nobody keeps ringing.
    pub fn hang_up(self: &Rc<Self>, _reason: Option<&str>) {
        let Some(active) = self.active.borrow_mut().take() else { return };
        active.over.set(true);
        active.hung_up.notify_one();
        active.ringback.borrow_mut().take();
        if let Some(timer) = active.absent_timer.take() {
            timer.remove();
        }
        active.say_unheard(None);
        active.say_hidden(None);
        self.let_go_of_keys();
        // By what's on screen: while reconnecting, the room itself is empty.
        // Who never got into someone else's call can't tell who's there.
        let alone = active.window.people() == 0 && (active.started.get() || active.connected.get().is_some());
        if let Some(ui) = self.ui() {
            let window = active.window.clone();
            active.window.leave(move || ui.call_over(&window));
        }
        if let Some(engine) = active.engine.borrow_mut().take() {
            self.finish(async move { engine.leave().await });
        }
        if active.dm || alone {
            self.send_end(&active);
        } else if let Some(ui) = self.ui() {
            ui.client.left_call(&active.conversation_id);
        }
        // By then it has let go of everything.
        glib::timeout_add_seconds_local_once(10, memory::give_back);
    }

    fn send_end(&self, active: &Active) {
        let (Some(ui), Some(call_id)) = (self.ui(), active.call_id.borrow().clone()) else { return };
        let (client, id) = (ui.client.clone(), active.conversation_id.clone());
        self.finish(async move {
            if let Err(error) = client.end_call(&id, &call_id, false).await {
                tracing::warn!("couldn't send the end of the call: {error}");
            }
        });
    }

    /// Something that's left to do for a call that's over.
    fn finish(&self, what: impl Future<Output = ()> + Send + 'static) {
        let mut finishing = self.finishing.borrow_mut();
        finishing.retain(|task| !task.is_finished());
        finishing.push(rt::runtime().spawn(what));
    }

    /// Tether quits, and nothing runs after this: leave the call now. The
    /// others would see someone sitting there for half a minute, and a call
    /// that nobody answered would ring on.
    pub fn quit(self: &Rc<Self>) {
        self.stop_ringing(false);
        self.hang_up(None);
        let finishing = self.finishing.take();
        if finishing.is_empty() {
            return;
        }
        rt::runtime().block_on(async {
            let all = async {
                for task in finishing {
                    let _ = task.await;
                }
            };
            if tokio::time::timeout(QUIT_WITHIN, all).await.is_err() {
                tracing::info!("no time to leave the call properly");
            }
        });
    }

    /// Somebody started a call in a group: say so in the window, for a while.
    /// `false`: this isn't the moment, or there's none to join.
    pub fn tell(self: &Rc<Self>, announcement: &Announcement) -> bool {
        let Announcement { conversation_id, id, kind: AnnouncementKind::CallStarted { video }, .. } = announcement
        else {
            return false;
        };
        let Some(ui) = self.ui().filter(|_| !self.busy()) else { return false };
        if ui.window.visible_dialog().is_some() || crate::notify::quiet().is_some() {
            return false;
        }
        // The settings may keep the names from what's outside the window.
        let Ok(Some(message)) = ui.client.message(conversation_id, id) else { return false };
        let Ok(conversation) = ui.client.conversation(conversation_id) else { return false };
        let Some(call_id) = ui.client.ongoing_calls().unwrap_or_default().remove(conversation_id) else { return false };
        let call_id = call_id.call_id;
        let picture = ui.picture(&message.sender_user_id);
        let card = Card::started(&ui, &message.sender_username, &conversation.title, picture.as_ref(), *video);
        for (join, _) in &card.answer {
            join.connect_clicked(clone!(
                #[weak(rename_to = calls)]
                self,
                #[to_owned]
                conversation_id,
                #[to_owned]
                call_id,
                move |_| calls.join(&conversation_id, &call_id)
            ));
        }
        card.decline.connect_clicked(clone!(
            #[weak(rename_to = calls)]
            self,
            move |_| {
                calls.told.take();
            }
        ));
        let left = Cell::new(TOLD_SECONDS.0);
        glib::timeout_add_seconds_local(
            1,
            clone!(
                #[weak(rename_to = calls)]
                self,
                #[to_owned]
                call_id,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    let ours = |told: &Told| (told.call_id == call_id).then(|| told.card.is_in_use());
                    let Some(in_use) = calls.told.borrow().as_ref().and_then(ours) else {
                        return glib::ControlFlow::Break;
                    };
                    left.set(if in_use { left.get().max(TOLD_SECONDS.1) } else { left.get() - 1 });
                    if left.get() > 0 {
                        return glib::ControlFlow::Continue;
                    }
                    calls.told.take();
                    glib::ControlFlow::Break
                }
            ),
        );
        let (conversation_id, message_id, caller) = (conversation_id.clone(), id.clone(), message.sender_user_id);
        self.told.replace(Some(Told { conversation_id, message_id, call_id, caller, card }));
        true
    }

    /// That's over (`message_id`), or they've seen the chat it's in.
    pub fn untell(&self, conversation_id: &str, message_id: Option<&str>) {
        let gone = self.told.borrow_mut().take_if(|told| {
            told.conversation_id == conversation_id && message_id.is_none_or(|message| told.message_id == message)
        });
        drop(gone);
    }

    /// Someone is calling.
    pub fn ring(self: &Rc<Self>, conversation_id: &str, call_id: &str, from_user_id: &str, video: bool) {
        let Some(ui) = self.ui() else { return };
        let caller = ui.client.person(from_user_id).map(|person| person.username).unwrap_or_else(|_| "Someone".into());
        let Ok(conversation) = ui.client.conversation(conversation_id) else { return };
        let group = (conversation.kind == ConversationKind::Group).then_some(conversation.title.as_str());
        let heading = group.map_or_else(|| caller.clone(), |group| format!("{caller} in {group}"));
        if let Some(active) = self.active.borrow().as_ref() {
            // Calling each other at once makes one call of it (`start_call`).
            let same = match active.call_id.borrow().as_deref() {
                Some(active) => active == call_id,
                None => active.conversation_id == conversation_id,
            };
            if !same {
                ui.notifications.missed_call(&ui, conversation_id, "Called while you were in a call", video);
            }
            return;
        }
        self.stop_ringing(false);
        self.told.take();
        let picture = ui.picture(from_user_id);
        let card = Card::new(&ui, &caller, group, picture.as_ref(), video);
        for (button, with_camera) in &card.answer {
            let with_camera = *with_camera;
            button.connect_clicked(clone!(
                #[weak(rename_to = calls)]
                self,
                #[to_owned]
                conversation_id,
                #[to_owned]
                call_id,
                move |_| calls.join_with(&conversation_id, &call_id, with_camera)
            ));
        }
        card.decline.connect_clicked(clone!(
            #[weak(rename_to = calls)]
            self,
            #[to_owned]
            conversation_id,
            #[to_owned]
            call_id,
            move |_| calls.decline(&conversation_id, &call_id)
        ));
        // The window doesn't come up by itself: whoever is typing elsewhere
        // would answer with their next Enter.
        let quiet = crate::notify::quiet().is_some();
        if !ui.window.is_active() && !quiet {
            ui.notifications.ringing(&ui, conversation_id, call_id, from_user_id, &heading, video);
        }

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
            caller: from_user_id.to_owned(),
            video,
            card,
            _ringer: (!quiet).then(|| Ringer::start(Sound::Ring)).flatten(),
            timeout: Some(timeout),
        });
    }

    /// Stop ringing; `missed` leaves a notification behind.
    fn stop_ringing(&self, missed: bool) {
        let Some(ringing) = self.ringing.borrow_mut().take() else { return };
        if let Some(timeout) = ringing.timeout {
            timeout.remove();
        }
        if let Some(ui) = self.ui() {
            ui.notifications.stop_ringing();
            if missed {
                let text = if ringing.video { "Missed video call" } else { "Missed call" };
                ui.notifications.missed_call(&ui, &ringing.conversation_id, text, ringing.video);
            }
        }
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
        if let Some((_, toast)) = self.left.borrow_mut().take_if(|(left, _)| left == call_id) {
            toast.dismiss();
        }
        let text = self.active.borrow().as_ref().map(|active| ended_text(active)).unwrap_or_default();
        let empty = self.active.borrow().as_ref().is_some_and(|active| {
            let this = active.conversation_id == conversation_id && active.call_id.borrow().as_deref() == Some(call_id);
            if this {
                active.ended.set(true);
            }
            this && (active.window.people() == 0 || (active.dm && active.rejoining.get()))
        });
        if empty {
            if let Some(ui) = self.ui() {
                ui.toast(if declined { "Declined." } else { &text });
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

    /// A keyboard shortcut; does nothing without a call.
    pub fn press(self: &Rc<Self>, press: Press) {
        let Some(active) = self.active.borrow().clone() else { return };
        let window = &active.window;
        let toggle = |button: &gtk::ToggleButton| {
            if button.is_sensitive() {
                button.set_active(!button.is_active());
            }
        };
        match press {
            Press::Mute => toggle(&window.microphone),
            Press::Deafen => toggle(&window.deafen),
            Press::Camera => toggle(&window.camera),
            Press::Share => toggle(&window.screen),
            Press::Leave => self.leave(),
            Press::FullScreen if window.root.is_mapped() => window.full_screen_pressed(),
            Press::FullScreen => {}
        }
    }

    /// In a call, or someone's calling.
    pub fn busy(&self) -> bool {
        self.in_call() || self.ringing.borrow().is_some()
    }

    /// During a call, take the keys that work everywhere, if they're wanted.
    pub fn hold_keys(self: &Rc<Self>) {
        self.let_go_of_keys();
        if !self.in_call() || !keys::wanted() {
            return;
        }
        let (pressed, presses) = async_channel::unbounded();
        *self.keys.borrow_mut() = Some(keys::hold(pressed));
        let calls = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            while let Ok(press) = presses.recv().await {
                let Some(calls) = calls.upgrade() else { break };
                calls.pressed_anywhere(press);
            }
        });
    }

    pub fn let_go_of_keys(&self) {
        self.keys.take();
    }

    /// Pressed with a game in front, most likely: a sound says that it worked.
    fn pressed_anywhere(self: &Rc<Self>, press: Press) {
        self.press(press);
        let Some(active) = self.active.borrow().clone() else { return };
        let window = &active.window;
        ring::play(match press {
            Press::Deafen if window.deafen.is_active() => Sound::Deafened,
            Press::Deafen => Sound::Undeafened,
            _ if window.microphone.is_active() => Sound::Unmuted,
            _ => Sound::Muted,
        });
    }

    pub fn in_call(&self) -> bool {
        self.active.borrow().is_some()
    }

    /// The conversation of the call this computer is in.
    pub fn joined(&self) -> Option<String> {
        self.active.borrow().as_ref().map(|active| active.conversation_id.clone())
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

/// What a group's call says while nobody else is in it.
const WAITING: &str = "Waiting for others…";

/// Identities are "<user>:<device>".
fn user_of(identity: &str) -> &str {
    identity.split_once(':').map_or(identity, |(user, _)| user)
}

/// Who of a group's members is in its call already: those who are known to be,
/// and whoever rang from there.
fn who_is_there(members: &[Person], known: &[Person], rang: Option<&str>) -> Vec<Person> {
    // You may be in it as well, with another device.
    let there = known.iter().filter(|one| members.iter().any(|member| member.user_id == one.user_id));
    let caller = members
        .iter()
        .filter(|member| Some(&*member.user_id) == rang && !known.iter().any(|one| one.user_id == member.user_id));
    caller.chain(there).cloned().collect()
}

/// "Call ended", and how long it was if anyone came.
fn ended_text(active: &Active) -> String {
    match active.window.clock().filter(|_| active.someone_came.get()) {
        Some(clock) => format!("Call ended · {clock}"),
        None => "Call ended.".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(name: &str) -> Person {
        Person {
            user_id: format!("id-{name}"),
            username: name.to_owned(),
            verified: false,
            key_changed: false,
            contact: true,
            blocked: false,
        }
    }

    #[test]
    fn whoever_rang_is_in_it() {
        let people = |names: &[&str]| names.iter().map(|name| person(name)).collect::<Vec<_>>();
        let there = |known: &[&str], rang: Option<&str>| {
            let rang = rang.map(|name| format!("id-{name}"));
            let there = who_is_there(&people(&["jonas", "mira", "theo"]), &people(known), rang.as_deref());
            there.into_iter().map(|one| one.username).collect::<Vec<_>>()
        };
        assert_eq!(there(&["mira", "theo"], None), ["mira", "theo"]);
        // Not everybody has got round to telling the server.
        assert_eq!(there(&[], Some("mira")), ["mira"]);
        assert_eq!(there(&["theo"], Some("mira")), ["mira", "theo"]);
        assert_eq!(there(&["theo", "mira"], Some("mira")), ["theo", "mira"]);
        // You, with another device, and somebody who isn't in the group any more.
        assert_eq!(there(&["robin", "mira"], None), ["mira"]);
        assert_eq!(there(&[], Some("robin")), [""; 0]);
    }
}
