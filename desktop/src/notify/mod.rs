//! Notifications: what Tether shows outside its window.
//!
//! What's worth one, and what it says, is up to the core. This keeps one per
//! chat with its last few messages, puts people's pictures on them, and
//! takes them back once they're read. How they get on screen is up to the
//! system: D-Bus on Linux (linux.rs), toasts on Windows (windows.rs).

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

use gtk::{gdk, glib, glib::clone, prelude::*};
use tether_core::{Announcement, AnnouncementKind, Attachment, Client, ConversationKind, NotificationContent};

use crate::{call::ring, pictures, rt, ui::Ui};

mod settings;
pub use settings::{UNTIL_TURNED_OFF, page as settings_page, quiet, set_quiet};

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod system;
#[cfg(windows)]
#[path = "windows.rs"]
mod system;

/// Messages a chat's notification shows.
const LINES: usize = 4;
const LINES_WITH_PHOTO: usize = 2;
/// Of each of them. The rest is a click away.
const LINE_LENGTH: usize = 280;
/// Messages this close together are shown in one go.
const TOGETHER: Duration = Duration::from_millis(150);
/// How long a photo may hold its notification up: putting it in later makes
/// some desktops pop the whole thing up again.
const PHOTO_WAIT: Duration = Duration::from_millis(2_500);
/// No second sound within this.
const QUIET: Duration = Duration::from_secs(3);
/// About how long they stay up. One that was edited after that changes in
/// the list with the next message, instead of popping up for it.
const UP: Duration = Duration::from_secs(8);
/// Photos larger than this aren't fetched just for a notification.
const PHOTO_LIMIT: u64 = 25_000_000;
/// What the core says of one without a caption.
const PHOTO: &str = "📷 Photo";
/// Stands for the chat when the settings say to show none.
const HIDDEN: &str = "hidden";

/// One notification, as the system gets to show it.
#[derive(Clone)]
pub struct Card {
    /// The next one with the same takes its place.
    tag: String,
    kind: Kind,
    title: String,
    /// Who (in a group) and what.
    lines: Vec<(Option<String>, String)>,
    face: Option<gdk::Texture>,
    photo: Option<gdk::Texture>,
    /// Clicking it.
    open: Press,
    buttons: Vec<(&'static str, Press)>,
    /// The chat its reply box writes to, and what it's called.
    reply: Option<(String, String)>,
    /// Not just what's up already, put differently.
    news: bool,
    sound: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Message,
    Reaction,
    /// It rings; stays up until that's over.
    Call,
    /// Somebody started one in a group, for whoever wants to join.
    CallStarted,
    MissedCall,
    /// About Tether itself.
    Tether,
}

/// What someone can do with one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
    Show,
    Open(String),
    Read(String),
    Reply { conversation: String, text: String },
    Call { conversation: String, video: bool },
    Answer { conversation: String, call: String },
    Decline { conversation: String, call: String },
    // The call that's going on there.
    Join(String),
}

/// What the system says of them.
pub(crate) enum Happened {
    Pressed {
        press: Press,
        /// Lets the window come to the front (Wayland).
        token: Option<String>,
    },
    /// Swiped or closed by someone.
    Dismissed(String),
    /// The system doesn't show it: notifications are off, or it has none.
    NotShown(String),
    /// It's up, and the system leaves the sound to us.
    Chime,
}

/// What the system is asked to do.
enum Order {
    Show(Box<Card>),
    Close(String),
    /// Unread messages, for the icon (Windows: see taskbar.rs).
    #[cfg_attr(windows, allow(dead_code))]
    Count(u32),
    /// Tether quits: take them all away, and say when that's done.
    CloseAll(std::sync::mpsc::Sender<()>),
}

struct Chat {
    title: String,
    group: bool,
    can_reply: bool,
    face: Option<gdk::Texture>,
    lines: Vec<Line>,
    /// Not shown as it is now.
    changed: bool,
    /// Something in it hasn't made a sound yet.
    news: bool,
    /// And that's meant for you: an answer, or your @name.
    for_you: bool,
    shown: Option<Instant>,
}

struct Line {
    id: String,
    conversation: String,
    sender: Option<String>,
    text: String,
    photo: Option<gdk::Texture>,
}

struct Missed {
    times: usize,
    /// Reading the chat elsewhere takes it away. Not if it was read already
    /// when the call came.
    unread: bool,
}

pub struct Notifications {
    orders: tokio::sync::mpsc::UnboundedSender<Order>,
    chats: RefCell<HashMap<String, Chat>>,
    /// By conversation.
    missed: RefCell<HashMap<String, Missed>>,
    /// Their tags, and the conversation each is from.
    reactions: RefCell<HashMap<String, String>>,
    /// Calls to join: by conversation, the message about each.
    calls: RefCell<HashMap<String, String>>,
    /// Photos on their way here.
    fetching: Cell<usize>,
    waiting: Cell<bool>,
    alerted: Cell<Option<Instant>>,
    counted: Cell<Option<u32>>,
}

impl Notifications {
    /// What people do with them comes out of the channel.
    pub(crate) fn start() -> (Self, async_channel::Receiver<Happened>) {
        let (happened, received) = async_channel::unbounded();
        let (orders, taken) = tokio::sync::mpsc::unbounded_channel();
        system::start(taken, happened);
        let new = Self {
            orders,
            chats: RefCell::default(),
            missed: RefCell::default(),
            reactions: RefCell::default(),
            calls: RefCell::default(),
            fetching: Cell::new(0),
            waiting: Cell::new(false),
            alerted: Cell::new(None),
            counted: Cell::new(None),
        };
        (new, received)
    }

    fn order(&self, order: Order) {
        // Only fails once Tether is quitting.
        let _ = self.orders.send(order);
    }

    fn show(&self, card: Card) {
        self.order(Order::Show(Box::new(card)));
    }

    fn close(&self, tag: String) {
        self.order(Order::Close(tag));
    }

    /// One sound for what comes at once, and none into a call: the others
    /// would hear it. While a game or a film has the whole screen, only for
    /// what's meant for you.
    fn may_sound(&self, ui: &Ui, for_you: bool) -> bool {
        let quiet = self.alerted.get().is_some_and(|at| at.elapsed() < QUIET);
        let sound = settings::sound() && !quiet && !ui.calls.in_call() && (for_you || !system::something_full_screen());
        if sound {
            self.alerted.set(Some(Instant::now()));
        }
        sound
    }

    /// Something new, as the core tells it.
    pub fn announce(&self, ui: &Rc<Ui>, announcement: Announcement) {
        // It's unread in the list, and that's all.
        if quiet().is_some() {
            return;
        }
        let hidden = announcement.sender_user_id.is_empty();
        match announcement.kind {
            AnnouncementKind::MissedCall { video } => {
                self.missed_call(ui, &announcement.conversation_id, &announcement.text, video)
            }
            AnnouncementKind::Reaction if !hidden => self.reaction(ui, &announcement),
            AnnouncementKind::NotSent => self.not_sent(ui, &announcement),
            // In another one, there's no joining it: like a message, then.
            AnnouncementKind::CallStarted { .. } if !hidden && !ui.calls.busy() => self.call_started(ui, &announcement),
            _ => self.message(ui, announcement, hidden),
        }
    }

    fn message(&self, ui: &Rc<Ui>, announcement: Announcement, hidden: bool) {
        let key = if hidden { HIDDEN } else { &announcement.conversation_id };
        {
            let mut chats = self.chats.borrow_mut();
            let chat = chats.entry(key.to_owned()).or_insert_with(|| Chat {
                title: String::new(),
                group: false,
                can_reply: false,
                face: None,
                lines: Vec::new(),
                changed: false,
                news: false,
                for_you: false,
                shown: None,
            });
            chat.title.clone_from(&announcement.title);
            chat.group = announcement.group;
            chat.can_reply = announcement.can_reply;
            chat.face = (!hidden).then(|| face_of(ui, &announcement)).flatten();
            chat.lines.retain(|line| line.id != announcement.id);
            chat.lines.push(line_of(&announcement));
            let more = chat.lines.len().saturating_sub(if hidden { usize::MAX } else { LINES });
            chat.lines.drain(..more);
            chat.changed = true;
            chat.news = true;
            chat.for_you |= announcement.mention;
        }
        match announcement.picture {
            Some(photo) if photo.size <= PHOTO_LIMIT => {
                self.fetch(ui, announcement.conversation_id, announcement.id, photo)
            }
            _ => {}
        }
        self.show_soon(ui, TOGETHER);
    }

    /// Get a photo to show with its message.
    fn fetch(&self, ui: &Rc<Ui>, conversation: String, id: String, photo: Attachment) {
        self.fetching.set(self.fetching.get() + 1);
        let client = ui.client.clone();
        glib::spawn_future_local(clone!(
            #[weak]
            ui,
            async move {
                let fetched = rt::run(async move {
                    let bytes = client.download_attachment(&photo).await.map_err(|error| error.to_string())?;
                    pictures::smaller(&glib::Bytes::from_owned(bytes)).map_err(|error| error.to_string())
                });
                let fetched = fetched.await;
                let this = &ui.notifications;
                this.fetching.set(this.fetching.get() - 1);
                match fetched {
                    Ok(photo) => this.change_line(&conversation, &id, |line| line.photo = Some(pictures::small(photo))),
                    Err(error) => tracing::info!("no photo for a notification: {error}"),
                }
                this.show_soon(&ui, Duration::ZERO);
            }
        ));
    }

    fn change_line(&self, conversation: &str, id: &str, change: impl FnOnce(&mut Line)) {
        let mut chats = self.chats.borrow_mut();
        let Some(chat) = chats.get_mut(conversation) else { return };
        if let Some(line) = chat.lines.iter_mut().find(|line| line.id == id) {
            change(line);
            // Later, it shows with the next message.
            chat.changed |= chat.shown.is_none_or(|at| at.elapsed() < UP);
        }
    }

    /// A message was edited.
    pub fn change(&self, ui: &Rc<Ui>, announcement: &Announcement) {
        self.change_line(&announcement.conversation_id, &announcement.id, |line| {
            *line = Line { photo: line.photo.take(), ..line_of(announcement) };
        });
        self.show_soon(ui, TOGETHER);
    }

    /// A message was deleted, or a reaction taken back.
    pub fn withdraw(&self, ui: &Rc<Ui>, conversation: &str, id: &str) {
        let tag = reaction_tag(conversation, id);
        if self.reactions.borrow_mut().remove(&tag).is_some() {
            self.close(tag);
        }
        if self.calls.borrow().get(conversation).is_some_and(|message| message == id) {
            self.calls.borrow_mut().remove(conversation);
            self.close(call_tag(conversation));
        }
        self.remove(|line| line.conversation == conversation && line.id == id);
        self.show_soon(ui, TOGETHER);
    }

    /// The chat is on screen: nothing about it is news any more.
    pub fn read(&self, ui: &Rc<Ui>, conversation: &str) {
        self.remove(|line| line.conversation == conversation);
        if self.missed.borrow_mut().remove(conversation).is_some() {
            self.close(missed_tag(conversation));
        }
        if self.calls.borrow_mut().remove(conversation).is_some() {
            self.close(call_tag(conversation));
        }
        self.reactions.borrow_mut().retain(|tag, from| {
            let read = from == conversation;
            if read {
                self.close(tag.clone());
            }
            !read
        });
        self.show_soon(ui, TOGETHER);
    }

    /// Something is up that nobody has looked at yet.
    pub fn any(&self) -> bool {
        let calls = [self.missed.borrow().is_empty(), self.calls.borrow().is_empty()] != [true; 2];
        calls || !(self.chats.borrow().is_empty() && self.reactions.borrow().is_empty())
    }

    /// Chats read on another device: their notifications here are old news.
    pub fn read_elsewhere(&self, ui: &Rc<Ui>) {
        if self.chats.borrow().is_empty() && self.missed.borrow().is_empty() && self.calls.borrow().is_empty() {
            return;
        }
        let read = |id: &str| ui.client.conversation(id).is_ok_and(|conversation| conversation.unread == 0);
        self.remove(|line| read(&line.conversation));
        self.missed.borrow_mut().retain(|conversation, missed| {
            let gone = missed.unread && read(conversation);
            if gone {
                self.close(missed_tag(conversation));
            }
            !gone
        });
        self.calls.borrow_mut().retain(|conversation, _| {
            let gone = read(conversation);
            if gone {
                self.close(call_tag(conversation));
            }
            !gone
        });
        self.show_soon(ui, TOGETHER);
    }

    /// The settings changed: what's up may show what it shouldn't any more.
    fn forget(&self) {
        self.remove(|_| true);
        for (tag, _) in self.reactions.borrow_mut().drain() {
            self.close(tag);
        }
        for (conversation, _) in self.missed.borrow_mut().drain() {
            self.close(missed_tag(&conversation));
        }
        for (conversation, _) in self.calls.borrow_mut().drain() {
            self.close(call_tag(&conversation));
        }
    }

    fn dismissed(&self, tag: &str) {
        self.chats.borrow_mut().remove(tag);
        self.reactions.borrow_mut().remove(tag);
        self.missed.borrow_mut().retain(|conversation, _| missed_tag(conversation) != tag);
        self.calls.borrow_mut().retain(|conversation, _| call_tag(conversation) != tag);
    }

    fn remove(&self, which: impl Fn(&Line) -> bool) {
        self.chats.borrow_mut().retain(|key, chat| {
            let before = chat.lines.len();
            chat.lines.retain(|line| !which(line));
            chat.changed |= chat.lines.len() < before;
            if chat.lines.is_empty() {
                self.close(key.clone());
            }
            !chat.lines.is_empty()
        });
    }

    /// Show what changed, once what comes along with it is here too.
    fn show_soon(&self, ui: &Rc<Ui>, after: Duration) {
        if !self.chats.borrow().values().any(|chat| chat.changed) || self.waiting.replace(true) {
            return;
        }
        let ui = Rc::downgrade(ui);
        let started = Instant::now();
        glib::spawn_future_local(async move {
            glib::timeout_future(after).await;
            loop {
                let Some(ui) = ui.upgrade() else { return };
                let this = &ui.notifications;
                if this.fetching.get() == 0 || started.elapsed() >= PHOTO_WAIT {
                    this.waiting.set(false);
                    return this.show_changed(&ui);
                }
                drop(ui);
                glib::timeout_future(Duration::from_millis(50)).await;
            }
        });
    }

    fn show_changed(&self, ui: &Ui) {
        for (key, chat) in self.chats.borrow_mut().iter_mut().filter(|(_, chat)| chat.changed) {
            let news = std::mem::take(&mut chat.news);
            let for_you = std::mem::take(&mut chat.for_you);
            chat.changed = false;
            chat.shown = Some(Instant::now());
            self.show(Card { news, sound: news && self.may_sound(ui, for_you), ..chat.card(key) });
        }
    }

    fn reaction(&self, ui: &Ui, announcement: &Announcement) {
        let tag = reaction_tag(&announcement.conversation_id, &announcement.id);
        let name = &announcement.sender_username;
        let again = self.reactions.borrow_mut().insert(tag.clone(), announcement.conversation_id.clone()).is_some();
        self.show(Card {
            tag,
            kind: Kind::Reaction,
            title: if announcement.group { format!("{name} in {}", announcement.title) } else { name.clone() },
            lines: vec![(None, cut(&announcement.text))],
            face: pictures::face(name, ui.picture(&announcement.sender_user_id).as_ref()),
            photo: None,
            open: Press::Open(announcement.conversation_id.clone()),
            buttons: Vec::new(),
            reply: None,
            news: true,
            // Another emoji instead makes no second sound.
            sound: !again && self.may_sound(ui, false),
        });
    }

    /// It goes like one of a reaction: when the chat is opened, not when it's
    /// read elsewhere.
    fn not_sent(&self, ui: &Ui, announcement: &Announcement) {
        let tag = reaction_tag(&announcement.conversation_id, &announcement.id);
        let again = self.reactions.borrow_mut().insert(tag.clone(), announcement.conversation_id.clone()).is_some();
        self.show(Card {
            tag,
            kind: Kind::Tether,
            title: announcement.title.clone(),
            lines: vec![(None, cut(&announcement.text))],
            face: None,
            photo: None,
            open: Press::Open(announcement.conversation_id.clone()),
            buttons: Vec::new(),
            reply: None,
            news: true,
            sound: !again && self.may_sound(ui, false),
        });
    }

    /// Someone is calling.
    pub fn ringing(&self, ui: &Ui, conversation: &str, call: &str, from: &str, title: &str, video: bool) {
        let hidden = ui.client.notification_settings().content == NotificationContent::Nothing;
        let (conversation, call) = (conversation.to_owned(), call.to_owned());
        self.show(Card {
            tag: CALL.to_owned(),
            kind: Kind::Call,
            title: if hidden { "Tether".to_owned() } else { title.to_owned() },
            lines: vec![(None, if video { "Incoming video call" } else { "Incoming call" }.to_owned())],
            face: if hidden { None } else { pictures::face(title, ui.picture(from).as_ref()) },
            photo: None,
            open: Press::Show,
            buttons: vec![
                ("Answer", Press::Answer { conversation: conversation.clone(), call: call.clone() }),
                ("Decline", Press::Decline { conversation, call }),
            ],
            reply: None,
            news: true,
            // The ringtone does.
            sound: false,
        });
        if self.orders.is_closed() {
            ui.window.present();
        }
    }

    pub fn stop_ringing(&self) {
        self.close(CALL.to_owned());
    }

    /// Somebody started a call in a group. It's told like a message, with the
    /// way in for as long as it goes on.
    fn call_started(&self, ui: &Ui, announcement: &Announcement) {
        let conversation = announcement.conversation_id.clone();
        self.calls.borrow_mut().insert(conversation.clone(), announcement.id.clone());
        self.show(Card {
            tag: call_tag(&conversation),
            kind: Kind::CallStarted,
            title: announcement.title.clone(),
            lines: vec![(None, cut(&announcement.text))],
            face: pictures::face(&announcement.sender_username, ui.picture(&announcement.sender_user_id).as_ref()),
            photo: None,
            open: Press::Open(conversation.clone()),
            buttons: vec![("Join", Press::Join(conversation))],
            reply: None,
            news: true,
            sound: self.may_sound(ui, false),
        });
    }

    /// The sound of news, for what's shown in the window.
    pub fn chime(&self, ui: &Ui) {
        if self.may_sound(ui, false) {
            ring::play(ring::Sound::Message);
        }
    }

    pub fn missed_call(&self, ui: &Ui, conversation_id: &str, text: &str, video: bool) {
        if quiet().is_some() {
            return;
        }
        let Ok(conversation) = ui.client.conversation(conversation_id) else { return };
        let times = {
            let mut missed = self.missed.borrow_mut();
            let missed = missed.entry(conversation_id.to_owned()).or_insert(Missed { times: 0, unread: false });
            missed.times += 1;
            missed.unread |= conversation.unread > 0;
            missed.times
        };
        let hidden = ui.client.notification_settings().content == NotificationContent::Nothing;
        let group = conversation.kind == ConversationKind::Group;
        let id = conversation_id.to_owned();
        let button = match group {
            _ if hidden => None,
            false => Some(("Call Back", Press::Call { conversation: id, video })),
            // It's still going on without them.
            true => (!ui.calls.busy() && ui.client.ongoing_calls().is_ok_and(|calls| calls.contains_key(&id)))
                .then_some(("Join", Press::Join(id))),
        };
        self.show(Card {
            tag: missed_tag(conversation_id),
            kind: Kind::MissedCall,
            title: if hidden { "Tether".to_owned() } else { conversation.title.clone() },
            lines: vec![(None, if times == 1 { text.to_owned() } else { format!("{times} missed calls") })],
            face: (!hidden)
                .then(|| pictures::face(&conversation.title, ui.picture_of(&conversation).as_ref()))
                .flatten(),
            photo: None,
            open: Press::Open(conversation_id.to_owned()),
            buttons: button.into_iter().collect(),
            reply: (!hidden && !group).then(|| (conversation_id.to_owned(), conversation.title.clone())),
            news: true,
            sound: self.may_sound(ui, true),
        });
    }

    /// Something about Tether itself.
    pub fn say(&self, tag: &str, title: &str, text: &str) {
        self.show(Card {
            tag: tag.to_owned(),
            kind: Kind::Tether,
            title: title.to_owned(),
            lines: vec![(None, text.to_owned())],
            face: None,
            photo: None,
            open: Press::Show,
            buttons: Vec::new(),
            reply: None,
            news: true,
            sound: false,
        });
    }

    /// How many unread messages there are, for the number on Tether's icon.
    /// Whether that changed.
    pub fn count(&self, client: &Client) -> Option<u32> {
        let unread = client.unread_total().ok()?;
        if self.counted.replace(Some(unread)) == Some(unread) {
            return None;
        }
        self.order(Order::Count(unread));
        Some(unread)
    }

    /// Tether quits: their buttons would do nothing.
    pub fn close_all(&self) {
        let (done, wait) = std::sync::mpsc::channel();
        self.order(Order::CloseAll(done));
        if wait.recv_timeout(Duration::from_secs(1)).is_err() {
            tracing::info!("notifications may stay up after quitting");
        }
    }

    pub(crate) fn happened(ui: &Rc<Ui>, happened: Happened) {
        match happened {
            Happened::Chime => ring::play(ring::Sound::Message),
            Happened::Dismissed(tag) => ui.notifications.dismissed(&tag),
            // Then the window has to say so.
            Happened::NotShown(tag) if tag == CALL => ui.window.present(),
            Happened::NotShown(_) => {}
            Happened::Pressed { press, token } => ui.pressed(press, token.as_deref()),
        }
    }
}

const CALL: &str = "call";

fn missed_tag(conversation: &str) -> String {
    format!("missed-{conversation}")
}

fn call_tag(conversation: &str) -> String {
    format!("{CALL}-{conversation}")
}

fn reaction_tag(conversation: &str, id: &str) -> String {
    format!("{conversation}/{id}")
}

fn face_of(ui: &Ui, announcement: &Announcement) -> Option<gdk::Texture> {
    let picture = if announcement.group { &announcement.conversation_id } else { &announcement.sender_user_id };
    pictures::face(&announcement.title, ui.picture(picture).as_ref())
}

fn line_of(announcement: &Announcement) -> Line {
    Line {
        id: announcement.id.clone(),
        conversation: announcement.conversation_id.clone(),
        // That somebody started a call has their name in it.
        sender: (announcement.group && !matches!(announcement.kind, AnnouncementKind::CallStarted { .. }))
            .then(|| announcement.sender_username.clone()),
        text: cut(&announcement.text),
        photo: None,
    }
}

/// Not more of a long message than a notification has room for.
fn cut(text: &str) -> String {
    match text.char_indices().nth(LINE_LENGTH) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_owned(),
    }
}

impl Chat {
    fn card(&self, key: &str) -> Card {
        let hidden = key == HIDDEN;
        let photo = self.lines.last().and_then(|line| line.photo.clone());
        let lines = match self.lines.as_slice() {
            // Not how many from whom, either.
            lines if hidden && lines.len() > 1 => vec![(None, format!("{} new messages", lines.len()))],
            lines => {
                // A photo needs the room.
                let first = if photo.is_some() { lines.len().saturating_sub(LINES_WITH_PHOTO) } else { 0 };
                lines[first..].iter().map(|line| (line.sender.clone(), line.text.clone())).collect()
            }
        };
        let chat = key.to_owned();
        Card {
            tag: chat.clone(),
            kind: Kind::Message,
            title: self.title.clone(),
            lines,
            face: self.face.clone(),
            photo,
            open: if hidden { Press::Show } else { Press::Open(chat.clone()) },
            buttons: if self.can_reply { vec![("Mark as Read", Press::Read(chat.clone()))] } else { Vec::new() },
            reply: self.can_reply.then(|| (chat, self.title.clone())),
            news: false,
            sound: false,
        }
    }
}

impl Card {
    /// The text, where one can say so little about it: a line per message.
    /// `bold` marks who wrote it; without a photo to show, it's said.
    fn text(&self, photo: bool, bold: impl Fn(&str) -> String, plain: impl Fn(&str) -> String) -> String {
        let last = self.lines.len().saturating_sub(1);
        let mut lines = Vec::new();
        for (index, (sender, text)) in self.lines.iter().enumerate() {
            let shown = photo && index == last && text == PHOTO;
            match (sender, shown) {
                (Some(sender), true) => lines.push(bold(sender)),
                (Some(sender), false) => lines.push(format!("{} {}", bold(&format!("{sender}:")), plain(text))),
                (None, true) => {}
                (None, false) => lines.push(plain(text)),
            }
        }
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(lines: &[(Option<&str>, &str)]) -> Card {
        Card {
            tag: "chat".into(),
            kind: Kind::Message,
            title: "Weekend".into(),
            lines: lines.iter().map(|(sender, text)| (sender.map(str::to_owned), (*text).to_owned())).collect(),
            face: None,
            photo: None,
            open: Press::Show,
            buttons: Vec::new(),
            reply: None,
            news: true,
            sound: false,
        }
    }

    #[test]
    fn a_line_per_message() {
        let bold = |text: &str| format!("*{text}*");
        let plain = |text: &str| text.to_lowercase();
        let group = card(&[(Some("Bob"), "Hi"), (Some("Carol"), PHOTO)]);
        assert_eq!(group.text(false, bold, plain), "*Bob:* hi\n*Carol:* 📷 photo");
        assert_eq!(group.text(true, bold, plain), "*Bob:* hi\n*Carol*", "the photo speaks for itself");
        assert_eq!(card(&[(None, PHOTO)]).text(true, bold, plain), "");
        assert_eq!(card(&[(None, "Look")]).text(true, bold, plain), "look", "a caption stays");
    }

    #[test]
    fn long_messages_are_cut() {
        assert_eq!(cut("short"), "short");
        let long = cut(&"é".repeat(LINE_LENGTH + 1));
        assert_eq!(long.chars().count(), LINE_LENGTH + 1);
        assert!(long.ends_with('…'));
    }
}
