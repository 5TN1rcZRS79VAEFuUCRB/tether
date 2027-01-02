//! One open conversation: its messages and the composer.

use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::{HashMap, HashSet},
    rc::{Rc, Weak},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use adw::prelude::*;
use gtk::{
    gdk, gio,
    glib::{self, clone},
};
use tether_core::{
    Attachment, Content, Conversation, ConversationKind, ConversationState, CustomEmoji, LinkPreview, MAX_FILE_SIZE,
    MAX_TEXT_SIZE, Message, MessageBody, MessageStatus, NewFile, Offered, Person, pasted_as_file,
};

use crate::{
    actions, choosing, clock,
    details::{Details, Page},
    dialogs,
    emojis::{self, Said, Sign},
    files, forward,
    look::{self, Bead, Flight, Head, Hue, Kind, Pages, Strung, Thread, What, Whereabouts},
    media::{self, Video},
    moving, people, pictures, rt,
    selection::{self, Piece, Selection, Spot},
    ui::{Ui, sign_of},
    viewer::{self, Sight},
    voice, words,
    zoom::{among_letters, px},
};

mod finding;
mod mentions;
mod request;
mod sending;

use finding::Finding;
use mentions::Mentions;
use sending::Going;

/// How wide and tall an album's pages are at most.
const ALBUM_PAGE: u32 = 320;
/// The same as on phones.
const COMMON_REACTIONS: [&str; 6] = ["👍", "❤️", "😂", "😮", "😢", "🙏"];

/// As many emoji of one message as its menu offers to save.
const MOST_TO_SAVE: usize = 6;

/// How many messages are drawn at first: enough to fill a window, few enough
/// that a conversation opens at once.
const PAGE: u32 = 50;
/// A message at most this much further back than what's drawn is scrolled to
/// through all that's between; for one before that, only those around it are
/// drawn.
const NEAR: u32 = 150;
/// How many older ones come at a time when scrolling up: few enough that
/// adding them doesn't hold up the scrolling.
const OLDER: u32 = 8;
/// So many more than asked for are looked through for the rest of what shows
/// as one.
const TOGETHER: u32 = 50;
/// Past this many drawn, going down to the newest one starts over with a page.
const MANY: u32 = 500;
/// As many as Ctrl+A draws and selects: everything can be years of messages,
/// and take minutes.
const MOST_SELECTED: u32 = 2000;
/// By then a chat that's opened is there.
const COMES_IN: Duration = Duration::from_millis(600);
/// How many messages go in one block of the list.
const BLOCK: i32 = 50;
/// The fastest a fling carried on here goes, in pixels a second.
const MAX_FLING: f64 = 12_000.0;

pub struct ConversationView {
    pub id: String,
    ui: Weak<Ui>,
    root: adw::ToolbarView,
    /// All of it. What's sent flies through it.
    air: look::Air,
    title: gtk::Label,
    subtitle: gtk::Label,
    under_name: look::Eased,
    face: adw::Avatar,
    /// What's round it.
    ring: look::Ring,
    menu: gtk::MenuButton,
    call: gtk::Button,
    video_call: gtk::Button,
    /// Whether there can be calls, and in a narrow window; whether there's one
    /// to join or to go back to.
    offers: Cell<Option<(bool, bool, Option<bool>)>>,
    /// What a click on it does, where there's room.
    call_word: gtk::Label,
    /// From their picture on top down to where the messages begin.
    above: look::Piece,
    find_button: gtk::Button,
    warning: adw::Banner,
    finding: Finding,
    /// What stands in the composer's place when there's no writing here, and
    /// what it was drawn from.
    instead: adw::Bin,
    instead_bar: look::Eased,
    instead_of: RefCell<Option<Instead>>,
    /// The conversation can be written in.
    active: Cell<bool>,
    /// Everyone else in a group, to mention.
    others: RefCell<Vec<Person>>,
    /// Everyone else, also in a chat with one person.
    members: RefCell<Vec<Person>>,
    mentions: OnceCell<Rc<Mentions>>,
    /// Its details, while they're open.
    details: RefCell<Weak<Details>>,
    /// Blocks of messages, each in a row of its own. Not a box: one added on
    /// top would move every block after it in the style tree, and GTK would
    /// work out the style of every message again.
    messages: gtk::Grid,
    /// They stand beside this line.
    thread: Thread,
    /// How far everybody has read: who, their name, and the message.
    read_by: RefCell<Vec<(String, String, String)>>,
    /// The blocks, top to bottom, and the grid row of the first.
    blocks: RefCell<std::collections::VecDeque<gtk::Box>>,
    first_row: Cell<i32>,
    scroller: gtk::ScrolledWindow,
    /// The composer and what's over it, with your picture at the line's end.
    bottom: look::Eased,
    mine: adw::Bin,
    input: gtk::TextView,
    /// It gets higher with every line, up to a point.
    typed: look::Eased,
    /// "Message Alice", while the box is empty.
    hint: gtk::Label,
    send: gtk::Button,
    /// Down to the newest message, and how many came since you went up.
    down: gtk::Revealer,
    down_count: gtk::Revealer,
    down_missed: gtk::Label,
    missed: Cell<u32>,
    /// The buttons that float over the message under the pointer.
    tools: gtk::Box,
    tool_time: gtk::Label,
    tool_buttons: [(gtk::Button, &'static str); 4],
    hovered: RefCell<Option<String>>,
    /// How far down that message was when they came.
    hovered_at: Cell<f32>,
    /// Where the pointer is over the messages, how often they've moved under
    /// it, and whether they still do.
    pointer: Cell<Option<(f64, f64)>>,
    moves: Cell<u32>,
    moving: Cell<bool>,
    /// Where on its message a menu opens.
    menu_at: Cell<Option<(i32, i32)>>,
    /// The message whose menu is open, and the menu.
    menu_on: RefCell<Option<(String, gtk::Popover)>>,
    /// The first message that was new when the conversation opened.
    new_from: RefCell<Option<String>>,
    actions: RefCell<Option<gio::SimpleActionGroup>>,
    stick_to_bottom: Cell<bool>,
    /// The adjustment's height and page as last laid out.
    laid_out: Cell<(f64, f64)>,
    gliding: Cell<Glide>,
    /// It's for something new, rather than to get somewhere.
    gentle: Cell<bool>,
    /// Which one that is: one that's over doesn't move anything any more.
    glides: Cell<u32>,
    /// When there's something new: a message from before that, or where the
    /// chat began, and how far below the top of the view it was.
    before: RefCell<Option<(Option<String>, f64)>>,
    /// What there is has been drawn once.
    drawn: Cell<bool>,
    /// How often something was sent from here, and what isn't in the chat yet.
    sent: Cell<u32>,
    going: RefCell<Vec<Going>>,
    /// Another chat is open now.
    left: Cell<bool>,
    /// What stays put on screen while messages around it change size.
    anchor: RefCell<Option<Anchor>>,
    /// The app is moving the scrollbar, not the person.
    placing: Cell<bool>,
    /// What's drawn, in order. Only what changed is drawn again.
    rows: RefCell<Vec<Row>>,
    typing: gtk::Label,
    typing_face: adw::Bin,
    typing_shown: gtk::Revealer,
    reply_bar: look::Eased,
    reply_who: gtk::Label,
    reply_sign: gtk::Image,
    reply_label: gtk::Label,
    /// The picture being answered, small.
    reply_picture: adw::Bin,
    reply_line: look::Melts,
    /// The message the next one answers.
    replying_to: RefCell<Option<Message>>,
    /// The draft as last written down: its text, and what it answers.
    kept_draft: RefCell<(String, Option<String>)>,
    edits: Cell<u32>,
    /// The box to write in, or what a recording looks like.
    writes: gtk::Stack,
    frame: gtk::Box,
    /// The microphone, or Send.
    goes: gtk::Stack,
    mic: gtk::Button,
    recording: gtk::Box,
    record_label: gtk::Label,
    record_levels: look::Levels,
    recorder: RefCell<Option<voice::Recorder>>,
    playing: RefCell<Option<Rc<Playing>>>,
    /// The play button of each voice message on screen, to go on with the next.
    voices: RefCell<HashMap<String, glib::WeakRef<gtk::Button>>>,
    /// The bubble of each message on screen, to jump to from a reply.
    bubbles: RefCell<HashMap<String, gtk::Box>>,
    /// What each message's menu can do.
    offered: RefCell<HashMap<String, Vec<glib::GString>>>,
    /// How many messages to draw, and whether there are older ones.
    limit: Cell<u32>,
    more: Cell<bool>,
    /// When the chat was opened, and whether some older ones are about to be
    /// added so that there's something above what's on screen.
    made: Instant,
    fills: Cell<bool>,
    /// The day on which its beginning was written.
    began_on: Cell<(i32, i32)>,
    /// After going far back: when the newest one that's drawn came. There
    /// are newer ones, which are added on the way down.
    until: Cell<Option<i64>>,
    /// The message to go to, and how far below the top it belongs.
    seeks: RefCell<Option<(String, f64)>>,
    /// How far from there it begins, when it was all drawn anew.
    begins: Cell<Option<f64>>,
    /// A touchpad fling GTK is carrying on with (it may have ended since).
    flung: Cell<bool>,
    /// Older messages were just added, and aren't laid out yet.
    loading: Cell<bool>,
    /// Drawing all the older messages at once: they don't come in like new ones.
    older: Cell<bool>,
    /// The last scrolling the person did: when (frame time), where, how fast.
    motion: Cell<(i64, f64, f64)>,
    /// A fling carried on here: GTK's would undo keeping the place.
    momentum: Cell<bool>,
    wheel: look::Wheel,
    selection: RefCell<Option<Selection>>,
    /// Where the pointer is (in the scroller) while dragging a selection.
    dragging: Cell<Option<(f64, f64)>>,
    /// Each video on screen, by message: kept when its message is redrawn,
    /// so it plays on.
    videos: RefCell<HashMap<String, Rc<Video>>>,
    /// Pictures and videos sent together, by the first message.
    albums: RefCell<HashMap<String, Album>>,
    /// The message being edited, where it is in the chat.
    editing: RefCell<Option<Editing>>,
    /// What's edited is to be in view, once it has its place.
    follows: Cell<bool>,
    /// Picked or pasted to send: shown above the box until sent, with what's
    /// written there as their caption.
    picked: RefCell<Vec<Pending>>,
    picked_row: gtk::Box,
    picked_bar: look::Eased,
}

#[derive(PartialEq)]
struct Instead {
    state: ConversationState,
    title: String,
    names: Vec<String>,
    picture: Option<gdk::Texture>,
}

/// What was being written when a conversation was left, for coming back to.
/// Files are only kept until Tether quits.
#[derive(Default)]
pub struct Draft {
    pub text: String,
    /// The message it answers.
    reply: Option<String>,
    picked: Vec<Pending>,
}

impl Draft {
    /// Every conversation's from the last time Tether ran.
    pub fn kept(client: &tether_core::Client) -> HashMap<String, Self> {
        let drafts = client.drafts().unwrap_or_else(|error| {
            tracing::warn!("couldn't read the drafts: {error}");
            Vec::new()
        });
        let kept = |draft: tether_core::Draft| {
            (draft.conversation_id, Self { text: draft.text, reply: draft.reply_to, picked: Vec::new() })
        };
        drafts.into_iter().map(kept).collect()
    }

    /// What the list of chats says about it.
    pub fn summary(&self) -> Option<String> {
        let text = self.text.trim().replace('\n', " ");
        (!text.is_empty() || self.has_files()).then_some(text)
    }

    /// There are files in it, which are only kept while Tether runs.
    pub fn has_files(&self) -> bool {
        !self.picked.is_empty()
    }
}

/// A file waiting above the box to be sent.
struct Pending {
    name: String,
    mime: String,
    bytes: glib::Bytes,
    picture: Option<gdk::Texture>,
    /// It above the box, once it's shown there.
    tile: RefCell<Option<gtk::Revealer>>,
}

/// A message's text, swapped for a box to change it in.
struct Editing {
    id: String,
    original: String,
    /// The box and what's under it; moved into the message when it's redrawn.
    typed: look::Eased,
    under: look::Eased,
    editor: gtk::TextView,
    /// Kept for as long as it's edited.
    _mentions: Rc<Mentions>,
    /// Saved: the box is only there until the message says the same.
    saving: Cell<bool>,
}

/// Easing down to a message that just came, or to one that's looked for.
#[derive(Clone, Copy, PartialEq)]
enum Glide {
    No,
    /// Once that message has its place.
    Wanted,
    Running,
}

/// A message, and how far below the top of the view it belongs.
struct Anchor {
    id: String,
    y: f64,
    /// Where the scrollbar was then.
    value: f64,
}

/// A message on screen, and what it was drawn from.
struct Row {
    shown: Shown,
    widget: gtk::Widget,
    /// Its text, if it has any.
    label: Option<gtk::Label>,
    /// The line under it (`Shown::notes`), if there's one.
    notes: Option<gtk::Label>,
    parts: Parts,
    /// What of it is on the line.
    beads: Vec<Bead>,
    /// When it came: older ones are fetched from before the first.
    received_at: i64,
    /// Since when it has been coming up, if it's new.
    comes: Option<look::Since>,
    /// Drawn anew next time, though it's the same.
    stale: bool,
}

#[derive(PartialEq)]
struct Shown {
    message: Message,
    /// Its place among pictures sent together.
    part: Part,
    /// When it was sent, as shown: yesterday's reads differently from today's.
    time: String,
    /// The day it's from, over the first message of each.
    day: Option<String>,
    /// The first of what's new.
    new: bool,
    heading: bool,
    /// What's under it: edited, or not sent yet.
    notes: String,
    picture: Option<gdk::Texture>,
    /// It's a call that's on, and this computer is in it.
    in_call: bool,
}

impl Shown {
    /// Whether two look the same, whatever is written under them.
    fn same_but_for_notes(&self, other: &Self) -> bool {
        let Self { message, part, time, day, new, heading, notes: _, picture, in_call } = self;
        (message, part, time, day, new, heading, in_call)
            == (&other.message, &other.part, &other.time, &other.day, &other.new, &other.heading, &other.in_call)
            && *picture == other.picture
    }
}

/// Pictures and videos to swipe through. It stays open where it was when its
/// message is drawn again.
struct Album {
    /// Each one's message and file.
    shows: Vec<(String, String)>,
    pages: gtk::Widget,
}

/// A message that was just drawn.
struct Drawn {
    widget: gtk::Widget,
    label: Option<gtk::Label>,
    notes: Option<gtk::Label>,
    parts: Parts,
    beads: Vec<Bead>,
}

/// What may get higher or lower when a message changes, come or go.
#[derive(Default)]
struct Parts {
    /// What was sent; and behind its words the box they're edited in.
    body: Vec<gtk::Widget>,
    notes: Option<gtk::Widget>,
    reactions: Option<gtk::Widget>,
}

/// Pictures, videos and files sent together show as one: the first of them
/// in the conversation shows them all, the others nothing.
#[derive(Clone, PartialEq)]
enum Part {
    Alone,
    /// The whole album, in order (this one too).
    Leads(Vec<Message>),
    /// The first of this many deleted one after another.
    Gone(usize),
    Follows,
}

impl Part {
    /// Whether the line over what's new, from the message with this id on, is
    /// over this one: it's `message`, or in its album. A call that you joined
    /// or turned down isn't news any more.
    fn has(&self, message: &Message, id: Option<&str>) -> bool {
        id.is_some_and(|id| match self {
            Self::Leads(members) => members.iter().any(|member| member.id == id),
            Self::Follows => false,
            Self::Alone | Self::Gone(_) => {
                let heard =
                    matches!(message.body, MessageBody::Call { record, .. } if record.joined || record.declined);
                message.id == id && !heard
            }
        })
    }
}

/// Of messages deleted right after another by the same person: the first
/// of them, by where it is, with how many there are, and the rest with 0.
/// The line over what's new (at `new_from`) stays where it is.
fn deleted_runs(messages: &[Message], new_from: Option<&str>) -> HashMap<usize, usize> {
    let mut runs = HashMap::new();
    let mut first: Option<usize> = None;
    for (at, message) in messages.iter().enumerate() {
        if message.body != MessageBody::Deleted {
            first = None;
            continue;
        }
        let goes_on = first.filter(|_| {
            let previous = &messages[at - 1];
            previous.sender_user_id == message.sender_user_id
                && same_day(previous.sent_at, message.sent_at)
                && new_from != Some(message.id.as_str())
        });
        match goes_on {
            Some(first) => {
                *runs.entry(first).or_insert(1) += 1;
                runs.insert(at, 0);
            }
            None => {
                runs.insert(at, 1);
                first = Some(at);
            }
        }
    }
    runs
}

/// Whose album a message is in, and which one.
fn album_of(message: &Message) -> Option<(String, String)> {
    match &message.body {
        MessageBody::Attachment(Attachment { album: Some(album), voice: false, .. }) => {
            Some((message.sender_user_id.clone(), album.id.clone()))
        }
        _ => None,
    }
}

/// Where these can begin so that what shows as one stays together: from `at`
/// on, or as many before that as it takes.
fn whole_from(messages: &[Message], at: usize) -> usize {
    let mut at = at.min(messages.len());
    loop {
        let albums: HashSet<_> = messages[at..].iter().filter_map(album_of).collect();
        let first = messages.iter().position(|message| album_of(message).is_some_and(|album| albums.contains(&album)));
        let mut from = first.map_or(at, |first| first.min(at));
        let deleted = |at: usize| messages.get(at).is_some_and(|message| message.body == MessageBody::Deleted);
        while from > 0 && deleted(from) && deleted(from - 1) {
            from -= 1;
        }
        if from == at {
            return at;
        }
        at = from;
    }
}

/// Each message's part, among those loaded.
fn parts(messages: &[Message], new_from: Option<&str>) -> Vec<Part> {
    let gone = deleted_runs(messages, new_from);
    let mut albums: HashMap<(String, String), Vec<&Message>> = HashMap::new();
    for message in messages {
        if let Some(key) = album_of(message) {
            albums.entry(key).or_default().push(message);
        }
    }
    messages
        .iter()
        .enumerate()
        .map(|(at, message)| {
            match gone.get(&at) {
                Some(0) => return Part::Follows,
                Some(count) => return Part::Gone(*count),
                None => {}
            }
            let Some(members) = album_of(message).and_then(|key| albums.get(&key)) else { return Part::Alone };
            if members.len() < 2 {
                return Part::Alone;
            }
            if members[0].id != message.id {
                return Part::Follows;
            }
            let mut members: Vec<Message> = members.iter().map(|member| (*member).clone()).collect();
            members.sort_by_key(|member| match &member.body {
                MessageBody::Attachment(attachment) => attachment.album.as_ref().map_or(0, |album| album.index),
                _ => 0,
            });
            Part::Leads(members)
        })
        .collect()
}

/// What a voice message is played with.
#[derive(Clone)]
struct Controls {
    button: gtk::Button,
    label: gtk::Label,
    slider: look::Gliding,
    /// Shown for the one that plays.
    speed: gtk::Button,
}

/// The voice message being played.
struct Playing {
    file_id: String,
    player: media::Player,
    paused: Cell<bool>,
    speed: Cell<f64>,
    /// Replaced when the messages are redrawn.
    controls: RefCell<Controls>,
    total: String,
    /// Where to go once the player knows the length (it can't seek before).
    pending: Cell<Option<Duration>>,
    /// The slider was just moved there: don't move it back to where the sound
    /// was.
    moved: Cell<Option<(Instant, f64)>>,
    follows: Cell<bool>,
    /// Nothing is to be shown of it any more.
    over: Cell<bool>,
}

impl Playing {
    /// The slider goes on with every picture as long as it plays.
    fn follow(self: &Rc<Self>, list: &impl IsA<gtk::Widget>) {
        if self.follows.replace(true) {
            return;
        }
        let playing = Rc::downgrade(self);
        list.add_tick_callback(move |_, _| {
            let Some(playing) = playing.upgrade().filter(|playing| !playing.over.get()) else {
                return glib::ControlFlow::Break;
            };
            if playing.paused.get() {
                playing.follows.set(false);
                return glib::ControlFlow::Break;
            }
            playing.show_place();
            glib::ControlFlow::Continue
        });
    }

    /// Where it is, in milliseconds.
    fn show_place(&self) {
        let slider = &self.controls.borrow().slider;
        // Not out of somebody's hand.
        if slider.has_css_class("dragging") || self.pending.get().is_some() {
            return;
        }
        let at = self.player.position().as_secs_f64() * 1000.0;
        if let Some((since, to)) = self.moved.get() {
            let since = since.elapsed().as_secs_f64() * 1000.0;
            if since < 600.0 && (at - to).abs() > since * self.speed.get() + 100.0 {
                return;
            }
            self.moved.set(None);
        }
        slider.set_value(at);
    }

    fn show_speed(&self) {
        let speed = &self.controls.borrow().speed;
        let shown = format!("{}×", self.speed.get());
        speed.update_property(&[gtk::accessible::Property::Label(&format!("Speed {shown}"))]);
        speed.set_label(&shown);
        look::shows(speed, true);
    }
}

impl ConversationView {
    pub fn new(ui: &Rc<Ui>, id: &str) -> tether_core::Result<Rc<Self>> {
        let conversation = ui.client.conversation(id)?;
        let line = |class: &str| {
            let label = gtk::Label::builder()
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .single_line_mode(true)
                .build();
            label.add_css_class(class);
            label
        };
        let (title, subtitle) = (line("name"), line("detail"));
        let menu = gtk::MenuButton::builder()
            .icon_name("view-more-symbolic")
            .tooltip_text("More")
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        dialogs::hush_while_open(&menu);
        let header = Head::new("chat-top");
        // Their picture and name: a click shows who's in it.
        let face = pictures::avatar(FACE, &conversation.title, None);
        let ring = look::Ring::new(&face, look::hue_of(&conversation.title));
        let heading = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        heading.append(&ring);
        let words = gtk::Box::builder().orientation(gtk::Orientation::Vertical).valign(gtk::Align::Center).build();
        words.append(&look::Melts::new(&title));
        // The name goes up for what's under it, and back down.
        let under_name = look::Eased::new(&look::Melts::new(&subtitle)).of_one_line();
        words.append(&under_name);
        heading.append(&words);
        let details = gtk::Button::builder()
            .child(&heading)
            .tooltip_text("Details")
            .action_name("conv.details")
            .valign(gtk::Align::Center)
            .build();
        details.add_css_class("flat");
        details.add_css_class("title-button");
        if ui.views_made.replace(ui.views_made.get() + 1) % 2 == 1 {
            details.add_css_class("odd");
        }
        header.start.append(&details);
        let call = gtk::Button::builder()
            .tooltip_text("Call")
            .valign(gtk::Align::Center)
            .css_classes(["flat", "call-them"])
            .build();
        let call_word = gtk::Label::new(Some("Call"));
        let call_content = gtk::Box::new(gtk::Orientation::Horizontal, px(9));
        call_content.append(&gtk::Image::from_icon_name("call-start-symbolic"));
        call_content.append(&call_word);
        call.set_child(Some(&call_content));
        let calls = gtk::Box::new(gtk::Orientation::Horizontal, px(4));
        calls.append(&call);
        let quiet = |place: &gtk::Box, icon: &str, label: &str| {
            let button = gtk::Button::builder()
                .icon_name(icon)
                .tooltip_text(label)
                .valign(gtk::Align::Center)
                .css_classes(["flat"])
                .build();
            place.append(&button);
            button
        };
        let video_call = quiet(&calls, "camera-web-symbolic", "Video Call");
        header.end.append(&look::Melts::new(&calls));
        let find = quiet(&header.end, "edit-find-symbolic", "Search in This Chat");
        find.set_action_name(Some("conv.find"));
        header.end.append(&menu);
        // The line comes from their picture.
        let above = look::Piece::straight();
        above.set_halign(gtk::Align::Start);
        above.set_valign(gtk::Align::End);
        above.set_margin_start(px(look::LINE - 2));
        above.set_height_request(px(13));
        let top = gtk::Overlay::builder().child(&header.root).build();
        top.add_overlay(&above);

        let warning = adw::Banner::new("");
        let finding = Finding::new();

        // Under the last message, room to say who's typing.
        let messages = gtk::Grid::builder().margin_top(px(4)).margin_bottom(px(30)).build();
        let thread = Thread::new(&messages);
        let scroller = gtk::ScrolledWindow::builder()
            .child(&thread)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        thread.follow(&scroller.vadjustment());
        let wheel = look::Wheel::new(&scroller);
        // Messages at their natural height: pictures could shrink to nothing.
        if let Some(viewport) = scroller.child().and_downcast::<gtk::Viewport>() {
            viewport.set_vscroll_policy(gtk::ScrollablePolicy::Natural);
        }

        let input = gtk::TextView::builder()
            .wrap_mode(gtk::WrapMode::WordChar)
            .accepts_tab(false)
            .hexpand(true)
            .top_margin(8)
            .bottom_margin(8)
            .build();
        input.update_property(&[gtk::accessible::Property::Label("Message")]);
        // Grows with what's written, up to a point; then it scrolls.
        let writing = gtk::ScrolledWindow::builder()
            .child(&input)
            .hscrollbar_policy(gtk::PolicyType::Never)
            // A scrollbar would make it taller than one line.
            .vscrollbar_policy(gtk::PolicyType::External)
            .propagate_natural_height(true)
            .min_content_height(px(36))
            .max_content_height(px(220))
            .hexpand(true)
            .build();
        let hint = gtk::Label::builder()
            .xalign(0.0)
            .yalign(0.5)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .single_line_mode(true)
            .can_target(false)
            .build();
        hint.add_css_class("composer-hint");
        let writing = gtk::Overlay::builder().child(&writing).build();
        writing.add_overlay(&hint);
        let typed = look::Eased::new(&writing).of_words(&input);
        typed.set_hexpand(true);
        typed.set_valign(gtk::Align::Center);
        let round = |icon: &str, label: &str| {
            let button = gtk::Button::builder().icon_name(icon).tooltip_text(label).valign(gtk::Align::End).build();
            button.add_css_class("circular");
            button
        };
        let emoji = round("face-smile-symbolic", "Insert an Emoji (Ctrl+.)");
        emoji.add_css_class("flat");
        // Made when it's first wanted: there's a lot in it.
        let panel = OnceCell::new();
        emoji.connect_clicked(clone!(
            #[weak]
            ui,
            #[weak]
            input,
            move |button| panel.get_or_init(|| emojis::Panel::over_box(&ui, &input, button)).popup()
        ));
        // The keys that would open GTK's own, at the cursor.
        let choose = gtk::CallbackAction::new(clone!(
            #[weak]
            emoji,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, _| {
                emoji.emit_clicked();
                glib::Propagation::Stop
            }
        ));
        let keys = gtk::ShortcutTrigger::parse_string("<Primary>period|<Primary>semicolon");
        let shortcuts = gtk::ShortcutController::new();
        shortcuts.set_propagation_phase(gtk::PropagationPhase::Capture);
        shortcuts.add_shortcut(gtk::Shortcut::new(keys, Some(choose)));
        input.add_controller(shortcuts);
        let attach = round("mail-attachment-symbolic", "Send a File");
        attach.add_css_class("flat");
        let mic = round("audio-input-microphone-symbolic", "Record a Voice Message");
        mic.add_css_class("flat");
        let cancel_recording = round("user-trash-symbolic", "Throw Away the Recording");
        cancel_recording.add_css_class("flat");
        let dot = gtk::Label::new(Some("●"));
        dot.add_css_class("recording-dot");
        let record_label = gtk::Label::builder().label("Recording 0:00").xalign(0.0).build();
        record_label.add_css_class("numeric");
        // Whether it hears you.
        let record_levels = look::Levels::new();
        record_levels.set_hexpand(true);
        record_levels.set_margin_end(px(6));
        let recording = gtk::Box::builder().spacing(px(8)).hexpand(true).build();
        recording.append(&cancel_recording);
        recording.append(&dot);
        recording.append(&record_label);
        recording.append(&record_levels);
        // In the microphone's place once there's something to send.
        let send = round("send-message-symbolic", "Send");
        send.add_css_class("send");
        let goes = look::swaps(&[mic.upcast_ref(), send.upcast_ref()]);
        goes.set_valign(gtk::Align::End);
        let frame = gtk::Box::new(gtk::Orientation::Horizontal, px(4));
        frame.set_hexpand(true);
        frame.append(&attach);
        frame.append(&typed);
        frame.append(&emoji);
        let composer = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(px(4))
            .margin_top(px(6))
            .margin_bottom(px(18))
            .margin_end(px(18))
            .build();
        composer.add_css_class("composer");
        let writes = look::swaps(&[frame.upcast_ref(), recording.upcast_ref()]);
        composer.append(&writes);
        composer.append(&goes);

        let typing = gtk::Label::builder().ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["typing"]).build();
        let reply_label =
            gtk::Label::builder().xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build();
        let cancel_reply =
            gtk::Button::builder().icon_name("window-close-symbolic").tooltip_text("Cancel Reply").build();
        cancel_reply.add_css_class("flat");
        cancel_reply.add_css_class("circular");
        let reply_line = gtk::Box::builder().spacing(px(8)).margin_end(px(18)).margin_top(px(6)).build();
        reply_line.add_css_class("replying");
        let reply_picture = adw::Bin::new();
        let reply_who = gtk::Label::builder().css_classes(["who"]).build();
        let reply_sign = gtk::Image::builder().pixel_size(px(15)).build();
        let reply_words = gtk::Box::new(gtk::Orientation::Horizontal, px(4));
        reply_words.append(&reply_sign);
        reply_words.append(&reply_label);
        reply_line.append(&gtk::Image::from_icon_name("mail-reply-sender-symbolic"));
        reply_line.append(&gtk::Label::new(Some("Replying to")));
        reply_line.append(&reply_who);
        reply_line.append(&reply_picture);
        reply_line.append(&reply_words);
        reply_line.append(&cancel_reply);
        let reply_line = look::Melts::new(&reply_line);
        // They come out from behind what's below them, and go back there.
        let reply_bar = look::Eased::new(&reply_line);
        reply_bar.reveal(false);
        let picked_row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let picked_bar = gtk::ScrolledWindow::builder()
            .child(&picked_row)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .margin_end(px(18))
            .margin_top(px(6))
            .build();
        let picked_bar = look::Eased::new(&picked_bar);
        picked_bar.reveal(false);
        let writing =
            gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).margin_top(UNDER).build();
        writing.append(&reply_bar);
        writing.append(&picked_bar);
        writing.append(&composer);
        keep_clicks(&writing);
        // The line ends at your own picture, beside what you write in.
        let mine = adw::Bin::new();
        let below = look::Piece::straight();
        below.set_halign(gtk::Align::Center);
        below.set_vexpand(true);
        thread.leads(&above, &below);
        let end = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .margin_start(px(look::LINE - MINE / 2))
            .margin_end(px(13))
            .margin_bottom(px(22))
            .build();
        end.append(&below);
        end.append(&mine);
        let bottom = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        bottom.append(&end);
        bottom.append(&writing);
        // One goes as the other comes, and the messages go along.
        let bottom = look::Eased::new(&bottom).of_eased();
        let instead = adw::Bin::builder().margin_top(UNDER).build();
        let instead_bar = look::Eased::new(&instead);
        instead_bar.reveal(false);
        for bar in [&bottom, &instead_bar] {
            bar.gently(true);
        }

        let root = adw::ToolbarView::new();
        root.add_css_class("chat");
        root.add_top_bar(&top);
        root.add_top_bar(&finding.bar);
        root.add_top_bar(&warning);
        let over = gtk::Overlay::builder().child(&scroller).build();
        let down_missed = gtk::Label::builder().valign(gtk::Align::Center).margin_end(px(6)).build();
        down_missed.add_css_class("unread-badge");
        let down_count = gtk::Revealer::builder()
            .child(&down_missed)
            .transition_type(gtk::RevealerTransitionType::SlideLeft)
            .build();
        let down_content = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        down_content.append(&down_count);
        down_content.append(&gtk::Image::from_icon_name("go-bottom-symbolic"));
        let to_newest = gtk::Button::builder().child(&down_content).tooltip_text("Newest Messages").build();
        to_newest.add_css_class("to-newest");
        let down = gtk::Revealer::builder()
            .child(&to_newest)
            .transition_type(gtk::RevealerTransitionType::Crossfade)
            .halign(gtk::Align::End)
            .valign(gtk::Align::End)
            .margin_end(px(20))
            .margin_bottom(px(12))
            .can_target(false)
            .build();
        over.add_overlay(&down);
        // Over the messages rather than under them: they stay where they are
        // when someone starts typing, and stops.
        let typing_face = adw::Bin::new();
        let typing_box = gtk::Box::new(gtk::Orientation::Horizontal, px(14));
        typing_box.append(&typing_face);
        typing_box.append(&typing);
        let typing_line = gtk::Revealer::builder()
            .child(&typing_box)
            .transition_type(gtk::RevealerTransitionType::Crossfade)
            .halign(gtk::Align::Start)
            .valign(gtk::Align::End)
            .can_target(false)
            .margin_start(px(look::LINE - TYPING / 2))
            .margin_end(px(80))
            .margin_bottom(px(2))
            .build();
        over.add_overlay(&typing_line);
        // One set of buttons, moved to whichever message the pointer is on.
        let tools = gtk::Box::builder().halign(gtk::Align::End).valign(gtk::Align::Start).visible(false).build();
        tools.add_css_class("message-tools");
        // When it was sent, where that isn't over it.
        let tool_time = gtk::Label::builder().css_classes(["time"]).build();
        tools.append(&tool_time);
        let tool = |icon: &str, label: &str| {
            let button = gtk::Button::builder().icon_name(icon).tooltip_text(label).focus_on_click(false).build();
            button.add_css_class("flat");
            tools.append(&button);
            button
        };
        let tool_buttons = [
            (tool("reaction-add-symbolic", "React"), "react"),
            (tool("mail-reply-sender-symbolic", "Reply"), "reply"),
            (tool("mail-forward-symbolic", "Forward"), "forward"),
            (tool("view-more-horizontal-symbolic", "More"), "menu"),
        ];
        over.add_overlay(&tools);
        // Files dropped anywhere on the conversation wait above the box.
        let dropping = adw::StatusPage::builder()
            .icon_name("mail-attachment-symbolic")
            .title("Drop to Attach")
            .can_target(false)
            .visible(false)
            .build();
        dropping.add_css_class("dropping");
        over.add_overlay(&dropping);
        root.set_content(Some(&over));
        root.add_bottom_bar(&instead_bar);
        root.add_bottom_bar(&bottom);
        let air = look::Air::new(&root, &scroller, &hint, &typing);
        // While a voice message is being recorded there's only Send.
        air.keyboard_goes_to(&[input.upcast_ref(), send.upcast_ref()]);

        let view = Rc::new(Self {
            id: id.to_owned(),
            ui: Rc::downgrade(ui),
            root,
            air,
            title,
            subtitle,
            under_name,
            face,
            ring,
            menu,
            call,
            video_call,
            offers: Cell::default(),
            call_word,
            above,
            find_button: find,
            warning,
            finding,
            instead,
            instead_bar,
            instead_of: RefCell::default(),
            active: Cell::new(true),
            others: RefCell::default(),
            members: RefCell::default(),
            mentions: OnceCell::new(),
            details: RefCell::default(),
            messages,
            thread,
            read_by: RefCell::default(),
            blocks: RefCell::default(),
            first_row: Cell::new(0),
            scroller,
            bottom,
            mine,
            input,
            typed,
            hint,
            send: send.clone(),
            down,
            down_count,
            down_missed,
            missed: Cell::new(0),
            tools,
            tool_time,
            tool_buttons,
            hovered: RefCell::default(),
            hovered_at: Cell::default(),
            pointer: Cell::default(),
            moves: Cell::default(),
            moving: Cell::default(),
            menu_at: Cell::new(None),
            menu_on: RefCell::default(),
            new_from: RefCell::default(),
            actions: RefCell::default(),
            stick_to_bottom: Cell::new(true),
            laid_out: Cell::new((0.0, 0.0)),
            gliding: Cell::new(Glide::No),
            gentle: Cell::new(false),
            glides: Cell::new(0),
            before: RefCell::default(),
            drawn: Cell::new(false),
            sent: Cell::new(0),
            going: RefCell::default(),
            left: Cell::new(false),
            anchor: RefCell::default(),
            placing: Cell::new(false),
            rows: RefCell::default(),
            typing,
            typing_face,
            typing_shown: typing_line,
            reply_bar,
            reply_who,
            reply_sign,
            reply_label,
            reply_picture,
            reply_line,
            replying_to: RefCell::default(),
            kept_draft: RefCell::default(),
            edits: Cell::default(),
            writes,
            frame,
            goes,
            mic,
            recording,
            record_label,
            record_levels,
            recorder: RefCell::default(),
            playing: RefCell::default(),
            voices: RefCell::default(),
            bubbles: RefCell::default(),
            offered: RefCell::default(),
            limit: Cell::new(PAGE),
            made: Instant::now(),
            fills: Cell::new(false),
            more: Cell::new(false),
            began_on: Cell::default(),
            until: Cell::new(None),
            seeks: RefCell::default(),
            begins: Cell::default(),
            flung: Cell::new(false),
            loading: Cell::new(false),
            older: Cell::new(false),
            motion: Cell::new((0, 0.0, 0.0)),
            momentum: Cell::new(false),
            wheel,
            selection: RefCell::default(),
            dragging: Cell::default(),
            videos: RefCell::default(),
            albums: RefCell::default(),
            editing: RefCell::default(),
            follows: Cell::default(),
            picked: RefCell::default(),
            picked_row,
            picked_bar,
        });
        view.add_selecting();
        view.add_tools(&over);
        view.add_dropping(&dropping);
        view.add_finding();
        let _ = view.mentions.set(Mentions::new(&view, &view.input, &view.frame));
        to_newest.connect_clicked(clone!(
            #[weak]
            view,
            move |_| view.go_to_newest()
        ));
        // Back to what was being written here, before anyone's told of typing.
        let draft = ui.drafts.borrow_mut().remove(id);
        if let Some(draft) = draft {
            *view.kept_draft.borrow_mut() = (draft.text.clone(), draft.reply.clone());
            view.input.buffer().set_text(&draft.text);
            *view.picked.borrow_mut() = draft.picked;
            view.show_picked();
            let answered = draft.reply.and_then(|reply| ui.client.message(id, &reply).ok()?);
            view.set_reply(answered.as_ref().filter(|message| message.body != MessageBody::Deleted));
        }
        view.input.connect_preedit_changed(clone!(
            #[weak]
            view,
            move |_, preedit| {
                view.hint.set_visible(preedit.is_empty() && view.input.buffer().char_count() == 0);
            }
        ));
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
                if typing {
                    view.gently(false);
                    view.air.overwritten();
                }
                view.show_send();
                view.keep_draft_soon();
                let (client, id) = (ui.client.clone(), view.id.clone());
                rt::runtime().spawn(async move {
                    let _ = client.set_typing(&id, typing).await;
                });
            }
        ));

        // What's too long for a message, as logs are, waits as a file above the
        // box, wherever it's pasted from; one that's dropped here too.
        view.input.buffer().connect_insert_text(clone!(
            #[weak]
            view,
            move |buffer, _, pasted| {
                let (start, end) = buffer.bounds();
                if !pasted_as_file(&buffer.text(&start, &end, false), pasted) {
                    return;
                }
                buffer.stop_signal_emission_by_name("insert-text");
                let bytes = glib::Bytes::from(pasted.as_bytes());
                let (name, mime) = ("Pasted text.txt".to_owned(), "text/plain".to_owned());
                glib::idle_add_local_once(move || {
                    view.add_picked(Pending { name, mime, bytes, picture: None, tile: RefCell::default() })
                });
            }
        ));

        // Flings on a touchpad: GTK carries them on after the fingers lift.
        let flings = gtk::EventControllerScroll::builder()
            .flags(gtk::EventControllerScrollFlags::VERTICAL | gtk::EventControllerScrollFlags::KINETIC)
            .propagation_phase(gtk::PropagationPhase::Capture)
            .build();
        flings.connect_scroll_begin(clone!(
            #[weak]
            view,
            move |_| {
                view.flung.set(false);
                view.momentum.set(false);
            }
        ));
        flings.connect_scroll(clone!(
            #[weak]
            view,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |scroll, _, _| {
                // Scrolling again stops one carried on here.
                view.momentum.set(false);
                // A mouse wheel doesn't fling.
                if scroll.unit() == gdk::ScrollUnit::Wheel {
                    view.flung.set(false);
                }
                glib::Propagation::Proceed
            }
        ));
        flings.connect_decelerate(clone!(
            #[weak]
            view,
            move |_, _, _| view.flung.set(true)
        ));
        view.scroller.add_controller(flings);
        // A click stops it, as it does GTK's; so does grabbing the scroll bar.
        let stop = gtk::GestureClick::builder().propagation_phase(gtk::PropagationPhase::Capture).button(0).build();
        stop.connect_pressed(clone!(
            #[weak]
            view,
            move |_, _, _, _| {
                view.flung.set(false);
                view.momentum.set(false);
                view.wheel.stop();
            }
        ));
        view.scroller.add_controller(stop);

        // Stay at the newest message unless the user scrolled up.
        let adjustment = view.scroller.vadjustment();
        adjustment.connect_value_changed(clone!(
            #[weak]
            view,
            move |adjustment| {
                // Not when it moved because the messages or the window changed size.
                let same = view.laid_out.get() == (adjustment.upper(), adjustment.page_size());
                let person = same && !view.placing.get();
                if let Some(anchor) = view.anchor.borrow_mut().as_mut() {
                    // Scrolling moves it along.
                    if person {
                        anchor.y -= adjustment.value() - anchor.value;
                    }
                    anchor.value = adjustment.value();
                }
                if person {
                    view.seeks.take();
                    view.note_motion(adjustment.value());
                    let bottom = adjustment.upper() - adjustment.page_size();
                    view.stick_to_bottom.set(view.until.get().is_none() && adjustment.value() >= bottom - 24.0);
                    // A little ahead, so they're there before the top is.
                    let near = adjustment.page_size() * 3.0;
                    if view.more.get() && !view.loading.get() && adjustment.value() < near {
                        view.more.set(false);
                        let view = view.clone();
                        glib::idle_add_local_once(move || view.load_older());
                    } else if view.until.get().is_some() && !view.loading.get() && bottom - adjustment.value() < near {
                        view.loading.set(true);
                        let view = view.clone();
                        glib::idle_add_local_once(move || view.load_newer());
                    }
                }
                // They belong to what was under the pointer.
                view.hide_tools();
                view.show_down();
            }
        ));
        adjustment.connect_changed(clone!(
            #[weak]
            view,
            move |adjustment| {
                view.laid_out.set((adjustment.upper(), adjustment.page_size()));
                view.show_down();
            }
        ));
        // Right after each layout, before anything is drawn. Scrolling from
        // here makes GTK lay out once more for the same frame, so the
        // messages are never seen in the wrong place.
        let watching: Rc<RefCell<Option<(gdk::FrameClock, glib::SignalHandlerId)>>> = Rc::default();
        view.scroller.connect_realize(clone!(
            #[weak]
            view,
            #[strong]
            watching,
            move |scroller| {
                let Some(clock) = scroller.frame_clock() else { return };
                // Four times at most: whatever still isn't laid out after that
                // isn't drawn at all.
                let layouts = Cell::new((0, 0));
                let handler = clock.connect_layout(clone!(
                    #[weak]
                    view,
                    move |clock| {
                        let (frame, before) = layouts.get();
                        let times = if frame == clock.frame_counter() { before + 1 } else { 1 };
                        layouts.set((clock.frame_counter(), times));
                        if times < 4 {
                            view.keep_place();
                        }
                    }
                ));
                *watching.borrow_mut() = Some((clock, handler));
            }
        ));
        view.scroller.connect_unrealize(move |_| {
            if let Some((clock, handler)) = watching.take() {
                clock.disconnect(handler);
            }
        });

        // Capture phase: the text view would otherwise take Enter as a newline first.
        let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        keys.connect_key_pressed(clone!(
            #[weak]
            view,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, state| {
                if view.mentions.get().is_some_and(|mentions| mentions.key(key)) {
                    return glib::Propagation::Stop;
                }
                let enter = matches!(key, gdk::Key::Return | gdk::Key::KP_Enter);
                if enter && !state.contains(gdk::ModifierType::SHIFT_MASK) {
                    view.send_text();
                    return glib::Propagation::Stop;
                }
                if key == gdk::Key::Escape && view.replying_to.borrow().is_some() {
                    view.set_reply(None);
                    return glib::Propagation::Stop;
                }
                // Up in an empty box: change your last message.
                let plain = !state.intersects(
                    gdk::ModifierType::SHIFT_MASK | gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK,
                );
                if matches!(key, gdk::Key::Up | gdk::Key::KP_Up) && plain && view.input.buffer().char_count() == 0 {
                    view.back_to_newest();
                    let last = view
                        .rows
                        .borrow()
                        .iter()
                        .rev()
                        .find(|row| editable(&row.shown.message))
                        .map(|row| row.shown.message.id.clone());
                    if let Some(id) = last {
                        view.start_edit(&id);
                        return glib::Propagation::Stop;
                    }
                }
                glib::Propagation::Proceed
            }
        ));
        view.input.add_controller(keys);
        // Pasted pictures and files wait above the box, like picked ones.
        view.input.connect_paste_clipboard(clone!(
            #[weak]
            view,
            move |input| {
                let clipboard = input.clipboard();
                let types = clipboard.formats().mime_types();
                #[cfg(windows)]
                let files = crate::copied::any();
                #[cfg(not(windows))]
                let files = types.iter().any(|kind| kind == "text/uri-list");
                if files || types.iter().any(|kind| kind.starts_with("image/")) {
                    input.stop_signal_emission_by_name("paste-clipboard");
                    glib::spawn_future_local(view.paste(clipboard));
                }
            }
        ));
        // Where many lines end is only known once they've all been laid out, some
        // frames later: GTK stopped at the first dozen, with the cursor far below.
        view.input.buffer().connect_paste_done(clone!(
            #[weak(rename_to = input)]
            view.input,
            move |buffer, _| {
                let (until, length) = (Instant::now() + Duration::from_millis(500), buffer.char_count());
                input.add_tick_callback(move |input, _| {
                    let buffer = input.buffer();
                    if Instant::now() > until || buffer.char_count() != length {
                        return glib::ControlFlow::Break;
                    }
                    input.scroll_mark_onscreen(&buffer.get_insert());
                    glib::ControlFlow::Continue
                });
            }
        ));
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
        view.call.connect_clicked(clone!(
            #[weak]
            view,
            #[weak]
            ui,
            move |_| match ui.call_in(&view.id) {
                Some(_) => ui.join_or_show(&view.id),
                None => view.start_call(false),
            }
        ));
        view.video_call.connect_clicked(clone!(
            #[weak]
            view,
            move |_| view.start_call(true)
        ));
        let actions = actions::group(ui, id);
        view.root.insert_action_group("conv", Some(&actions));
        *view.actions.borrow_mut() = Some(actions);
        view.refresh_header();
        view.show_send();
        *view.new_from.borrow_mut() = ui.client.first_unread(id).ok().flatten();
        view.reload();
        view.open_at_new(ui, conversation.unread);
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
        let show = clone!(
            #[weak(rename_to = view)]
            self,
            #[weak]
            ui,
            #[upgrade_or]
            glib::ControlFlow::Break,
            move || {
                let recorder = view.recorder.borrow();
                let Some(recorder) = recorder.as_ref() else { return glib::ControlFlow::Break };
                let elapsed = tether_core::format_duration(recorder.elapsed().as_millis() as u64);
                // Where there's little room, the line needs it more than the word.
                let word = if ui.narrow() { "" } else { "Recording " };
                view.record_label.set_label(&format!("{word}{elapsed}"));
                view.record_levels.show(recorder.levels(view.record_levels.most()));
                glib::ControlFlow::Continue
            }
        );
        let _ = show();
        glib::timeout_add_local(Duration::from_millis(50), show);
    }

    /// Stop recording and throw it away (or hand it back).
    fn stop_recording(&self) -> Option<voice::Recorder> {
        let recorder = self.recorder.borrow_mut().take()?;
        self.show_recording(false);
        Some(recorder)
    }

    /// The keyboard is on Send meanwhile: next in line would be what throws the
    /// recording away.
    fn show_recording(&self, recording: bool) {
        self.writes.set_visible_child(if recording { &self.recording } else { &self.frame });
        self.show_send();
        if recording {
            self.send.grab_focus();
        } else {
            self.input.grab_focus();
        }
    }

    fn send_recording(self: &Rc<Self>, recorder: voice::Recorder) {
        let Some(ui) = self.ui.upgrade() else { return };
        if recorder.elapsed() < voice::SHORTEST {
            return ui.toast("Too short to send.");
        }
        self.expect(PATIENCE);
        self.down_to_what_goes();
        let reply_to = self.answered().map(|message| message.id);
        self.keep_draft();
        let (client, id) = (ui.client.clone(), self.id.clone());
        glib::spawn_future_local(async move {
            let result = rt::run(async move {
                let (bytes, duration, moments) = tokio::task::spawn_blocking(move || recorder.finish())
                    .await
                    .map_err(|error| tether_core::Error::Invalid(error.to_string()))?
                    .map_err(|error| tether_core::Error::Invalid(error.to_string()))?;
                let long = duration.as_millis() as u64;
                client.send_voice(&id, &bytes, "audio/ogg", long, &moments, reply_to.as_deref()).await
            })
            .await;
            if let Err(error) = result {
                ui.toast(&format!("Not sent: {error}"));
            }
        });
    }

    /// A voice message: play/pause, where it's at, and a slider to move through it.
    fn voice_widget(self: &Rc<Self>, ui: &Rc<Ui>, attachment: &Attachment, hue: Hue) -> gtk::Widget {
        let total = attachment.duration_ms.map(tether_core::format_duration).unwrap_or_default();
        let button = gtk::Button::new();
        show_playing(&button, false);
        button.add_css_class("voice-play");
        button.set_valign(gtk::Align::Center);
        let label = gtk::Label::builder().label(&total).xalign(0.0).build();
        label.add_css_class("numeric");
        label.add_css_class("meta");
        let length = attachment.duration_ms.filter(|ms| *ms > 0).unwrap_or(1000) as f64;
        let slider = look::Gliding::new(length, 100.0);
        slider.set_draw_value(false);
        look::scrolls_past(&slider);
        // The longer it takes, the longer the line, as far as there's room.
        let most = if ui.narrow() { 180 } else { 220 };
        slider.set_width_request(px((120 + (length / 1000.0 * 3.0) as i32).min(most)));
        slider.set_tooltip_text(Some("Move Through It"));
        slider.update_property(&[gtk::accessible::Property::Label("Where it's at")]);
        let speed = gtk::Button::builder().tooltip_text("Speed").visible(false).valign(gtk::Align::Center).build();
        speed.add_css_class("speed");
        speed.add_css_class("numeric");
        let controls = Controls { button: button.clone(), label, slider: slider.clone(), speed: speed.clone() };
        let mut voices = self.voices.borrow_mut();
        voices.retain(|_, button| button.upgrade().is_some());
        voices.insert(attachment.file_id(), button.downgrade());
        drop(voices);
        let line = gtk::Box::builder().css_classes(["voice"]).halign(gtk::Align::Start).build();
        line.append(&button);
        line.append(&look::Wave::new(&slider, &attachment.loudness, hue));
        line.append(&controls.label);
        line.append(&controls.speed);
        // Redrawn while playing: take over the new controls.
        if let Some(playing) = self.playing.borrow().as_ref().filter(|playing| playing.file_id == attachment.file_id())
        {
            *playing.controls.borrow_mut() = controls.clone();
            playing.show_speed();
            if let Some(total) = playing.player.duration() {
                slider.set_range(0.0, total.as_millis().max(1) as f64);
            }
            slider.set_value(playing.player.position().as_millis() as f64);
            if !playing.paused.get() {
                show_playing(&button, true);
            }
        }
        button.connect_clicked(clone!(
            #[weak(rename_to = view)]
            self,
            #[weak]
            ui,
            #[weak(rename_to = label)]
            controls.label,
            #[weak]
            slider,
            #[weak]
            speed,
            #[strong]
            attachment,
            move |button| {
                let current = view.playing.borrow().clone();
                if let Some(playing) = current.filter(|playing| playing.file_id == attachment.file_id()) {
                    if playing.paused.replace(!playing.paused.get()) {
                        playing.player.play();
                        playing.follow(&view.scroller);
                        show_playing(button, true);
                    } else {
                        playing.player.pause();
                        show_playing(button, false);
                    }
                    return;
                }
                // From where the slider is, unless that's the very end.
                let from = Duration::from_millis(slider.value() as u64);
                let from = (slider.value() < slider.adjustment().upper() - 500.0).then_some(from);
                let controls = Controls { button: button.clone(), label, slider, speed };
                view.start_playing(&ui, &attachment, controls, from);
            }
        ));
        slider.connect_change_value(clone!(
            #[weak(rename_to = view)]
            self,
            #[weak]
            ui,
            #[weak]
            button,
            #[weak(rename_to = label)]
            controls.label,
            #[weak]
            speed,
            #[strong]
            attachment,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |slider, _, value| {
                let to = Duration::from_millis(value.clamp(0.0, slider.adjustment().upper()) as u64);
                let current = view.playing.borrow().clone();
                match current.filter(|playing| playing.file_id == attachment.file_id()) {
                    Some(playing) => {
                        playing.moved.set(Some((Instant::now(), to.as_secs_f64() * 1000.0)));
                        if playing.player.duration().is_some() {
                            playing.player.seek(to);
                        } else {
                            playing.pending.set(Some(to));
                        }
                    }
                    // Moving it plays from there.
                    None => {
                        let controls = Controls { button, label, slider: slider.clone(), speed };
                        view.start_playing(&ui, &attachment, controls, Some(to));
                    }
                }
                glib::Propagation::Proceed
            }
        ));
        speed.connect_clicked(clone!(
            #[weak(rename_to = view)]
            self,
            move |_| {
                let playing = view.playing.borrow().clone();
                if let Some(playing) = playing {
                    playing.speed.set(voice::next_speed(playing.speed.get()));
                    playing.player.set_speed(playing.speed.get());
                    playing.show_speed();
                }
            }
        ));
        line.upcast()
    }

    /// Fetch a voice message and play it, from `from` if given.
    fn start_playing(
        self: &Rc<Self>,
        ui: &Rc<Ui>,
        attachment: &Attachment,
        controls: Controls,
        from: Option<Duration>,
    ) {
        self.stop_playing();
        let attachment = attachment.clone();
        let total = attachment.duration_ms.map(tether_core::format_duration).unwrap_or_default();
        glib::spawn_future_local(clone!(
            #[weak(rename_to = view)]
            self,
            #[weak]
            ui,
            async move {
                let Some(bytes) = files::fetch(&ui, &attachment).await else { return };
                // Someone else started meanwhile.
                if view.playing.borrow().is_some() {
                    return;
                }
                let (ended, file_id) = (Rc::downgrade(&view), attachment.file_id());
                let player = match media::Player::new(bytes, move |error| {
                    if let Some(view) = ended.upgrade() {
                        view.stop_playing();
                        if error.is_none() {
                            view.play_after(&file_id);
                        }
                    }
                }) {
                    Ok(player) => player,
                    Err(error) => return ui.toast(&format!("Couldn't play it: {error}")),
                };
                player.play();
                show_playing(&controls.button, true);
                let speed = voice::speed();
                // The speed takes a seek, too.
                let from = from.or((speed != 1.0).then_some(Duration::ZERO));
                let playing = Rc::new(Playing {
                    file_id: attachment.file_id(),
                    player,
                    paused: Cell::new(false),
                    speed: Cell::new(speed),
                    controls: RefCell::new(controls),
                    total,
                    pending: Cell::new(from),
                    moved: Cell::new(from.map(|from| (Instant::now(), from.as_secs_f64() * 1000.0))),
                    follows: Cell::default(),
                    over: Cell::default(),
                });
                playing.show_speed();
                playing.follow(&view.scroller);
                *view.playing.borrow_mut() = Some(playing.clone());
                let weak = Rc::downgrade(&playing);
                glib::timeout_add_local(Duration::from_millis(100), move || {
                    let Some(playing) = weak.upgrade().filter(|playing| !playing.over.get()) else {
                        return glib::ControlFlow::Break;
                    };
                    let length = playing.player.duration();
                    if let Some(length) = length {
                        if let Some(to) = playing.pending.take() {
                            playing.player.start_at(to.min(length), playing.speed.get());
                        }
                        let slider = &playing.controls.borrow().slider;
                        if (slider.adjustment().upper() - length.as_millis() as f64).abs() > 1.0 {
                            slider.set_range(0.0, length.as_millis().max(1) as f64);
                        }
                    }
                    let at = tether_core::format_duration(playing.player.position().as_millis() as u64);
                    let total = match length {
                        Some(total) if playing.total.is_empty() => {
                            tether_core::format_duration(total.as_millis() as u64)
                        }
                        _ => playing.total.clone(),
                    };
                    playing.controls.borrow().label.set_label(&format!("{at} / {total}"));
                    glib::ControlFlow::Continue
                });
            }
        ));
    }

    /// Stop the voice message that's playing, if any.
    fn stop_playing(&self) {
        if let Some(playing) = self.playing.borrow_mut().take() {
            playing.over.set(true);
            let controls = playing.controls.borrow().clone();
            show_playing(&controls.button, false);
            controls.label.set_label(&playing.total);
            controls.slider.set_value(0.0);
            look::shows(&controls.speed, false);
            // It may be the player saying it's done: don't drop it from inside that.
            glib::idle_add_local_once(move || drop(playing));
        }
    }

    /// Several voice messages in a row play one after another.
    fn play_after(&self, file_id: &str) {
        let next = {
            let rows = self.rows.borrow();
            let voice = |message: &Message| match &message.body {
                MessageBody::Attachment(file) if file.voice => Some(file.file_id()),
                _ => None,
            };
            let mut after = rows.iter().skip_while(|row| voice(&row.shown.message).as_deref() != Some(file_id));
            let (this, next) = (after.next(), after.next());
            this.zip(next)
                .filter(|(this, next)| this.shown.message.sender_user_id == next.shown.message.sender_user_id)
                .and_then(|(_, next)| voice(&next.shown.message))
        };
        let button = next.and_then(|next| self.voices.borrow().get(&next)?.upgrade());
        if let Some(button) = button {
            button.emit_clicked();
        }
    }

    /// Show who's typing, under the messages.
    pub fn refresh_typing(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let names = ui.client.typing(&self.id);
        let text = match names.as_slice() {
            [] => String::new(),
            [one] => format!("{one} is typing"),
            [one, two] => format!("{one} and {two} are typing"),
            _ => "Several people are typing".into(),
        };
        // Fading out, it still says who it was.
        if let Some(first) = names.first() {
            self.typing.set_label(&text);
            let face = pictures::avatar(TYPING, first, self.picture_by_name(&ui, first).as_ref());
            self.typing_face.set_child(Some(&face));
        }
        self.typing_shown.set_reveal_child(!names.is_empty());
        self.thread.tremble(!names.is_empty());
        self.show_readers();
    }

    /// Whoever in this chat has that name.
    fn picture_by_name(&self, ui: &Ui, name: &str) -> Option<gdk::Texture> {
        if name == "You" || name == ui.client.username() {
            return ui.picture(&ui.client.account().user_id);
        }
        let id = self.members.borrow().iter().find(|person| person.username == name)?.user_id.clone();
        ui.picture(&id)
    }

    /// Put everybody's picture as far down the line as they've read.
    fn show_readers(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        // They're where they write.
        let typing = ui.client.typing(&self.id);
        let rows = self.rows.borrow();
        let widget = |id: &str| rows.iter().find(|row| row.shown.message.id == id).map(|row| row.widget.clone());
        let read_by = self.read_by.borrow();
        let readers = read_by.iter().filter(|(_, name, _)| !typing.contains(name)).filter_map(|(id, name, message)| {
            let (id, name, message, picture) = (id.clone(), name.clone(), message.clone(), ui.picture(id));
            let row = widget(&message)?;
            Some(look::Reader { id, name, picture, message, row })
        });
        self.thread.set_readers(readers.collect(), widget);
    }

    /// The line through what's drawn now.
    fn show_line(self: &Rc<Self>) {
        let Some(ui) = self.ui.upgrade() else { return };
        let mut beads: Vec<Strung> = Vec::new();
        for row in self.rows.borrow().iter() {
            if let Some(last) = beads.last_mut().filter(|_| row.beads.is_empty() && row.shown.part != Part::Follows) {
                last.more.push(row.widget.clone());
            }
            beads.extend(row.beads.iter().enumerate().map(|(at, bead)| Strung {
                key: format!("{at} {}", row.shown.message.id),
                bead: bead.clone(),
                more: Vec::new(),
            }));
        }
        self.thread.set_beads(beads);
        self.show_readers();
        // Where the chat began, once there's nothing older. That names a day.
        let today = crate::clock::today();
        if self.more.get() {
            self.thread.set_beginning(None);
        } else if self.began_on.replace(today) != today || self.thread.beginning().is_none() {
            self.thread.set_beginning(self.beginning(&ui));
        }
    }

    /// Everybody has read what they wrote themselves, and of yours what they
    /// said so of.
    fn note_readers(&self, messages: &[Message]) {
        let mut read_by: Vec<(String, String, String)> = Vec::new();
        for person in self.members.borrow().iter().take(MOST_READERS) {
            let read = |message: &&Message| {
                message.sender_user_id == person.user_id
                    || message.readers.iter().any(|reader| reader.user_id == person.user_id)
            };
            // An album is all in the row of its first.
            if let Some(message) = messages.iter().rev().filter(|message| !is_event(message)).find(read) {
                read_by.push((person.user_id.clone(), person.username.clone(), message.id.clone()));
            }
        }
        *self.read_by.borrow_mut() = read_by;
    }

    /// On top of a chat: who it's with.
    fn beginning(&self, ui: &Ui) -> Option<(gtk::Widget, gtk::Widget)> {
        let conversation = self.conversation()?;
        let picture = pictures::tied(46, &conversation.title, ui.picture_of(&conversation).as_ref());
        picture.set_valign(gtk::Align::Center);
        let title = gtk::Label::builder().label(&conversation.title).xalign(0.0).css_classes(["title"]).build();
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let names: Vec<&str> = conversation.members.iter().map(|member| member.username.as_str()).collect();
        let since = self.rows.borrow().first().map(|row| day_name(row.shown.message.sent_at));
        let who = match (conversation.kind, since) {
            (ConversationKind::Group, _) => match names.split_last() {
                None => "Only you are in here.".to_owned(),
                Some((last, [])) => format!("You and {last}."),
                Some((last, others)) => format!("You, {} and {last}.", others.join(", ")),
            },
            (_, None) => format!("Say hello to {}.", conversation.title),
            (_, Some(day)) => format!("This is where the two of you began: {}.", in_a_sentence(&day)),
        };
        let words = gtk::Label::builder().label(who).xalign(0.0).wrap(true).css_classes(["said"]).build();
        let safe = gtk::Box::new(gtk::Orientation::Horizontal, px(6));
        safe.add_css_class("said");
        safe.append(&gtk::Image::from_icon_name("channel-secure-symbolic"));
        safe.append(
            &gtk::Label::builder().label("Nobody else can read what's written here.").xalign(0.0).wrap(true).build(),
        );
        let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).valign(gtk::Align::Center).build();
        column.append(&title);
        column.append(&words);
        column.append(&safe);
        let all = gtk::Box::builder().spacing(px(6)).css_classes(["beginning"]).build();
        all.append(&picture);
        all.append(&column);
        Some((all.upcast(), picture.upcast()))
    }

    /// Answer `message` with the next one, or stop (`None`).
    fn set_reply(&self, message: Option<&Message>) {
        match message {
            Some(message) => {
                self.reply_line.turn();
                self.reply_who.set_label(if message.outgoing { "yourself" } else { &message.sender_username });
                let hue = look::hue_of(&message.sender_username);
                look::wear(&self.reply_bar, hue);
                look::dye(&self.reply_who, hue, false);
                let about = message.body.preview();
                let (sign, words) = sign_of(&about);
                self.reply_sign.set_icon_name(sign);
                self.reply_sign.set_visible(sign.is_some());
                self.reply_label.set_label(words);
                let picture = match (&message.body, self.ui.upgrade()) {
                    (MessageBody::Attachment(file), Some(ui)) if file.mime.starts_with("image/") => {
                        Some(files::square(&ui, file, 24))
                    }
                    _ => None,
                };
                self.reply_picture.set_visible(picture.is_some());
                self.reply_picture.set_child(picture.as_ref());
                *self.replying_to.borrow_mut() = Some(message.clone());
                self.gently(false);
                self.reply_bar.reveal(true);
                self.input.grab_focus();
            }
            None => {
                self.replying_to.borrow_mut().take();
                self.reply_bar.reveal(false);
            }
        }
    }

    pub fn root(&self) -> &adw::ToolbarView {
        &self.root
    }

    /// With what flies through it.
    pub fn page(&self) -> &look::Air {
        &self.air
    }

    pub fn title(&self) -> String {
        self.title.label().to_string()
    }

    /// Whoever was clicked on gets to the top of the chat with them, and the
    /// line feels it.
    pub fn flight(&self, from: Whereabouts) -> Option<Flight> {
        let title = self.title();
        let picture = pictures::shown_in(&self.face);
        let thread = self.thread.downgrade();
        Some(Flight {
            from,
            to: Box::new(self.ring.clone()),
            picture: picture.or_else(|| pictures::face(&title, None))?,
            hue: look::hue_of(&title),
            arrived: Box::new(move || {
                if let Some(thread) = thread.upgrade() {
                    thread.shake_from_above(5.0);
                }
            }),
        })
    }

    /// Where the picture on top of it is.
    pub fn whereabouts(&self, pages: &Pages) -> Option<Whereabouts> {
        self.ring.whereabouts(pages)
    }

    pub fn focus_composer(&self) {
        self.input.grab_focus();
    }

    fn conversation(&self) -> Option<Conversation> {
        self.ui.upgrade()?.client.conversation(&self.id).ok()
    }

    pub fn actions(&self) -> Option<gio::SimpleActionGroup> {
        self.actions.borrow().clone()
    }

    pub fn start_call(&self, video: bool) {
        if let Some(ui) = self.ui.upgrade() {
            ui.calls.start(&self.id, video);
        }
    }

    pub fn show_details(self: &Rc<Self>, ui: &Rc<Ui>, page: Page) {
        *self.details.borrow_mut() = Rc::downgrade(&Details::show(ui, self, page));
    }

    /// It's not the open conversation any more.
    pub fn close_details(&self) {
        if let Some(details) = self.details.take().upgrade() {
            details.close();
        }
    }

    /// Draw every message anew the next time.
    fn all_stale(&self) {
        for row in self.rows.borrow_mut().iter_mut() {
            row.stale = true;
        }
    }

    /// The window became as narrow as a phone, or no longer is.
    pub fn width_changed(self: &Rc<Self>) {
        self.refresh_header();
        // Pictures are smaller then, and the lines of voice messages shorter.
        for row in self.rows.borrow_mut().iter_mut() {
            row.stale |= matches!(row.shown.message.body, MessageBody::Attachment(_));
        }
        self.reload();
    }

    /// Call them, or get into the call that goes on here.
    pub fn refresh_call(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let (active, narrow, going) = (self.active.get(), ui.narrow(), ui.call_in(&self.id));
        let to_join = going.as_ref().map(|call| call.to_join.is_some());
        let (word, what) = match to_join {
            None => ("Call", "Call"),
            Some(true) => ("Join", "Join the Call"),
            Some(false) => ("Return", "Return to the Call"),
        };
        let offers = Some((active, narrow, to_join));
        if self.offers.replace(offers) != offers {
            look::turn(&self.call);
        }
        self.call.set_visible(active);
        // It says so already, but in a narrow window.
        self.call.set_tooltip_text((narrow || what != word).then_some(what));
        if to_join == Some(true) {
            self.call.add_css_class("join");
        } else {
            self.call.remove_css_class("join");
        }
        self.call_word.set_label(word);
        self.call_word.set_visible(!narrow);
        self.video_call.set_visible(active && !narrow && going.is_none());
    }

    pub fn refresh_header(&self) {
        let (Some(conversation), Some(ui)) = (self.conversation(), self.ui.upgrade()) else { return };
        let picture = ui.picture_of(&conversation);
        let hue = look::hue_of(&conversation.title);
        look::wear(&self.root, hue);
        look::wear(&self.face, hue);
        self.ring.set_hue(hue);
        let username = ui.client.username();
        // What's sent is yours.
        look::wear(&self.send, look::hue_of(&username));
        self.thread.set_ends(hue, look::hue_of(&username));
        let mine = pictures::avatar(MINE, &username, ui.picture(&ui.client.account().user_id).as_ref());
        self.mine.set_child(Some(&mine));
        self.face.set_text(Some(&conversation.title));
        pictures::show(&self.face, picture.as_ref());
        self.hint.set_label(&format!("Message {}", conversation.title));
        let group = conversation.kind == ConversationKind::Group;
        let names: Vec<&str> = conversation.members.iter().map(|member| member.username.as_str()).collect();
        let subtitle = match conversation.kind {
            _ if conversation.state == ConversationState::Left => String::new(),
            // Who's there, while they fit; the rest are in the details.
            ConversationKind::Group if (1..=3).contains(&names.len()) => format!("{} and you", names.join(", ")),
            ConversationKind::Group => people::count(names.len() + 1),
            _ if conversation.members.iter().all(|member| member.verified) && !names.is_empty() => {
                "Safety number verified".into()
            }
            _ => String::new(),
        };
        let subtitle = match (conversation.muted, subtitle.is_empty()) {
            (true, true) => actions::muted_note(&conversation),
            (true, false) => format!("{subtitle} · {}", actions::muted_note(&conversation).to_lowercase()),
            _ => subtitle,
        };
        let says = |label: &gtk::Label, text: &str| {
            if label.label() != text {
                look::turn(label);
                label.set_label(text);
            }
        };
        says(&self.title, &conversation.title);
        // It still says so as it goes.
        if !subtitle.is_empty() {
            says(&self.subtitle, &subtitle);
        }
        self.under_name.reveal(!subtitle.is_empty());
        self.warning.set_title(conversation.warning.as_deref().unwrap_or(""));
        self.warning.set_revealed(conversation.warning.is_some());
        // Replying waits for Accept; leaving ends it.
        let active = conversation.state == ConversationState::Active;
        if self.active.replace(active) != active {
            // The messages offer replies and reactions now, or no longer.
            self.all_stale();
        }
        self.bottom.reveal(active);
        self.instead_bar.reveal(!active);
        // It's still there while it goes.
        self.instead_bar.set_can_target(!active);
        let instead = Instead {
            state: conversation.state,
            title: conversation.title.clone(),
            names: names.iter().map(|name| (*name).to_owned()).collect(),
            picture,
        };
        if !active && self.instead_of.borrow().as_ref() != Some(&instead) {
            self.instead.set_child(request::panel(&ui, &conversation).as_ref());
            *self.instead_of.borrow_mut() = Some(instead);
        }
        let narrow = ui.narrow();
        self.refresh_call();
        // Their picture isn't over the line then: the way back is.
        self.above.set_visible(!narrow);
        self.find_button.set_visible(!narrow);
        self.menu.set_menu_model(Some(&actions::menu(&conversation, actions::From::Header { narrow })));
        *self.members.borrow_mut() = conversation.members.clone();
        *self.others.borrow_mut() = if group { conversation.members } else { Vec::new() };
        if let Some(details) = self.details.borrow().upgrade() {
            details.refresh();
        }
    }

    /// Stay at the newest message or, when the person scrolled up, keep what
    /// they're looking at where it is.
    fn keep_place(self: &Rc<Self>) {
        if !self.scroller.is_mapped() {
            return;
        }
        // Laid out now, older ones and all.
        self.loading.set(false);
        self.typed.settle();
        self.follow_box();
        let adjustment = self.scroller.vadjustment();
        let bottom = (adjustment.upper() - adjustment.page_size()).max(0.0);
        // Once what's on screen is drawn, a few screens more above it, so
        // scrolling up has somewhere to go. Not while the page still comes in.
        let few = adjustment.page_size() > 0.0 && adjustment.upper() < adjustment.page_size() * 4.0;
        if few && self.more.get() && !self.fills.replace(true) {
            let view = Rc::downgrade(self);
            let wait = COMES_IN.saturating_sub(self.made.elapsed());
            glib::timeout_add_local_full(wait, glib::Priority::DEFAULT_IDLE, move || {
                if let Some(view) = view.upgrade() {
                    view.fills.set(false);
                    if view.more.replace(false) {
                        view.load_older();
                    }
                }
                glib::ControlFlow::Break
            });
        }
        // The oldest ones go as new ones come. The others glide from where they
        // were.
        let before = self.before.take().filter(|_| self.gliding.get() != Glide::No);
        let moved = before.and_then(|(id, y)| {
            let rows = self.rows.borrow();
            let row = |id: &String| rows.iter().find(|row| row.shown.message.id == *id).map(|row| row.widget.clone());
            Some(self.top_of(&id.as_ref().map_or_else(|| self.thread.beginning(), row)?)? - y)
        });
        // Unless they glide they aren't below their place.
        let least = if self.gliding.get() == Glide::No { 0.0 } else { -adjustment.page_size() };
        let value = (self.at() + moved.unwrap_or(0.0)).clamp(least, bottom);
        if (value - self.at()).abs() >= 0.5 {
            // Looked at again after the layout this causes.
            return self.place(value);
        }
        let begins = self.begins.take();
        if self.gliding.get() == Glide::Wanted {
            self.set_out(begins);
        }
        let seeks = self.seeks.borrow().is_some();
        if self.stick_to_bottom.get() || seeks {
            self.anchor.take();
            // The first bit of a way up is still close to the end.
            if self.gliding.get() == Glide::Running || self.wheel.turns() {
                return;
            }
            let there = if seeks { self.goal() } else { bottom };
            if (there - self.at()).abs() >= 0.5 {
                // Looked at again after the layout this causes.
                return self.place(there);
            }
            if !seeks {
                return;
            }
            // It's there, and stays there.
            self.seeks.take();
            if self.until.get().is_none() && there >= bottom - 1.0 {
                self.stick_to_bottom.set(true);
                // Not from inside a layout.
                let view = Rc::downgrade(self);
                glib::idle_add_local_once(move || {
                    if let Some(view) = view.upgrade() {
                        view.show_down();
                    }
                });
            }
        }
        let moved = self.anchor.borrow().as_ref().and_then(|anchor| {
            let rows = self.rows.borrow();
            let row = rows.iter().find(|row| row.shown.message.id == anchor.id)?;
            Some(self.top_of(&row.widget)? - anchor.y)
        });
        if let Some(moved) = moved {
            let value = (adjustment.value() + moved).clamp(0.0, bottom);
            if (value - adjustment.value()).abs() >= 1.0 {
                // Looked at again after the layout this causes.
                return self.place(value);
            }
        }
        // The first message that starts in view: one further up may grow.
        let rows = self.rows.borrow();
        let first = rows.partition_point(|row| self.top_of(&row.widget).is_some_and(|y| y < 0.0));
        *self.anchor.borrow_mut() = rows.get(first).or(rows.last()).and_then(|row| {
            let y = self.top_of(&row.widget)?;
            Some(Anchor { id: row.shown.message.id.clone(), y, value: adjustment.value() })
        });
    }

    /// Take a message off the screen. If it has the keyboard focus (a
    /// button in it was clicked), GTK would give the focus to the whole list
    /// and scroll to its top; it goes to the message's new version, or else
    /// the text box, without scrolling.
    fn remove_row(&self, row: &gtk::Widget, replacement: Option<&gtk::Widget>) {
        let focused =
            row.root().and_then(|root| root.focus()).is_some_and(|focus| focus == *row || focus.is_ancestor(row));
        if !focused {
            self.take_out(row);
            return;
        }
        self.without_scrolling(|| {
            if !replacement.is_some_and(|widget| widget.child_focus(gtk::DirectionType::TabForward)) {
                self.input.grab_focus();
            }
            self.take_out(row);
        });
    }

    /// GTK brings whatever gets the focus into view, from one frame to the
    /// next. Not if it gets it in here.
    fn without_scrolling(&self, focuses: impl FnOnce()) {
        let viewport = self.scroller.child().and_downcast::<gtk::Viewport>();
        let scrolls = |scrolls| viewport.iter().for_each(|viewport| viewport.set_scroll_to_focus(scrolls));
        scrolls(false);
        focuses();
        scrolls(true);
    }

    /// Out of its block; a block left empty goes too.
    fn take_out(&self, row: &gtk::Widget) {
        let Some(block) = row.parent().and_downcast::<gtk::Box>() else { return };
        block.remove(row);
        if block.first_child().is_some() {
            return;
        }
        self.messages.remove(&block);
        let at = self.blocks.borrow().iter().position(|other| *other == block);
        match at {
            Some(0) => {
                self.blocks.borrow_mut().pop_front();
                self.first_row.set(self.first_row.get() + 1);
            }
            Some(at) => {
                self.blocks.borrow_mut().remove(at);
                self.number_blocks(at);
            }
            None => {}
        }
    }

    /// Gives the blocks from there on the grid rows they belong in.
    fn number_blocks(&self, from: usize) {
        let Some(layout) = self.messages.layout_manager() else { return };
        let first = self.first_row.get();
        for (at, block) in self.blocks.borrow().iter().enumerate().skip(from) {
            let row = first + at as i32;
            if let Ok(child) = layout.layout_child(block).downcast::<gtk::GridLayoutChild>()
                && child.row() != row
            {
                child.set_row(row);
            }
        }
    }

    /// A new block, at that place among the others.
    fn new_block(&self, at: usize) -> gtk::Box {
        let block = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).build();
        let count = self.blocks.borrow().len();
        let at = at.min(count);
        // On top: the others keep their rows.
        if at == 0 && count > 0 {
            self.first_row.set(self.first_row.get() - 1);
        }
        self.messages.attach(&block, 0, self.first_row.get() + at as i32, 1, 1);
        self.blocks.borrow_mut().insert(at, block.clone());
        self.number_blocks(at + 1);
        block
    }

    /// Where a block is among the others.
    fn block_at(&self, block: &gtk::Widget) -> Option<usize> {
        self.blocks.borrow().iter().position(|other| other.upcast_ref::<gtk::Widget>() == block)
    }

    /// The block shown before or after this one.
    fn next_block(&self, block: &gtk::Widget, after: bool) -> Option<gtk::Box> {
        let at = self.block_at(block)?;
        let at = if after { at + 1 } else { at.checked_sub(1)? };
        self.blocks.borrow().get(at).cloned()
    }

    /// Whether a message's row comes right after that one (or first).
    fn follows(&self, row: &gtk::Widget, above: Option<&gtk::Widget>) -> bool {
        let Some(block) = row.parent() else { return false };
        if block.parent().as_ref() != Some(self.messages.upcast_ref()) {
            return false;
        }
        let before = row.prev_sibling().or_else(|| self.next_block(&block, false).and_then(|block| block.last_child()));
        before.as_ref() == above
    }

    /// Put a message's row right after that one (or first). Rows are kept in
    /// blocks: GTK lays a block out again only when something in it changes.
    fn place_row(&self, row: &gtk::Widget, above: Option<&gtk::Widget>) {
        if let Some(above) = above
            && above.parent().is_some()
            && above.parent() == row.parent()
        {
            if let Some(block) = above.parent().and_downcast::<gtk::Box>() {
                block.reorder_child_after(row, Some(above));
            }
            return;
        }
        if row.parent().is_some() {
            self.take_out(row);
        }
        let full = |block: &gtk::Box| {
            let mut count = 0;
            let mut child = block.first_child();
            while let Some(current) = child {
                count += 1;
                child = current.next_sibling();
            }
            count >= BLOCK
        };
        let (block, after) = match above.and_then(|above| Some((above, above.parent()?.downcast::<gtk::Box>().ok()?))) {
            Some((above, block)) if full(&block) => {
                let at = self.block_at(block.upcast_ref()).map_or(usize::MAX, |at| at + 1);
                if above.next_sibling().is_none() {
                    // That's its last: a new block after it.
                    (self.new_block(at), None)
                } else {
                    // What comes after it moves to a block of its own.
                    let rest = self.new_block(at);
                    self.without_scrolling(|| {
                        while let Some(next) = above.next_sibling() {
                            block.remove(&next);
                            rest.append(&next);
                        }
                    });
                    (block, Some(above.clone()))
                }
            }
            Some((above, block)) => (block, Some(above.clone())),
            None => {
                let first = self.blocks.borrow().front().filter(|first| !full(first)).cloned();
                (first.unwrap_or_else(|| self.new_block(0)), None)
            }
        };
        block.insert_child_after(row, after.as_ref());
    }

    /// How far below the top of the view a message starts.
    fn top_of(&self, row: &gtk::Widget) -> Option<f64> {
        row.compute_point(&self.scroller, &gtk::graphene::Point::zero()).map(|point| f64::from(point.y()))
    }

    /// How far down the messages are scrolled, or less than nothing if they're
    /// that far below their place, as there's nothing to scroll.
    fn at(&self) -> f64 {
        self.scroller.vadjustment().value() - self.thread.under()
    }

    /// Scroll there, without it counting as the person's doing.
    fn place(&self, value: f64) {
        self.thread.set_under((-value).max(0.0));
        let (adjustment, value) = (self.scroller.vadjustment(), value.max(0.0));
        let (when, at, speed) = self.motion.get();
        self.motion.set((when, at + value - adjustment.value(), speed));
        self.placing.set(true);
        adjustment.set_value(value);
        self.placing.set(false);
    }

    /// Where the person scrolled to, and how fast they're going.
    fn note_motion(&self, value: f64) {
        let Some(clock) = self.scroller.frame_clock() else { return };
        let now = clock.frame_time();
        let (when, at, speed) = self.motion.get();
        let seconds = (now - when) as f64 / 1e6;
        let speed = match seconds {
            // The same frame: what it was.
            s if s <= 0.0 => speed,
            // A while since: starting from still.
            s if s > 0.1 => 0.0,
            s => 0.5 * speed + 0.5 * (value - at) / s,
        };
        self.motion.set((now, value, speed));
    }

    /// A fling GTK is carrying on with right now, and how fast.
    fn fling_speed(&self) -> Option<f64> {
        let now = self.scroller.frame_clock()?.frame_time();
        let (when, _, speed) = self.motion.get();
        (self.flung.get() && now - when < 50_000 && speed.abs() > 20.0).then_some(speed)
    }

    /// Carry on a fling that GTK was gliding: GTK keeps its own idea of
    /// where the view is, and would put it back after messages arrive above.
    /// Slows down as GTK's do.
    fn keep_flinging(self: &Rc<Self>, speed: f64) {
        let was = self.scroller.is_kinetic_scrolling();
        // Turning it off stops GTK's.
        self.scroller.set_kinetic_scrolling(!was);
        self.scroller.set_kinetic_scrolling(was);
        self.flung.set(false);
        if self.momentum.replace(true) {
            return;
        }
        let view = Rc::downgrade(self);
        // No faster than a hard flick.
        let speed = Cell::new(speed.clamp(-MAX_FLING, MAX_FLING));
        let last: Cell<Option<i64>> = Cell::new(None);
        // At the top, the older messages may not be laid out yet.
        let waited = Cell::new(0);
        self.scroller.add_tick_callback(move |scroller, clock| {
            let Some(view) = view.upgrade() else { return glib::ControlFlow::Break };
            let now = clock.frame_time();
            let seconds = last.get().map_or(1.0 / 60.0, |last| ((now - last) as f64 / 1e6).min(0.1));
            last.set(Some(now));
            speed.set(speed.get() * (-4.0 * seconds).exp());
            let speed = speed.get();
            let adjustment = scroller.vadjustment();
            let bottom = (adjustment.upper() - adjustment.page_size()).max(0.0);
            let next = (adjustment.value() + speed * seconds).clamp(0.0, bottom);
            if next == adjustment.value() && waited.get() < 10 {
                waited.set(waited.get() + 1);
                return glib::ControlFlow::Continue;
            }
            if !view.momentum.get() || speed.abs() < 20.0 || next == adjustment.value() {
                view.momentum.set(false);
                return glib::ControlFlow::Break;
            }
            waited.set(0);
            // As if the person scrolled: the place is kept, more load.
            adjustment.set_value(next);
            glib::ControlFlow::Continue
        });
    }

    /// One that's running already gets there, too.
    fn want_glide(&self) {
        self.gentle.set(false);
        if self.gliding.get() != Glide::Running {
            self.gliding.set(Glide::Wanted);
        }
    }

    /// What's below the messages: that takes room from them.
    fn below(&self) -> [&look::Eased; 3] {
        [&self.typed, &self.reply_bar, &self.picked_bar]
    }

    /// How much room the messages are still going to get from there.
    fn sinks(&self) -> f64 {
        self.below().into_iter().chain([&self.bottom, &self.instead_bar]).map(look::Eased::sinks).sum()
    }

    /// Where the newest message is in view, once what's below has its height.
    fn end(&self) -> f64 {
        let adjustment = self.scroller.vadjustment();
        adjustment.upper() - adjustment.page_size() - self.sinks()
    }

    /// Where the messages are going: down to the newest one, or to the one
    /// that's looked for. That's the same wherever they are at the moment: GTK
    /// only puts them at whole pixels.
    fn goal(&self) -> f64 {
        let seeks = self.seeks.borrow();
        let Some((id, below)) = seeks.as_ref() else { return self.end() };
        let adjustment = self.scroller.vadjustment();
        let rows = self.rows.borrow();
        let row = rows.iter().find(|row| row.shown.message.id == *id);
        let top = row.and_then(|row| row.widget.compute_point(&self.thread, &gtk::graphene::Point::zero()));
        let there = top.map_or(self.at(), |top| f64::from(top.y()) - self.thread.under().round() - below);
        there.round().clamp(0.0, (adjustment.upper() - adjustment.page_size()).max(0.0))
    }

    /// Everything has its place now: glide to where the messages are to be,
    /// from where they are, or from that far away.
    fn set_out(self: &Rc<Self>, begins: Option<f64>) {
        self.gliding.set(Glide::No);
        let wanted = self.stick_to_bottom.get() || self.seeks.borrow().is_some();
        if !wanted || !self.scroller.settings().is_gtk_enable_animations() {
            return;
        }
        let adjustment = self.scroller.vadjustment();
        let (value, goal, page) = (self.at(), self.goal(), adjustment.page_size());
        // From far away, only the last of the way is gone: all of it would
        // just be a blur.
        let left = begins.unwrap_or(value - goal).clamp(-page, page);
        if left.abs() <= 2.0 && self.sinks().abs() <= 2.0 {
            return;
        }
        if (goal + left - value).abs() >= 0.5 {
            self.place(goal + left);
        }
        self.gliding.set(Glide::Running);
        self.glide();
    }

    /// Ease to where they're going, unless the person scrolls. What's written
    /// in gets lower meanwhile, by the same rule: side by side with that, the
    /// messages only go the way that's left.
    fn glide(self: &Rc<Self>) {
        let Some(clock) = self.scroller.frame_clock() else { return self.gliding.set(Glide::No) };
        let this = self.glides.get().wrapping_add(1);
        self.glides.set(this);
        let (way, last) = (Cell::new(look::Way::default()), Cell::new(clock.frame_time()));
        let view = Rc::downgrade(self);
        self.scroller.add_tick_callback(move |scroller, clock| {
            let Some(view) = view.upgrade() else { return glib::ControlFlow::Break };
            if view.gliding.get() != Glide::Running || view.glides.get() != this {
                return glib::ControlFlow::Break;
            }
            let seeks = view.seeks.borrow().is_some();
            if !view.stick_to_bottom.get() && !seeks {
                view.gliding.set(Glide::No);
                return glib::ControlFlow::Break;
            }
            let now = clock.frame_time();
            let (goal, mut going) = (view.goal(), way.get());
            going.left = view.at() - goal;
            let pull = if view.gentle.get() { look::GENTLY } else { look::PULL };
            going.go_on(pull, (now - last.replace(now)) as f64 / 1e6);
            way.set(going);
            let there = going.is_done();
            view.place(if there { goal } else { goal + going.left });
            if !there || !seeks && view.sinks() != 0.0 {
                return glib::ControlFlow::Continue;
            }
            view.gliding.set(Glide::No);
            // From now on it's kept there.
            scroller.queue_allocate();
            glib::ControlFlow::Break
        });
    }

    /// The last `count` messages (from before `before`), and the rest of what
    /// the first of them belongs to. Also whether there are any before those.
    fn read(&self, ui: &Ui, before: Option<i64>, count: u32) -> tether_core::Result<(Vec<Message>, bool)> {
        let messages = ui.client.messages(&self.id, before, count)?;
        let more = messages.len() as u32 >= count;
        let first = messages.first().filter(|_| more);
        if !first.is_some_and(|first| first.body == MessageBody::Deleted || album_of(first).is_some()) {
            return Ok((messages, more));
        }
        let asked = count + TOGETHER;
        let mut messages = ui.client.messages(&self.id, before, asked)?;
        let more = messages.len() as u32 >= asked;
        let from = whole_from(&messages, messages.len().saturating_sub(count as usize));
        messages.drain(..from);
        Ok((messages, more || from > 0))
    }

    pub fn reload(self: &Rc<Self>) {
        let Some(ui) = self.ui.upgrade() else { return };
        let before = self.until.get().map(|until| until.saturating_add(1));
        let (messages, more) = match self.read(&ui, before, self.limit.get()) {
            Ok(read) => read,
            Err(error) => return ui.toast(&error.to_string()),
        };
        self.more.set(more);
        let first = !self.drawn.replace(true);
        // Something's new only if somebody sees it come.
        let news = !first && !self.older.get() && self.scroller.is_mapped();
        let last = self.rows.borrow().last().map(|row| row.shown.message.id.clone());
        let before = match self.rows.borrow().iter().rfind(|row| row.widget.height() > 0) {
            Some(row) => Some((Some(row.shown.message.id.clone()), row.widget.clone())),
            None => self.thread.beginning().map(|beginning| (None, beginning)),
        };
        let before = before.and_then(|(id, widget)| Some((id, self.top_of(&widget)?)));
        let typing = self.editing.borrow().as_ref().is_some_and(|editing| editing.editor.has_focus());
        let mut old: HashMap<String, Row> =
            self.rows.take().into_iter().map(|row| (row.shown.message.id.clone(), row)).collect();
        // Ones no longer shown go first: left in place, the one after each
        // would look out of place, and so would every one after that.
        let wanted: HashSet<&str> = messages.iter().map(|message| message.id.as_str()).collect();
        let gone: Vec<String> = old.keys().filter(|id| !wanted.contains(id.as_str())).cloned().collect();
        for id in gone {
            if let Some(row) = old.remove(&id) {
                self.remove_row(&row.widget, None);
            }
            self.bubbles.borrow_mut().remove(&id);
            self.videos.borrow_mut().remove(&id);
            self.albums.borrow_mut().remove(&id);
        }
        let mut rows = Vec::with_capacity(messages.len());
        let mut above: Option<gtk::Widget> = None;
        let mut slow = false;
        let mut previous: Option<&Message> = None;
        let parts = parts(&messages, self.new_from.borrow().as_deref());
        for (index, message) in messages.iter().enumerate() {
            slow |= message.status == MessageStatus::Sending && !sending_slowly(message);
            let new = parts[index].has(message, self.new_from.borrow().as_deref());
            let shown = shown(&ui, message, previous, parts[index].clone(), new);
            let row = match old.remove(&message.id) {
                Some(row) if row.shown == shown && !row.stale => row,
                // Its menu would close: once that's done.
                Some(row) if self.has_menu(&message.id) => Row { stale: true, ..row },
                // How far it is, as it's sent: not a reason to draw it all.
                Some(Row {
                    notes: Some(notes),
                    stale: false,
                    shown: before,
                    widget,
                    label,
                    parts,
                    beads,
                    received_at,
                    comes,
                }) if before.same_but_for_notes(&shown) && !shown.notes.is_empty() => {
                    notes.set_label(&shown.notes);
                    Row { notes: Some(notes), stale: false, shown, widget, label, parts, beads, received_at, comes }
                }
                before => {
                    // It may not have had a place yet.
                    let seen = |row: &&Row| !self.older.get() && row.widget.is_mapped() && row.widget.height() > 0;
                    let seen = before.as_ref().filter(seen);
                    let Drawn { widget, label, notes, parts, beads } = self.message_widget(&ui, &shown, seen);
                    let comes = match &before {
                        // A file is drawn once more as soon as it's on the server.
                        Some(row) => row.comes.clone(),
                        None => news.then(look::Since::default),
                    };
                    if let Some(since) = &comes {
                        if self.air.brings(&message.id, &widget) {
                            since.set(since.get().or(Some(glib::monotonic_time())));
                        } else {
                            look::come_up(&widget, since);
                        }
                    }
                    self.place_row(&widget, above.as_ref());
                    if let Some(before) = before {
                        let rows = (widget.downcast_ref(), before.widget.downcast_ref::<look::Melts>());
                        if let (Some(row), Some(before)) = rows {
                            look::Melts::instead_of(row, before);
                        }
                        self.remove_row(&before.widget, Some(&widget));
                    }
                    let received_at = message.received_at;
                    Row { shown, widget, label, notes, parts, beads, received_at, comes, stale: false }
                }
            };
            if !self.follows(&row.widget, above.as_ref()) {
                self.place_row(&row.widget, above.as_ref());
            }
            above = Some(row.widget.clone());
            rows.push(row);
            previous = Some(message);
        }
        for (id, row) in old {
            self.remove_row(&row.widget, None);
            self.bubbles.borrow_mut().remove(&id);
            self.videos.borrow_mut().remove(&id);
            self.albums.borrow_mut().remove(&id);
        }
        if !first && !self.older.get() && !self.stick_to_bottom.get() && last.is_some() {
            let known = rows.iter().rposition(|row| Some(&row.shown.message.id) == last.as_ref());
            let came = rows.iter().skip(known.map_or(rows.len(), |at| at + 1));
            let came = came.filter(|row| {
                !row.shown.message.outgoing && !matches!(row.shown.message.body, MessageBody::Notice { .. })
            });
            self.missed.set(self.missed.get() + came.count() as u32);
            self.show_down();
        }
        let newest = rows.last().filter(|row| !first && Some(&row.shown.message.id) != last.as_ref());
        let mine = newest.is_some_and(|row| row.shown.message.outgoing);
        if mine {
            self.wait(false);
        }
        if news && newest.is_some() && self.before.borrow().is_none() {
            *self.before.borrow_mut() = before;
        }
        if news && newest.is_some() && self.gliding.get() == Glide::No {
            self.gliding.set(Glide::Wanted);
            self.gentle.set(true);
            self.thread.shake(if mine { 8.0 } else { 6.0 });
        }
        self.went(|id| rows.iter().any(|row| row.shown.message.id == id));
        *self.rows.borrow_mut() = rows;
        if let Some(editing) = self.editing.borrow().as_ref().filter(|editing| typing && !editing.editor.has_focus()) {
            self.without_scrolling(|| {
                editing.editor.grab_focus();
            });
        }
        self.note_readers(&messages);
        self.show_line();
        let gone = self.editing.borrow().as_ref().is_some_and(|editing| {
            !self.rows.borrow().iter().any(|row| row.shown.message.id == editing.id && editable(&row.shown.message))
        });
        if gone && self.editing.take().is_some_and(|editing| editing.editor.has_focus()) {
            self.focus_composer();
        }
        if self.selection.borrow().is_some() {
            self.show_selection();
        }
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

    /// Draw another page of older messages; what's on screen stays put.
    fn load_older(self: &Rc<Self>) {
        let Some(ui) = self.ui.upgrade() else { return };
        let fling = self.fling_speed();
        // From the first one shown back: ones that came at the same moment
        // as it may be shown already.
        let (oldest, shown_already) = {
            let rows = self.rows.borrow();
            let Some(oldest) = rows.first().map(|row| row.received_at) else { return };
            let shown_already: HashSet<String> = rows
                .iter()
                .take_while(|row| row.received_at == oldest)
                .map(|row| row.shown.message.id.clone())
                .collect();
            (oldest, shown_already)
        };
        let asked = OLDER + shown_already.len() as u32;
        let (mut older, more) = match self.read(&ui, Some(oldest.saturating_add(1)), asked) {
            Ok(read) => read,
            Err(error) => return ui.toast(&error.to_string()),
        };
        self.more.set(more);
        older.retain(|message| !shown_already.contains(&message.id));
        if older.is_empty() {
            return;
        }
        let mut rows = Vec::with_capacity(older.len() + self.rows.borrow().len());
        // In a block of their own, on top.
        let block = self.new_block(0);
        let mut previous: Option<&Message> = None;
        let parts = parts(&older, self.new_from.borrow().as_deref());
        for (index, message) in older.iter().enumerate() {
            let new = parts[index].has(message, self.new_from.borrow().as_deref());
            let shown = shown(&ui, message, previous, parts[index].clone(), new);
            let Drawn { widget, label, notes, parts, beads } = self.message_widget(&ui, &shown, None);
            block.append(&widget);
            let received_at = message.received_at;
            rows.push(Row { shown, widget, label, notes, parts, beads, received_at, comes: None, stale: false });
            previous = Some(message);
        }
        // What was first may now carry on from the one before it.
        let joined = self.rows.borrow().first().and_then(|first| {
            let previous = older.last()?;
            let joins = first.shown.heading && !first.shown.new && continues(previous, &first.shown.message);
            let day = first.shown.day.clone().filter(|_| !same_day(previous.sent_at, first.shown.message.sent_at));
            (joins || day != first.shown.day).then(|| Shown {
                message: first.shown.message.clone(),
                part: first.shown.part.clone(),
                time: first.shown.time.clone(),
                day,
                new: first.shown.new,
                heading: first.shown.heading && !joins,
                notes: first.shown.notes.clone(),
                picture: first.shown.picture.clone().filter(|_| !joins),
                in_call: first.shown.in_call,
            })
        });
        if let Some(shown) = joined {
            let Drawn { widget, label, notes, parts, beads } = self.message_widget(&ui, &shown, None);
            let old = {
                let mut current = self.rows.borrow_mut();
                let first = &mut current[0];
                self.place_row(&widget, Some(&first.widget));
                let old = std::mem::replace(&mut first.widget, widget.clone());
                first.shown = shown;
                first.label = label;
                first.notes = notes;
                first.parts = parts;
                first.beads = beads;
                old
            };
            self.remove_row(&old, Some(&widget));
        }
        rows.append(&mut self.rows.borrow_mut());
        self.limit.set(rows.len() as u32);
        *self.rows.borrow_mut() = rows;
        // Whoever hasn't read any of the newer ones is up here.
        let known = self.read_by.take();
        self.note_readers(&older);
        self.read_by.borrow_mut().retain(|(id, ..)| !known.iter().any(|(other, ..)| other == id));
        self.read_by.borrow_mut().extend(known);
        self.show_line();
        // Not more until these have their places.
        self.loading.set(true);
        // Going up: on it goes, from where it was, over the new ones.
        if let Some(speed) = fling.filter(|speed| *speed < 0.0) {
            self.keep_flinging(speed);
        }
    }

    /// On the way down after going far back: the next ones after those drawn.
    fn load_newer(self: &Rc<Self>) {
        let (Some(ui), Some(until)) = (self.ui.upgrade(), self.until.get()) else { return };
        let newer = match ui.client.messages_after(&self.id, until, OLDER) {
            Ok(messages) => messages,
            Err(error) => return ui.toast(&error.to_string()),
        };
        self.until.set(newer.last().filter(|_| newer.len() == OLDER as usize).map(|last| last.received_at));
        self.limit.set((self.rows.borrow().len() + newer.len()) as u32);
        self.redraw();
        // Not more until these have their places.
        self.loading.set(true);
    }

    /// Draw what there is now, without anything coming in as if it were new.
    fn redraw(self: &Rc<Self>) {
        self.older.set(true);
        self.reload();
        self.older.set(false);
    }

    /// Draw the newest messages again after going far back, by a jump or by
    /// scrolling.
    fn back_to_newest(self: &Rc<Self>) {
        self.seeks.take();
        // From further up, or as far from the end as it was.
        let away = self.at() - self.end();
        let away = if self.until.get().is_some() { f64::MIN } else { away };
        let many = self.limit.get() > MANY && self.selection.borrow().is_none();
        if self.until.take().is_some() || many {
            self.limit.set(PAGE);
            self.redraw();
            self.begins.set(Some(away));
        }
    }

    /// Draw only what's around a message far back.
    fn draw_around(self: &Rc<Self>, ui: &Rc<Ui>, id: &str) {
        let Ok(Some(message)) = ui.client.message(&self.id, id) else { return };
        let newer = self.rows.borrow().last().is_some_and(|last| last.shown.message.received_at < message.received_at);
        let after = ui.client.messages_after(&self.id, message.received_at, PAGE).unwrap_or_default();
        self.until.set(after.last().filter(|_| after.len() == PAGE as usize).map(|last| last.received_at));
        self.limit.set(PAGE + after.len() as u32);
        self.redraw();
        self.loading.set(true);
        // It comes from the side it was on.
        self.begins.set(Some(if newer { f64::MIN } else { f64::MAX }));
    }

    /// The row a message is shown in (another's, for the rest of an album),
    /// and whose that is.
    fn row_of(&self, id: &str) -> Option<(gtk::Widget, String)> {
        let rows = self.rows.borrow();
        let at = rows.iter().position(|row| row.shown.message.id == id)?;
        let shows = |row: &&Row| match &row.shown.part {
            Part::Follows => false,
            Part::Leads(members) => members.iter().any(|member| member.id == id),
            // One before it, for the rest of a run of deleted ones.
            Part::Gone(_) => true,
            Part::Alone => row.shown.message.id == id,
        };
        let row = rows[..=at].iter().rev().find(shows)?;
        Some((row.widget.clone(), row.shown.message.id.clone()))
    }

    /// Drag across messages to select them, like text in a document;
    /// Ctrl+C copies, Ctrl+A (with nothing typed) selects everything.
    fn add_selecting(self: &Rc<Self>) {
        // Dragging from these does something else.
        let busy = |view: &Self, x: f64, y: f64| {
            let mut widget = view.messages.pick(x, y, gtk::PickFlags::DEFAULT);
            while let Some(current) = widget {
                if current.is::<gtk::Button>() || current.is::<gtk::Scale>() || current.is::<gtk::TextView>() {
                    return true;
                }
                widget = current.parent();
            }
            false
        };
        let drag = gtk::GestureDrag::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        drag.connect_drag_begin(clone!(
            #[weak(rename_to = view)]
            self,
            move |drag, x, y| {
                // A finger scrolls.
                let touch = drag.device().is_some_and(|device| device.source() == gdk::InputSource::Touchscreen);
                if touch || busy(&view, x, y) {
                    drag.set_state(gtk::EventSequenceState::Denied);
                } else if view.text_at(x, y).is_some() {
                    // A link would keep the press to itself, and couldn't be
                    // dragged from; `click` below opens it instead.
                    drag.set_state(gtk::EventSequenceState::Claimed);
                }
            }
        ));
        drag.connect_drag_update(clone!(
            #[weak(rename_to = view)]
            self,
            move |drag, across, down| {
                let Some((x, y)) = drag.start_point() else { return };
                if view.dragging.get().is_none() {
                    if !view.messages.drag_check_threshold(0, 0, across as i32, down as i32) {
                        return;
                    }
                    let Some(anchor) = view.spot_at(x, y) else { return };
                    drag.set_state(gtk::EventSequenceState::Claimed);
                    *view.selection.borrow_mut() = Some(Selection { head: anchor.clone(), anchor });
                    view.keys_to_selection();
                    view.dragging.set(Some((0.0, 0.0)));
                    view.scroll_while_dragging();
                }
                let point = gtk::graphene::Point::new((x + across) as f32, (y + down) as f32);
                if let Some(point) = view.messages.compute_point(&view.scroller, &point) {
                    view.dragging.set(Some((f64::from(point.x()), f64::from(point.y()))));
                }
                view.select_to_pointer();
            }
        ));
        let stop = clone!(
            #[weak(rename_to = view)]
            self,
            move || view.dragging.set(None)
        );
        drag.connect_end({
            let stop = stop.clone();
            move |_, _| stop()
        });
        drag.connect_cancel(move |_, _| stop());
        self.messages.add_controller(drag.clone());

        // Click: select nothing. Twice: a word. Three times: the message.
        let click = gtk::GestureClick::builder()
            .button(gdk::BUTTON_PRIMARY)
            .propagation_phase(gtk::PropagationPhase::Capture)
            .build();
        click.connect_pressed(clone!(
            #[weak(rename_to = view)]
            self,
            move |_, presses, x, y| {
                let mut selection = None;
                if presses > 1
                    && !busy(&view, x, y)
                    && let Some(spot) = view.spot_at(x, y)
                {
                    let rows = view.rows.borrow();
                    let text = rows
                        .iter()
                        .find(|row| row.shown.message.id == spot.message)
                        .and_then(|row| row.label.as_ref())
                        .map(|label| label.text());
                    if let Some(text) = text {
                        let (start, end) = if presses == 2 { selection::word(&text, spot.at) } else { (0, text.len()) };
                        let spot = |at| Spot { message: spot.message.clone(), at };
                        selection = Some(Selection { anchor: spot(start), head: spot(end) });
                    }
                }
                if selection.is_some() {
                    view.keys_to_selection();
                }
                *view.selection.borrow_mut() = selection;
                view.show_selection();
            }
        ));
        click.connect_released(clone!(
            #[weak(rename_to = view)]
            self,
            move |_, presses, x, y| {
                if presses == 1
                    && view.dragging.get().is_none()
                    && view.selection.borrow().is_none()
                    && let Some((label, x, y)) = view.text_at(x, y)
                    && let Some(link) = selection::link_at(&label, x, y)
                {
                    let window = view.root.root().and_downcast::<gtk::Window>();
                    gtk::UriLauncher::new(&link).launch(window.as_ref(), gio::Cancellable::NONE, |_| {});
                }
            }
        ));
        self.messages.add_controller(click.clone());
        // Together: one taking the press doesn't take it from the other.
        click.group_with(&drag);

        // A click anywhere else in the conversation, like beside the
        // messages, selects nothing too.
        let elsewhere = gtk::GestureClick::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        elsewhere.connect_pressed(clone!(
            #[weak(rename_to = view)]
            self,
            move |_, _, x, y| {
                let on_messages = view
                    .root
                    .pick(x, y, gtk::PickFlags::DEFAULT)
                    .is_some_and(|widget| widget == view.messages || widget.is_ancestor(&view.messages));
                if !on_messages && view.selection.take().is_some() {
                    view.show_selection();
                }
            }
        ));
        self.root.add_controller(elsewhere);

        // Wherever the keyboard is in the conversation, usually the composer.
        let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        keys.connect_key_pressed(clone!(
            #[weak(rename_to = view)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |keys, key, _, state| {
                let control = state.contains(gdk::ModifierType::CONTROL_MASK);
                let buffer = view.input.buffer();
                // Ctrl+C and Ctrl+A by the key's place too, as GTK's own
                // shortcuts go: with a Russian or Greek layout on, the key
                // marked C doesn't give a "c".
                let event = keys.current_event().and_then(|event| event.downcast::<gdk::KeyEvent>().ok());
                let by_place = [gdk::Key::c, gdk::Key::a].into_iter().find(|wanted| {
                    event.as_ref().is_some_and(|event| {
                        event.matches(*wanted, gdk::ModifierType::CONTROL_MASK) != gdk::KeyMatch::None
                    })
                });
                match by_place.unwrap_or_else(|| key.to_lower()) {
                    gdk::Key::c if control && !buffer.has_selection() && view.selection.borrow().is_some() => {
                        let text = view.selected_text();
                        if text.is_empty() {
                            return glib::Propagation::Proceed;
                        }
                        view.root.clipboard().set_text(&text);
                    }
                    gdk::Key::a if control && buffer.char_count() == 0 && !view.writes_elsewhere() => {
                        view.select_all();
                    }
                    gdk::Key::Escape if view.selection.borrow().is_some() => {
                        view.selection.take();
                        view.show_selection();
                    }
                    _ => return glib::Propagation::Proceed,
                }
                glib::Propagation::Stop
            }
        ));
        self.root.add_controller(keys);
        // Selecting in the composer instead.
        self.input.buffer().connect_has_selection_notify(clone!(
            #[weak(rename_to = view)]
            self,
            move |buffer| {
                if buffer.has_selection() && view.selection.take().is_some() {
                    view.show_selection();
                }
            }
        ));
    }

    /// Ctrl+C goes to the selected messages: the composer's own selection
    /// would win, and the keyboard may be outside the conversation (the chat
    /// list after picking a chat), where its keys never arrive.
    fn keys_to_selection(&self) {
        let buffer = self.input.buffer();
        if buffer.has_selection() {
            let cursor = buffer.iter_at_mark(&buffer.get_insert());
            buffer.select_range(&cursor, &cursor);
        }
        let inside = self.root.root().and_then(|root| root.focus()).is_some_and(|focus| focus.is_ancestor(&self.root));
        if !inside {
            self.input.grab_focus();
        }
    }

    /// The keyboard is in another field than the composer: in what's looked
    /// for, or in a message that's being changed.
    fn writes_elsewhere(&self) -> bool {
        let focus = self.root.root().and_then(|root| root.focus());
        focus.is_some_and(|focus| focus != self.input && (focus.is::<gtk::Text>() || focus.is::<gtk::TextView>()))
    }

    /// Everything, back to the first message, or as far as that's quick.
    fn select_all(self: &Rc<Self>) {
        if self.more.get() && self.limit.get() < MOST_SELECTED {
            self.limit.set(MOST_SELECTED);
            self.redraw();
        }
        if self.more.get()
            && let Some(ui) = self.ui.upgrade()
        {
            ui.toast("There are more messages than can be selected at once.");
        }
        let selection = {
            let rows = self.rows.borrow();
            let (Some(first), Some(last)) = (rows.first(), rows.last()) else { return };
            Selection {
                anchor: Spot { message: first.shown.message.id.clone(), at: 0 },
                head: Spot { message: last.shown.message.id.clone(), at: usize::MAX },
            }
        };
        *self.selection.borrow_mut() = Some(selection);
        self.show_selection();
    }

    /// The message text at a point in the list of messages, and where in it
    /// the point is.
    fn text_at(&self, x: f64, y: f64) -> Option<(gtk::Label, f64, f64)> {
        let label = self.messages.pick(x, y, gtk::PickFlags::DEFAULT)?.downcast::<gtk::Label>().ok()?;
        if !label.has_css_class("message-text") {
            return None;
        }
        let point = self.messages.compute_point(&label, &gtk::graphene::Point::new(x as f32, y as f32))?;
        Some((label, f64::from(point.x()), f64::from(point.y())))
    }

    /// The message and letter at a point in the list of messages.
    fn spot_at(&self, x: f64, y: f64) -> Option<Spot> {
        let rows = self.rows.borrow();
        let bottom = |row: &Row| {
            row.widget.compute_bounds(&self.messages).map_or(0.0, |bounds| f64::from(bounds.y() + bounds.height()))
        };
        let row = rows.get(rows.partition_point(|row| bottom(row) <= y)).or(rows.last())?;
        let at = match &row.label {
            Some(label) => {
                let point = gtk::graphene::Point::new(x as f32, y as f32);
                let point = self.messages.compute_point(label, &point)?;
                selection::index_at(label, f64::from(point.x()), f64::from(point.y()))
            }
            None => 0,
        };
        Some(Spot { message: row.shown.message.id.clone(), at })
    }

    fn select_to_pointer(&self) {
        let Some((x, y)) = self.dragging.get() else { return };
        let point = gtk::graphene::Point::new(x as f32, y as f32);
        let Some(point) = self.scroller.compute_point(&self.messages, &point) else { return };
        let Some(head) = self.spot_at(f64::from(point.x()), f64::from(point.y())) else { return };
        if let Some(selection) = self.selection.borrow_mut().as_mut() {
            selection.head = head;
        }
        self.show_selection();
    }

    /// Dragging past the top or bottom scrolls, faster the further out.
    fn scroll_while_dragging(self: &Rc<Self>) {
        let view = Rc::downgrade(self);
        self.scroller.add_tick_callback(move |scroller, _| {
            let Some(view) = view.upgrade() else { return glib::ControlFlow::Break };
            let Some((_, y)) = view.dragging.get() else { return glib::ControlFlow::Break };
            let (edge, height) = (24.0, f64::from(scroller.height()));
            let past = if y < edge { y - edge } else { (y - (height - edge)).max(0.0) };
            if past != 0.0 {
                let adjustment = scroller.vadjustment();
                adjustment.set_value(adjustment.value() + (past * 0.3).clamp(-60.0, 60.0));
                view.select_to_pointer();
            }
            glib::ControlFlow::Continue
        });
    }

    /// Each selected message, with the selected part of its text (`None`:
    /// a message without text, such as a picture).
    fn selected(&self) -> Vec<(String, Option<(usize, usize)>)> {
        let selection = self.selection.borrow();
        let Some(Selection { anchor, head }) = selection.as_ref() else { return Vec::new() };
        let rows = self.rows.borrow();
        let find = |spot: &Spot| rows.iter().position(|row| row.shown.message.id == spot.message);
        let (Some(from), Some(to)) = (find(anchor), find(head)) else { return Vec::new() };
        let ((from, start), (to, end)) = if (from, anchor.at) <= (to, head.at) {
            ((from, anchor.at), (to, head.at))
        } else {
            ((to, head.at), (from, anchor.at))
        };
        (from..=to)
            .filter_map(|index| {
                let row = &rows[index];
                let part = row.label.as_ref().map(|label| {
                    let text = label.text();
                    let start = if index == from { selection::boundary(&text, start) } else { 0 };
                    let end = if index == to { selection::boundary(&text, end) } else { text.len() };
                    match Said::of(label) {
                        Some(said) if start < end => said.whole((start, end)),
                        _ => (start, end),
                    }
                });
                // Nothing of it: the drag only touched its edge.
                let empty = part.is_some_and(|(start, end)| start >= end) || (part.is_none() && from == to);
                (!empty).then(|| (row.shown.message.id.clone(), part))
            })
            .collect()
    }

    fn selected_text(&self) -> String {
        let selected: HashMap<String, Option<(usize, usize)>> = self.selected().into_iter().collect();
        let pieces: Vec<Piece> = self
            .rows
            .borrow()
            .iter()
            .filter_map(|row| {
                let part = selected.get(&row.shown.message.id)?;
                let message = &row.shown.message;
                Some(Piece {
                    name: message.sender_username.clone(),
                    time: row.shown.time.clone(),
                    heading: row.shown.heading,
                    text: match (part, &row.label) {
                        (Some((start, end)), Some(label)) => label.text()[*start..*end].to_owned(),
                        _ => message.body.preview(),
                    },
                })
            })
            .collect();
        selection::copied(&pieces)
    }

    /// Colour in what's selected.
    fn show_selection(&self) {
        let selected: HashMap<String, Option<(usize, usize)>> = self.selected().into_iter().collect();
        for row in self.rows.borrow().iter() {
            let part = selected.get(&row.shown.message.id);
            match &row.label {
                Some(label) if part.is_some() || label.attributes().is_some() => {
                    selection::highlight(label, part.copied().flatten());
                }
                Some(_) => {}
                None => {
                    if let Some(bubble) = self.bubbles.borrow().get(&row.shown.message.id) {
                        if part.is_some() {
                            bubble.add_css_class("selected");
                        } else {
                            bubble.remove_css_class("selected");
                        }
                    }
                }
            }
        }
    }

    /// One message, in a flat list: a heading with the sender and time
    /// when a new run of messages starts, then the message itself. Where it's
    /// on the screen already, it goes on from how that is.
    fn message_widget(self: &Rc<Self>, ui: &Rc<Ui>, shown: &Shown, before: Option<&Row>) -> Drawn {
        let Shown { message, part, time, day, new, heading, notes, picture, in_call } = shown;
        // Some of it may go over into the new one.
        let was = before.map(|Row { parts, .. }| [high(&parts.body), high(&parts.notes), high(&parts.reactions)]);
        let mut parts = Parts::default();
        let nothing = |widget: gtk::Box| Drawn {
            widget: look::Melts::new(&widget).upcast(),
            label: None,
            notes: None,
            parts: Parts::default(),
            beads: Vec::new(),
        };
        if *part == Part::Follows {
            // Shown with the first of its album.
            return nothing(gtk::Box::new(gtk::Orientation::Vertical, 0));
        }
        let name = sender(message);
        let hue = look::hue_of(name);
        let row = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let bead = |widget: gtk::Widget, kind| Bead { widget, hue, kind };
        let wound = add_dividers(&row, day.as_deref(), *new, hue);
        let mut beads: Vec<Bead> = wound.map(|wound| bead(wound.upcast(), Kind::Day)).into_iter().collect();
        if let MessageBody::Notice { text } = &message.body {
            let dot = look::Piece::dot(hue);
            let label = gtk::Label::builder()
                .label(text)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .xalign(0.0)
                .css_classes(["notice"])
                .build();
            let line = beside(&dot, 18, &label);
            line.set_margin_top(px(10));
            line.set_margin_bottom(px(4));
            row.append(&line);
            beads.push(bead(dot.upcast(), Kind::Happened));
            return Drawn { beads, ..nothing(row) };
        }

        // The message itself: the part that's highlighted, focused and right-clicked.
        // The first of a run from one person starts with their picture, which
        // is on the line, their name and the time.
        let bubble = gtk::Box::new(gtk::Orientation::Horizontal, px(4));
        bubble.add_css_class("message");
        look::wear(&bubble, hue);
        let event = is_event(message);
        if *heading || event {
            bubble.set_margin_top(px(match (day.is_some() || *new, event) {
                (true, _) => 2,
                (false, true) => 10,
                (false, false) => 14,
            }));
        }
        let beside: gtk::Widget = if *heading {
            let avatar = pictures::avatar(AVATAR, name, picture.as_ref());
            avatar.set_valign(gtk::Align::Start);
            avatar.set_margin_top(px(2));
            beads.push(bead(avatar.clone().upcast(), Kind::Said));
            avatar.upcast()
        } else if let MessageBody::Call { video, ended, record, .. } = &message.body {
            let missed = record.summary(*video, *ended, message.outgoing).missed;
            let icon = match (missed, video) {
                (true, _) => "call-missed-symbolic",
                (_, true) => "camera-web-symbolic",
                _ => "call-start-symbolic",
            };
            let icon = gtk::Image::builder().icon_name(icon).valign(gtk::Align::Center).margin_start(px(3)).build();
            icon.set_margin_end(px(3));
            icon.add_css_class("event-icon");
            if missed {
                icon.add_css_class("missed");
            }
            if !*ended {
                icon.add_css_class("on");
            }
            beads.push(bead(icon.clone().upcast(), Kind::Happened));
            icon.upcast()
        } else {
            gtk::Box::builder().width_request(px(AVATAR)).build().upcast()
        };
        bubble.append(&beside);
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.set_hexpand(true);
        content.add_css_class("content");
        bubble.append(&content);
        // What comes under something else keeps a little away from it.
        let apart = |widget: &gtk::Widget| {
            if content.first_child().is_some() {
                widget.set_margin_top(widget.margin_top() + px(2));
            }
        };
        if *heading {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, px(8));
            line.add_css_class("message-heading");
            let sender = gtk::Label::builder().label(name).xalign(0.0).build();
            sender.add_css_class("sender");
            look::dye(&sender, hue, false);
            line.append(&sender);
            let time = gtk::Label::builder().label(time).valign(gtk::Align::Baseline).build();
            time.add_css_class("meta");
            look::tip(&time, &clock::full(message.sent_at));
            line.append(&time);
            content.append(&line);
        }
        if let Some(quote) = &message.reply {
            let quoted = gtk::Box::new(gtk::Orientation::Horizontal, px(6));
            quoted.add_css_class("quote");
            if !quote.sender_username.is_empty() {
                let whose = &quote.sender_username;
                let own = ui.client.username();
                let hue = look::hue_of(if whose == "You" { &own } else { whose });
                look::wear(&quoted, hue);
                quoted.append(&pictures::avatar(17, whose, self.picture_by_name(ui, whose).as_ref()));
                let who = gtk::Label::builder().label(whose).xalign(0.0).build();
                who.add_css_class("sender");
                look::dye(&who, hue, false);
                quoted.append(&who);
            }
            if let Some(picture) = &quote.picture {
                quoted.append(&files::square(ui, picture, 20));
            }
            let (sign, words) = sign_of(&quote.preview);
            let about = gtk::Box::new(gtk::Orientation::Horizontal, px(4));
            if let Some(sign) = sign {
                about.append(&gtk::Image::builder().icon_name(sign).pixel_size(px(15)).build());
            }
            about.append(
                &gtk::Label::builder()
                    .label(words)
                    .xalign(0.0)
                    .ellipsize(gtk::pango::EllipsizeMode::End)
                    .max_width_chars(60)
                    .build(),
            );
            quoted.append(&about);
            // A button, so it can be reached and pressed from the keyboard too.
            let jump = gtk::Button::builder()
                .child(&quoted)
                .tooltip_text("Show the Message")
                .halign(gtk::Align::Start)
                .build();
            jump.add_css_class("flat");
            jump.add_css_class("quote-button");
            jump.update_property(&[gtk::accessible::Property::Label(&format!("Reply to: {words}"))]);
            let original = quote.message_id.clone();
            jump.connect_clicked(clone!(
                #[weak(rename_to = view)]
                self,
                move |_| view.show_message(&original)
            ));
            let jump = self.air.place(&message.id, &What::Answered, jump.upcast(), None);
            apart(&jump);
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
        let mut words = None;
        let body: gtk::Widget = match &message.body {
            MessageBody::Text { text, emojis, .. } => {
                let label = text_label(text);
                label.add_css_class("message-text");
                label.set_cursor_from_name(Some("text"));
                let shown = self.format(ui, &label, text, emojis);
                words = Some(label.clone());
                self.air.place(&message.id, &What::Words, shown, Some(&label))
            }
            MessageBody::Attachment(attachment) if attachment.voice => self.voice_widget(ui, attachment, hue),
            MessageBody::Attachment(_) if let Part::Leads(members) = part => self.album_widget(ui, members),
            MessageBody::Attachment(attachment) => self.attachment_widget(ui, message, attachment),
            MessageBody::Call { call_id, video, ended, record } => {
                let summary = record.summary(*video, *ended, message.outgoing);
                let line = gtk::Box::new(gtk::Orientation::Horizontal, px(8));
                line.add_css_class("event");
                line.set_halign(gtk::Align::Start);
                // Who called, where that isn't clear.
                if !message.outgoing && !self.others.borrow().is_empty() {
                    let who = gtk::Label::builder().label(name).css_classes(["sender"]).build();
                    look::dye(&who, hue, false);
                    line.append(&who);
                }
                let label = text_label(&summary.text);
                label.set_hexpand(false);
                line.append(&label);
                let when = gtk::Label::builder().label(time).css_classes(["meta"]).build();
                look::tip(&when, &clock::full(message.sent_at));
                line.append(&when);
                let button = |text: &str, class: &str| {
                    let button = gtk::Button::builder().label(text).valign(gtk::Align::Center).build();
                    button.add_css_class(class);
                    button.add_css_class("small");
                    line.append(&button);
                    button
                };
                if !*ended {
                    let (conversation_id, call_id) = (self.id.clone(), call_id.clone());
                    button(if *in_call { "Return" } else { "Join" }, "join").connect_clicked(clone!(
                        #[weak]
                        ui,
                        move |_| ui.calls.join(&conversation_id, &call_id)
                    ));
                } else if summary.missed && self.active.get() {
                    let video = *video;
                    button("Call Back", "flat").connect_clicked(clone!(
                        #[weak(rename_to = view)]
                        self,
                        move |_| view.start_call(video)
                    ));
                }
                line.upcast()
            }
            MessageBody::Deleted => {
                let label = text_label(&match part {
                    Part::Gone(count) if *count > 1 => format!("{count} messages deleted"),
                    _ => "Message deleted".to_owned(),
                });
                label.add_css_class("dim-label");
                label.upcast()
            }
            MessageBody::Notice { .. } => unreachable!(),
        };
        apart(&body);
        // What was saved is what it says now: the box has done its job.
        let edits = |editing: &Editing| editing.id == message.id && words.is_some();
        let saved = |editing: &Editing| editing.saving.get() && text_of(message) != editing.original;
        if self.editing.borrow().as_ref().is_some_and(|editing| edits(editing) && saved(editing)) {
            self.editing.take();
        }
        let editing = self.editing.borrow();
        let editing = editing.as_ref().filter(|editing| edits(editing));
        let body = match was {
            Some([was, ..]) if editing.is_none() => {
                let eased = look::Eased::new(&body).instead_of(was);
                eased.add_css_class("around");
                if words.is_some() && before.is_some_and(|before| before.parts.body.len() > 1) {
                    once(&body, "unboxed");
                }
                eased.upcast()
            }
            _ => body,
        };
        content.append(&body);
        body.set_visible(editing.is_none());
        parts.body.push(body);
        for part in editing.iter().flat_map(|editing| [&editing.typed, &editing.under]) {
            part.unparent();
            content.append(part);
            parts.body.push(part.clone().upcast());
        }
        if let MessageBody::Text { link: Some(link), .. } = &message.body {
            let card = self.link_card(ui, &message.id, link);
            apart(&card);
            content.append(&card);
        }
        let mut under = None;
        // What's new under it comes out from there, and what's gone leaves
        // the room it took smoothly.
        let below = |part: Option<gtk::Widget>, was: Option<i32>| {
            let part =
                part.inspect(apart).or_else(|| was.filter(|was| *was > 0).map(|_| gtk::Box::default().upcast()))?;
            let part = match was {
                Some(was) => look::Eased::new(&part).instead_of(was).upcast(),
                None => part,
            };
            content.append(&part);
            Some(part)
        };
        let mut line = None;
        if !notes.is_empty() {
            let line = line.insert(gtk::Box::new(gtk::Orientation::Horizontal, px(6)));
            {
                let meta = gtk::Label::builder().label(notes).xalign(0.0).build();
                meta.add_css_class("meta");
                if before.is_some_and(|before| before.shown.notes.is_empty()) {
                    look::come_up(&meta, &look::Since::default());
                }
                if message.status == MessageStatus::Failed {
                    meta.add_css_class("error");
                }
                line.append(&meta);
                under = Some(meta);
                let unsent = unsent(message, part);
                if !unsent.is_empty() && self.active.get() {
                    let again = gtk::Button::builder().label("Try Again").css_classes(["flat", "again"]).build();
                    again.connect_clicked(clone!(
                        #[weak(rename_to = view)]
                        self,
                        move |_| drop(glib::spawn_future_local(view.handle_unsent(unsent.clone(), true)))
                    ));
                    line.append(&again);
                }
            }
        }
        parts.notes = below(line.map(Cast::upcast), was.map(|[_, notes, _]| notes));
        let mut line = None;
        if !message.reactions.is_empty() {
            let pills = line.insert(adw::WrapBox::builder().child_spacing(px(5)).line_spacing(px(5)).build());
            pills.set_margin_top(px(3));
            pills.set_margin_bottom(px(3));
            for reaction in &message.reactions {
                let who = reaction.names.join(", ");
                let does = if reaction.mine { "Click to take yours back" } else { "Click to react the same" };
                let pill = gtk::Button::new();
                look::tip(&pill, &format!("{who}\n{does}"));
                let sign = Sign::from(reaction);
                let count = (reaction.count > 1).then(|| reaction.count.to_string());
                if let Some(custom) = &reaction.custom {
                    let both = gtk::Box::new(gtk::Orientation::Horizontal, px(5));
                    both.append(&ui.emojis.face(&ui.client, &custom.id(), &custom.name, among_letters(19)));
                    if let Some(count) = &count {
                        both.append(&gtk::Label::new(Some(count)));
                    }
                    pill.set_child(Some(&both));
                } else {
                    let count = count.map(|count| format!(" {count}")).unwrap_or_default();
                    pill.set_label(&format!("{}{count}", reaction.emoji));
                }
                pill.update_property(&[
                    gtk::accessible::Property::Label(&format!("{} from {who}", reaction.emoji)),
                    gtk::accessible::Property::Description(does),
                ]);
                pill.add_css_class("reaction");
                if reaction.mine {
                    pill.add_css_class("mine");
                }
                let was = |before: &Row| before.shown.message.reactions.iter().any(|was| Sign::from(was) == sign);
                if before.is_some_and(|before| !was(before)) {
                    look::come_up(&pill, &look::Since::default());
                }
                let (id, mine) = (message.id.clone(), reaction.mine);
                pill.connect_clicked(clone!(
                    #[weak(rename_to = view)]
                    self,
                    move |_| view.react(&id, (!mine).then_some(&sign))
                ));
                pills.append(&pill);
            }
        }
        parts.reactions = below(line.map(Cast::upcast), was.map(|[.., reactions]| reactions));
        self.add_message_menu(&bubble, message, part);
        row.append(&bubble);
        self.bubbles.borrow_mut().insert(message.id.clone(), bubble);
        Drawn { widget: look::Melts::new(&row).upcast(), label: words, notes: under, parts, beads }
    }

    /// Who can be mentioned here: nobody in a chat with one person.
    fn mentionable(&self, ui: &Ui) -> Vec<String> {
        let others = self.others.borrow();
        if others.is_empty() {
            return Vec::new();
        }
        others.iter().map(|person| person.username.clone()).chain([ui.client.username()]).collect()
    }

    /// Have a label show a text that somebody wrote. What to put in the window
    /// for it is more than the label if there are pictures in it.
    fn format(&self, ui: &Ui, label: &gtk::Label, text: &str, emojis: &[CustomEmoji]) -> gtk::Widget {
        let Some(formatted) = words::formatted(text, &self.mentionable(ui), emojis) else {
            return label.clone().upcast();
        };
        label.set_markup(&formatted.markup);
        if formatted.emojis.is_empty() {
            return label.clone().upcast();
        }
        ui.emojis.said(&ui.client, label, formatted.emojis, formatted.big).upcast()
    }

    /// Send (or with `None`, take back) this account's reaction.
    fn react(self: &Rc<Self>, message_id: &str, sign: Option<&Sign>) {
        let Some(ui) = self.ui.upgrade() else { return };
        let (client, id, message_id) = (ui.client.clone(), self.id.clone(), message_id.to_owned());
        let emoji = sign.map(Sign::id);
        glib::spawn_future_local(async move {
            if let Err(error) = rt::run(async move { client.react(&id, &message_id, emoji.as_deref()).await }).await {
                ui.toast(&error.to_string());
            }
        });
    }

    /// A picture; a click shows it large. `sized` is called when it's here
    /// and its size is known.
    fn photo(&self, ui: &Rc<Ui>, sight: Sight, sized: impl Fn() + 'static) -> gtk::Picture {
        let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Contain).can_shrink(true).build();
        picture.set_cursor_from_name(Some("pointer"));
        picture.add_css_class("photo");
        picture.add_css_class("coming");
        picture.set_overflow(gtk::Overflow::Hidden);
        let said = sight.attachment.caption.clone().unwrap_or_else(|| "Photo".into());
        picture.set_alternative_text(Some(&said));
        let attachment = sight.attachment.clone();
        if let Some(sent) = sight.message.as_ref().and_then(|message| self.sent_picture(&message.id)) {
            files::remember(ui, &attachment, &sent);
        }
        viewer::remember(&picture, &sight.what(), px(look::PHOTO));
        let click = gtk::GestureClick::new();
        click.connect_released(clone!(
            #[weak]
            ui,
            #[weak]
            picture,
            move |_, _, _, _| match &sight.message {
                Some(message) => viewer::show(&ui, message, &picture),
                None => viewer::show_only(&ui, sight.clone(), &picture),
            }
        ));
        picture.add_controller(click);
        if let Some(texture) = ui.thumbnails.get(&attachment.file_id()) {
            picture.set_paintable(Some(&texture));
            picture.remove_css_class("coming");
            move_along(ui, &picture, &attachment);
            return picture;
        }
        // Room for it until it's here, so nothing moves when it comes.
        if let Some((width, height)) = ui.client.media_size(&attachment) {
            picture.set_paintable(Some(&gdk::Paintable::new_empty(width as i32, height as i32)));
        } else {
            picture.set_size_request(px(160), px(120));
        }
        glib::spawn_future_local(clone!(
            #[weak]
            ui,
            #[weak]
            picture,
            async move {
                let there = picture.downgrade();
                let wanted = || there.upgrade().is_some_and(|picture| picture.root().is_some());
                if let Some(texture) = files::thumbnail(&ui, &attachment, wanted).await {
                    picture.set_size_request(-1, -1);
                    look::arrive(&picture, &texture, move |picture| {
                        picture.remove_css_class("coming");
                        move_along(&ui, picture, &attachment);
                    });
                    sized();
                }
            }
        ));
        picture
    }

    /// A picture on its own, at most 320 pixels either way.
    fn picture_widget(&self, ui: &Rc<Ui>, sight: Sight) -> gtk::Widget {
        let picture = self.photo(ui, sight, || ());
        picture.set_halign(gtk::Align::Start);
        let tall =
            adw::Clamp::builder().orientation(gtk::Orientation::Vertical).maximum_size(320).child(&picture).build();
        adw::Clamp::builder()
            .maximum_size(widest(ui))
            .tightening_threshold(widest(ui))
            .halign(gtk::Align::Start)
            .child(&tall)
            .build()
            .upcast()
    }

    /// Pictures, videos and files sent together: the pictures and videos to
    /// swipe through, and the files under them.
    fn album_widget(self: &Rc<Self>, ui: &Rc<Ui>, members: &[Message]) -> gtk::Widget {
        let attachments: Vec<(&Message, &Attachment)> = members
            .iter()
            .filter_map(|member| match &member.body {
                MessageBody::Attachment(attachment) => Some((member, attachment)),
                _ => None,
            })
            .collect();
        let column = gtk::Box::new(gtk::Orientation::Vertical, px(6));
        let media: Vec<_> = attachments.iter().copied().filter(|(_, one)| files::viewable(one)).collect();
        if !media.is_empty() {
            let first = attachments.first().map_or("", |(message, _)| message.id.as_str());
            let shows: Vec<_> = media.iter().map(|(message, one)| (message.id.clone(), one.file_id())).collect();
            let mut albums = self.albums.borrow_mut();
            let pages = match albums.get(first) {
                Some(album) if album.shows == shows => {
                    album.pages.unparent();
                    album.pages.clone()
                }
                _ => self.pages(ui, first, &media),
            };
            column.append(&pages);
            albums.insert(first.to_owned(), Album { shows, pages });
        }
        for (message, attachment) in attachments.iter().filter(|(_, attachment)| !files::viewable(attachment)) {
            let file = self.attachment_widget(ui, message, &Attachment { caption: None, ..(*attachment).clone() });
            column.append(&file);
        }
        // A caption goes on one of them (the last, from Tether).
        for (message, attachment) in &attachments {
            if let Some(caption) = &attachment.caption {
                column.append(&self.caption(ui, &message.id, caption, &attachment.emojis));
            }
        }
        column.upcast()
    }

    /// Pictures and videos one at a time, side by side: swipe, drag or use the
    /// arrows to see the next. `first`: the message that shows them all.
    fn pages(self: &Rc<Self>, ui: &Rc<Ui>, first: &str, media: &[(&Message, &Attachment)]) -> gtk::Widget {
        let carousel = gtk::Box::new(gtk::Orientation::Vertical, px(4));
        carousel.set_halign(gtk::Align::Start);
        let pages = adw::Carousel::builder()
            .allow_mouse_drag(true)
            // The wheel scrolls the chat.
            .allow_scroll_wheel(false)
            .spacing(px(8) as u32)
            .build();
        pages.add_css_class("album");
        // Every page is as big as the biggest picture needs, so each shows
        // whole and nothing moves while swiping.
        let holders: Rc<RefCell<Vec<(adw::Clamp, adw::Clamp)>>> = Rc::default();
        let shown: Vec<Attachment> = media.iter().map(|(_, attachment)| (*attachment).clone()).collect();
        let fit = clone!(
            #[weak]
            ui,
            #[strong]
            holders,
            move || {
                let (width, height) =
                    album_page(shown.iter().map(|attachment| ui.client.media_size(attachment)), widest(&ui));
                for (wide, tall) in holders.borrow().iter() {
                    for (clamp, size) in [(wide, width), (tall, height)] {
                        clamp.set_maximum_size(size);
                        clamp.set_tightening_threshold(size);
                    }
                    wide.set_size_request(px(width), px(height));
                }
            }
        );
        for (message, attachment) in media {
            let sight = Sight { attachment: (*attachment).clone(), message: Some((*message).clone()) };
            let (cell, shown_in): (gtk::Widget, gtk::Widget) = if files::is_video(attachment) {
                let video = self.video_widget(ui, &message.id, sight);
                video.set_halign(gtk::Align::Center);
                video.set_valign(gtk::Align::Center);
                let frame = self.videos.borrow().get(&message.id).map(|video| video.frame.clone().upcast());
                (video.clone(), frame.unwrap_or(video))
            } else {
                let photo: gtk::Widget = self.photo(ui, sight, fit.clone()).upcast();
                (photo.clone(), photo)
            };
            let tall = adw::Clamp::builder().orientation(gtk::Orientation::Vertical).child(&cell).build();
            let wide = adw::Clamp::builder().child(&tall).build();
            pages.append(&wide);
            viewer::brought_by(
                &shown_in,
                clone!(
                    #[weak]
                    pages,
                    #[weak]
                    wide,
                    move || pages.scroll_to(&wide, false)
                ),
            );
            holders.borrow_mut().push((wide, tall));
        }
        fit();
        let overlay = gtk::Overlay::builder().child(&pages).build();
        let arrow = |icon: &str, label: &str, align: gtk::Align, step: i32| {
            let button = gtk::Button::builder()
                .icon_name(icon)
                .tooltip_text(label)
                .halign(align)
                .valign(gtk::Align::Center)
                .margin_start(px(6))
                .margin_end(px(6))
                .build();
            button.add_css_class("osd");
            button.add_css_class("circular");
            button.update_property(&[gtk::accessible::Property::Label(label)]);
            button.connect_clicked(clone!(
                #[weak]
                pages,
                move |_| {
                    let at = pages.position().round() as i32 + step;
                    if at >= 0 && (at as u32) < pages.n_pages() {
                        pages.scroll_to(&pages.nth_page(at as u32), true);
                    }
                }
            ));
            overlay.add_overlay(&button);
            button
        };
        let previous = arrow("pan-start-symbolic", "Previous", gtk::Align::Start, -1);
        let next = arrow("pan-end-symbolic", "Next", gtk::Align::End, 1);
        // "2/7", in the corner.
        let count = gtk::Label::builder()
            .halign(gtk::Align::End)
            .valign(gtk::Align::Start)
            .margin_top(px(8))
            .margin_end(px(8))
            .can_target(false)
            .css_classes(["osd", "album-count", "numeric"])
            .visible(media.len() > 1)
            .build();
        overlay.add_overlay(&count);
        let follow = clone!(
            #[weak]
            pages,
            #[weak]
            previous,
            #[weak]
            next,
            #[weak]
            count,
            move || {
                let at = pages.position().round() as u32;
                let total = pages.n_pages();
                look::fade(&previous, at > 0);
                look::fade(&next, at + 1 < total);
                count.set_label(&format!("{}/{total}", at + 1));
            }
        );
        follow();
        pages.connect_position_notify(move |_| follow());
        carousel.append(&self.air.place(first, &What::Pictures, overlay.upcast(), None));
        if media.len() > 1 {
            let dots = adw::CarouselIndicatorDots::builder().carousel(&pages).halign(gtk::Align::Center).build();
            carousel.append(&dots);
        }
        carousel.upcast()
    }

    /// What was written with a file, formatted like any other text.
    fn caption(&self, ui: &Ui, id: &str, text: &str, emojis: &[CustomEmoji]) -> gtk::Widget {
        let label = gtk::Label::builder()
            .label(text)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .xalign(0.0)
            .css_classes(["message-text"])
            .build();
        let shown = self.format(ui, &label, text, emojis);
        self.air.place(id, &What::Words, shown, Some(&label))
    }

    /// A video that plays in the conversation. It's the same one when its
    /// message is drawn again.
    fn video_widget(&self, ui: &Rc<Ui>, message_id: &str, sight: Sight) -> gtk::Widget {
        if let Some(video) = self.videos.borrow().get(message_id) {
            match video.root.parent().and_downcast::<adw::Clamp>() {
                Some(page) => page.set_child(None::<&gtk::Widget>),
                None if video.root.parent().is_some() => video.root.unparent(),
                None => {}
            }
            return video.root.clone().upcast();
        }
        let attachment = &sight.attachment;
        let (weak, wanted) = (Rc::downgrade(ui), attachment.clone());
        let load = move |video: Rc<Video>| {
            let Some(ui) = weak.upgrade() else { return };
            let wanted = wanted.clone();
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
        let weak = Rc::downgrade(ui);
        let video = Video::new(false, load, move |error| {
            if let Some(ui) = weak.upgrade() {
                ui.toast(&format!("Couldn't play it: {error}"));
            }
        });
        if let Some((width, height)) = ui.client.media_size(attachment) {
            video.reserve(width as i32, height as i32);
        }
        if let Some(sent) = self.sent_picture(message_id) {
            files::remember(ui, attachment, &sent);
        }
        if let Some(texture) = ui.thumbnails.get(&attachment.file_id()) {
            video.show(&texture);
        } else if attachment.size <= files::INLINE_LIMIT {
            let attachment = attachment.clone();
            glib::spawn_future_local(clone!(
                #[weak]
                ui,
                #[weak]
                video,
                async move {
                    let shown = Rc::downgrade(&video);
                    if let Some(first) = files::thumbnail(&ui, &attachment, || shown.strong_count() > 1).await
                        && !video.is_playing()
                    {
                        video.show_first(&first);
                    }
                }
            ));
        }
        viewer::remember(&video.frame, &sight.what(), px(look::PHOTO));
        video.connect_enlarge(clone!(
            #[weak]
            ui,
            move |video| viewer::enlarge(&ui, &sight, video)
        ));
        let root = video.root.clone();
        self.videos.borrow_mut().insert(message_id.to_owned(), video);
        root.upcast()
    }

    /// What a link leads to: the sender's device looked, this one doesn't.
    fn link_card(self: &Rc<Self>, ui: &Rc<Ui>, message_id: &str, link: &LinkPreview) -> gtk::Widget {
        let card = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(px(4))
            .halign(gtk::Align::Start)
            .margin_top(px(4))
            .margin_bottom(px(4))
            .build();
        let line = |text: &str, class: &str, lines: i32| {
            let label = gtk::Label::builder()
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .lines(lines)
                .max_width_chars(60)
                .xalign(0.0)
                .label(text)
                .build();
            label.add_css_class(class);
            label
        };
        if let Some(title) = &link.title {
            card.add_css_class("link-card");
            // The address is the message's own; the rest is what the sender said it is.
            let host = glib::Uri::parse(&link.url, glib::UriFlags::NONE).ok().and_then(|uri| uri.host());
            let host = host.as_deref().map(|host| host.trim_start_matches("www.").to_owned()).unwrap_or_default();
            let site = match &link.site {
                Some(site) if !site.eq_ignore_ascii_case(&host) => format!("{site} · {host}"),
                _ => host,
            };
            card.append(&line(&site, "meta", 1));
            let heading = line("", "title", 2);
            heading.set_markup(&format!(
                "<a href=\"{}\">{}</a>",
                glib::markup_escape_text(&link.url),
                glib::markup_escape_text(title)
            ));
            card.append(&heading);
            if let Some(description) = &link.description {
                card.append(&line(description, "meta", 3));
            }
        }
        if let Some(media) = link.media.as_ref().filter(|media| media.size <= files::INLINE_LIMIT) {
            card.append(&if media.mime.starts_with("video/") {
                self.video_widget(ui, message_id, Sight { attachment: media.clone(), message: None })
            } else {
                self.picture_widget(ui, Sight { attachment: media.clone(), message: None })
            });
        }
        card.upcast()
    }

    fn attachment_widget(self: &Rc<Self>, ui: &Rc<Ui>, message: &Message, attachment: &Attachment) -> gtk::Widget {
        let column = gtk::Box::new(gtk::Orientation::Vertical, px(6));
        let place = |what: What, shown| column.append(&self.air.place(&message.id, &what, shown, None));
        if files::is_video(attachment) {
            let sight = Sight { attachment: attachment.clone(), message: Some(message.clone()) };
            place(What::Pictures, self.video_widget(ui, &message.id, sight));
        } else if files::viewable(attachment) {
            let sight = Sight { attachment: attachment.clone(), message: Some(message.clone()) };
            place(What::Pictures, self.picture_widget(ui, sight));
        } else {
            if files::mime_of(attachment).starts_with("audio/") {
                column.append(&self.voice_widget(ui, attachment, look::hue_of(sender(message))));
            }
            place(What::File(message.id.clone()), files::card(ui, attachment));
        }
        if let Some(caption) = &attachment.caption {
            column.append(&self.caption(ui, &message.id, caption, &attachment.emojis));
        }
        column.upcast()
    }

    /// The microphone in an empty box, Send once there's something to send.
    fn show_send(&self) {
        let written = self.input.buffer().char_count() > 0;
        let recording = self.recorder.borrow().is_some();
        let ready = written || recording || !self.picked.borrow().is_empty();
        self.goes.set_visible_child(if ready { &self.send } else { &self.mic });
        self.hint.set_visible(!written);
    }

    /// Something here would be lost if Tether quit now: a voice message
    /// that's being recorded or played, or files that weren't sent yet.
    pub fn busy(&self) -> bool {
        let playing = self.playing.borrow().as_ref().is_some_and(|playing| !playing.paused.get());
        playing || self.recorder.borrow().is_some() || !self.picked.borrow().is_empty()
    }

    /// Leaving this conversation: keep what was being written for next time.
    pub fn stash(&self) {
        self.left.set(true);
        let Some(ui) = self.ui.upgrade() else { return };
        let buffer = self.input.buffer();
        let (start, end) = buffer.bounds();
        let text = buffer.text(&start, &end, false).to_string();
        self.keep_draft();
        let reply = self.replying_to.take().map(|message| message.id);
        let draft = Draft { text, reply, picked: self.picked.take() };
        if !draft.text.is_empty() {
            // Nobody's typing here any more.
            let (client, id) = (ui.client.clone(), self.id.clone());
            rt::runtime().spawn(async move {
                let _ = client.set_typing(&id, false).await;
            });
        }
        if draft.reply.is_some() || draft.summary().is_some() {
            // In the one that this has become part of, if it has.
            let now = ui.client.conversation(&self.id).map_or_else(|_| self.id.clone(), |conversation| conversation.id);
            ui.drafts.borrow_mut().insert(now, draft);
        }
    }

    /// Write down what's being written, for the next time Tether runs.
    pub fn keep_draft(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let buffer = self.input.buffer();
        let (start, end) = buffer.bounds();
        let text = buffer.text(&start, &end, false).to_string();
        let now = (text, self.replying_to.borrow().as_ref().map(|message| message.id.clone()));
        if *self.kept_draft.borrow() == now {
            return;
        }
        let (text, reply_to) = now.clone();
        let draft = tether_core::Draft { conversation_id: self.id.clone(), text, reply_to };
        match ui.client.keep_draft(&draft) {
            Ok(()) => *self.kept_draft.borrow_mut() = now,
            Err(error) => tracing::warn!("couldn't keep a draft: {error}"),
        }
    }

    /// The same, once nothing has been typed for a moment.
    fn keep_draft_soon(self: &Rc<Self>) {
        let edits = self.edits.get().wrapping_add(1);
        self.edits.set(edits);
        glib::timeout_add_local_once(
            std::time::Duration::from_secs(1),
            clone!(
                #[weak(rename_to = view)]
                self,
                move || {
                    if view.edits.get() == edits {
                        view.keep_draft();
                    }
                }
            ),
        );
    }

    /// A new message came. Far back in the conversation it isn't drawn, only
    /// counted on the way down. If nobody saw it come, the line over what's
    /// new goes to the first one of those.
    pub fn arrived(self: &Rc<Self>, message: &Message) {
        if let Some(ui) = self.ui.upgrade()
            && ui.missed(message)
            && let Ok(Some(first)) = ui.client.first_unread(&self.id)
        {
            self.new_from.replace(Some(first));
        }
        if self.until.get().is_none() {
            return self.reload();
        }
        if !message.outgoing && !matches!(message.body, MessageBody::Notice { .. }) {
            self.missed.set(self.missed.get() + 1);
            self.show_down();
        }
    }

    /// Offer the way down once the newest message is well out of sight.
    fn show_down(&self) {
        let adjustment = self.scroller.vadjustment();
        let away = adjustment.upper() - adjustment.page_size() - adjustment.value();
        if self.stick_to_bottom.get() {
            self.missed.set(0);
        }
        let missed = self.missed.get();
        let far = away > adjustment.page_size() / 2.0 || missed > 0 || self.until.get().is_some();
        let show = !self.stick_to_bottom.get() && far;
        if missed > 0 {
            self.down_missed.set_label(&if missed > 99 { "99+".to_owned() } else { missed.to_string() });
        }
        self.down_count.set_reveal_child(missed > 0);
        self.down.set_reveal_child(show);
        self.down.set_can_target(show);
    }

    fn go_to_newest(self: &Rc<Self>) {
        self.momentum.set(false);
        self.head_for_newest();
        self.show_down();
        self.input.grab_focus();
    }

    /// React, reply, save and more, over the message under the pointer.
    fn add_tools(self: &Rc<Self>, over: &gtk::Overlay) {
        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion(clone!(
            #[weak(rename_to = view)]
            self,
            move |motion, x, y| {
                // A finger has nowhere to hover; it presses and holds.
                let touch = motion
                    .current_event_device()
                    .is_some_and(|device| device.source() == gdk::InputSource::Touchscreen);
                if !touch {
                    view.pointer.set(Some((x, y)));
                    if !view.moving.get() {
                        view.hover(x, y);
                    }
                }
            }
        ));
        motion.connect_leave(clone!(
            #[weak(rename_to = view)]
            self,
            move |_| {
                view.pointer.set(None);
                view.hide_tools();
            }
        ));
        over.add_controller(motion);
        // Another message is under the pointer after scrolling, or when one
        // comes in: the buttons go to it once it holds still.
        self.scroller.vadjustment().connect_value_changed(clone!(
            #[weak(rename_to = view)]
            self,
            move |adjustment| {
                if view.pointer.get().is_none() {
                    return;
                }
                if view.laid_out.get() == (adjustment.upper(), adjustment.page_size()) && !view.placing.get() {
                    return view.slid();
                }
                // Something came in, or is higher now. That doesn't have to
                // move what the pointer is on.
                glib::idle_add_local_once(move || {
                    if !view.hovered_still() {
                        view.slid();
                    }
                });
            }
        ));
        for (button, action) in &self.tool_buttons {
            let action = format!("msg.{action}");
            button.connect_clicked(clone!(
                #[weak(rename_to = view)]
                self,
                move |_| {
                    let id = view.hovered.borrow().clone();
                    let bubble = id.and_then(|id| view.bubbles.borrow().get(&id).cloned());
                    if let Some(bubble) = bubble {
                        view.menu_at.set(Some((bubble.width() - 48, 16)));
                        let _ = bubble.activate_action(&action, None);
                    }
                }
            ));
        }
    }

    /// The messages move under the pointer.
    fn slid(self: &Rc<Self>) {
        self.point_at_hovered(false);
        self.hide_tools();
        let moves = self.moves.get().wrapping_add(1);
        self.moves.set(moves);
        self.moving.set(true);
        let view = Rc::downgrade(self);
        glib::timeout_add_local_once(Duration::from_millis(120), move || {
            let Some(view) = view.upgrade().filter(|view| view.moves.get() == moves) else { return };
            view.moving.set(false);
            if let Some((x, y)) = view.pointer.get() {
                view.hover(x, y);
                view.point_at_hovered(true);
            }
        });
    }

    /// The message that the buttons are on is where it was when they came.
    fn hovered_still(&self) -> bool {
        let bubble = self.hovered.borrow().as_ref().and_then(|id| self.bubbles.borrow().get(id).cloned());
        let at = bubble.and_then(|bubble| bubble.compute_bounds(&self.scroller));
        at.is_some_and(|at| (at.y() - self.hovered_at.get()).abs() < 1.0)
    }

    fn hide_tools(&self) {
        if self.hovered.take().is_some() {
            self.air.show(&self.tools, false);
        }
    }

    /// GTK takes the pointer to be over the same message until it moves.
    fn point_at_hovered(&self, over: bool) {
        let bubble = self.hovered.borrow().as_ref().and_then(|id| self.bubbles.borrow().get(id).cloned());
        match bubble {
            Some(bubble) if over => bubble.set_state_flags(gtk::StateFlags::PRELIGHT, false),
            Some(bubble) => bubble.unset_state_flags(gtk::StateFlags::PRELIGHT),
            None => {}
        }
    }

    /// Put the buttons on the message at that height in the view.
    fn hover(&self, x: f64, y: f64) {
        if self.dragging.get().is_some() {
            return self.hide_tools();
        }
        // The round arrow isn't covered while somebody is about to press it.
        let arrow = self.down.compute_bounds(&self.scroller).filter(|_| self.down.reveals_child());
        if arrow.as_ref().is_some_and(|arrow| arrow.contains_point(&gtk::graphene::Point::new(x as f32, y as f32))) {
            return self.hide_tools();
        }
        // On the buttons themselves, which reach over the message above.
        if self.tools.is_visible() {
            let top = f64::from(self.tools.margin_top());
            if x >= f64::from(self.scroller.width() - self.tools.margin_end() - self.tools.width())
                && (top..=top + f64::from(self.tools.height())).contains(&y)
            {
                return;
            }
        }
        let found = {
            let rows = self.rows.borrow();
            let at = rows.partition_point(|row| self.top_of(&row.widget).is_some_and(|top| top <= y));
            let message = at.checked_sub(1).map(|at| rows[at].shown.message.id.clone());
            message.and_then(|id| Some((self.bubbles.borrow().get(&id).cloned()?, id)))
        };
        let Some((bubble, id)) = found else { return self.hide_tools() };
        let Some(bounds) = bubble.compute_bounds(&self.scroller) else { return self.hide_tools() };
        let (top, bottom) = (f64::from(bounds.y()), f64::from(bounds.y() + bounds.height()));
        if y < top || y > bottom {
            return self.hide_tools();
        }
        if self.hovered.borrow().as_ref() == Some(&id) && self.tools.is_visible() {
            return;
        }
        let offered = self.offered.borrow().get(&id).cloned().unwrap_or_default();
        if offered.is_empty() {
            return self.hide_tools();
        }
        // It goes from there as it comes here.
        self.air.show(&self.tools, false);
        for (button, action) in &self.tool_buttons {
            button.set_visible(offered.iter().any(|name| name == action));
        }
        // Over the first of a run it's there already.
        let time = {
            let rows = self.rows.borrow();
            let row = rows.iter().rfind(|row| row.shown.message.id == id);
            row.filter(|row| !row.shown.heading && !is_event(&row.shown.message)).map(|row| row.shown.time.clone())
        };
        self.tool_time.set_label(time.as_deref().unwrap_or_default());
        self.tool_time.set_visible(time.is_some());
        let right = f64::from(self.scroller.width()) - f64::from(bounds.x() + bounds.width());
        let above = (top as i32 - px(16)).max(px(4));
        let high = self.tools.measure(gtk::Orientation::Vertical, -1).1;
        // Beside the arrow, not over it.
        let beside = arrow.filter(|arrow| {
            (above - px(4)) as f32 <= arrow.y() + arrow.height() && (above + high + px(4)) as f32 >= arrow.y()
        });
        let beside = beside.map_or(0, |arrow| self.scroller.width() - arrow.x() as i32 + px(8));
        self.tools.set_margin_end((right.max(0.0) as i32 + px(16)).max(beside));
        self.tools.set_margin_top(above);
        *self.hovered.borrow_mut() = Some(id);
        self.hovered_at.set(bounds.y());
        self.air.show(&self.tools, true);
    }

    fn add_dropping(self: &Rc<Self>, dropping: &adw::StatusPage) {
        let target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        // Before the message field, which would take a file's path as text.
        target.set_propagation_phase(gtk::PropagationPhase::Capture);
        target.connect_enter(clone!(
            #[weak(rename_to = view)]
            self,
            #[weak]
            dropping,
            #[upgrade_or]
            gdk::DragAction::empty(),
            move |_, _, _| {
                if !view.active.get() {
                    return gdk::DragAction::empty();
                }
                view.air.show(&dropping, true);
                gdk::DragAction::COPY
            }
        ));
        target.connect_leave(clone!(
            #[weak(rename_to = view)]
            self,
            #[weak]
            dropping,
            move |_| view.air.show(&dropping, false)
        ));
        target.connect_drop(clone!(
            #[weak(rename_to = view)]
            self,
            #[weak]
            dropping,
            #[upgrade_or]
            false,
            move |_, value, _, _| {
                view.air.show(&dropping, false);
                let (Some(ui), Ok(files)) = (view.ui.upgrade(), value.get::<gdk::FileList>()) else { return false };
                if !view.active.get() {
                    return false;
                }
                let files = files.files();
                // A link, or a picture on a page, comes from a browser as its address.
                let (local, elsewhere): (Vec<_>, Vec<_>) = files.iter().partition(|file| file.path().is_some());
                let addresses: Vec<_> = elsewhere.iter().map(|file| file.uri()).filter(|uri| is_address(uri)).collect();
                if !addresses.is_empty() {
                    view.input.buffer().insert_at_cursor(&addresses.join("\n"));
                    view.input.grab_focus();
                }
                let paths = local.iter().filter_map(|file| file.path()).collect();
                glib::spawn_future_local(async move { view.add_files(&ui, paths).await });
                true
            }
        ));
        self.root.add_controller(target);
    }

    /// Where you left off, with what's new under it. When that all fits, the
    /// newest message is at the bottom all the same.
    fn open_at_new(self: &Rc<Self>, ui: &Rc<Ui>, unread: u32) {
        let Some(id) = self.new_from.borrow().clone() else { return };
        // The end of what you had read shows too.
        if self.go_to(ui, &id, 72.0).is_some() {
            self.missed.set(unread);
        }
    }

    /// Scroll to a message and flash it, as when following a reply.
    pub fn show_message(self: &Rc<Self>, id: &str) {
        let Some(ui) = self.ui.upgrade() else { return };
        // A little below the top, so what led up to it shows too.
        let Some(bubble) = self.go_to(&ui, id, self.scroller.vadjustment().page_size() / 4.0) else {
            return ui.toast("That message isn't here any more.");
        };
        bubble.remove_css_class("found");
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

    /// Bring a message into view, `y` down from the top unless it's in view
    /// already. What's around it is drawn first, however far back that is.
    fn go_to(self: &Rc<Self>, ui: &Rc<Ui>, id: &str, y: f64) -> Option<gtk::Box> {
        if self.row_of(id).is_none() {
            let depth = ui.client.depth(&self.id, id).ok().flatten()?;
            if self.until.get().is_none() && depth <= self.rows.borrow().len() as u32 + NEAR {
                while self.more.get() && self.row_of(id).is_none() {
                    self.more.set(false);
                    self.load_older();
                    self.begins.set(Some(f64::MAX));
                }
            }
            if self.row_of(id).is_none() {
                self.draw_around(ui, id);
            }
        }
        let (row, id) = self.row_of(id)?;
        let bubble = self.bubbles.borrow().get(&id).cloned()?;
        self.momentum.set(false);
        self.wheel.stop();
        let page = self.scroller.vadjustment().page_size();
        let height = f64::from(row.height());
        let in_view = height > 0.0 && self.top_of(&row).is_some_and(|top| top >= 0.0 && top + height <= page);
        if !in_view {
            self.stick_to_bottom.set(false);
            self.seeks.replace(Some((id, y)));
            // In a chat that's only just opening, it's there from the start.
            self.gliding.set(if page > 0.0 { Glide::Wanted } else { Glide::No });
            self.scroller.queue_allocate();
        }
        Some(bubble)
    }

    fn add_message_menu(self: &Rc<Self>, bubble: &gtk::Box, message: &Message, part: &Part) {
        let actions = gio::SimpleActionGroup::new();
        let menu = gio::Menu::new();
        let mut section = gio::Menu::new();
        let active = self.active.get();
        // What was sent together goes together.
        let members = match part {
            Part::Leads(members) => members.clone(),
            _ => vec![message.clone()],
        };
        let ids: Vec<String> = members.iter().map(|member| member.id.clone()).collect();
        let attachments: Vec<Attachment> = members
            .iter()
            .filter_map(|member| match &member.body {
                MessageBody::Attachment(attachment) => Some(attachment.clone()),
                _ => None,
            })
            .collect();
        let unsent = unsent(message, part);
        let sent = message.status != MessageStatus::Failed;
        let answerable = matches!(message.body, MessageBody::Text { .. } | MessageBody::Attachment(_));
        let mine = message.reactions.iter().find(|reaction| reaction.mine).map(Sign::from);
        let add = |section: &gio::Menu, name: &str, label: &str, run: Box<dyn Fn(Rc<Self>, Rc<Ui>)>| {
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
            section.append(Some(label), Some(&format!("msg.{name}")));
        };
        let end = |section: &mut gio::Menu| {
            if section.n_items() > 0 {
                menu.append_section(None, section);
                *section = gio::Menu::new();
            }
        };
        if !unsent.is_empty() {
            for (name, label, again) in [("resend", "Try Again", true), ("discard", "Delete", false)] {
                if again && !active {
                    continue;
                }
                let ids = unsent.clone();
                add(
                    &section,
                    name,
                    label,
                    Box::new(move |view, _| drop(glib::spawn_future_local(view.handle_unsent(ids.clone(), again)))),
                );
            }
            end(&mut section);
        }
        if active && answerable && sent {
            // In the menu itself, the common ones (see `popup` below).
            let common = gio::MenuItem::new(None, None);
            common.set_attribute_value("custom", Some(&"reactions".to_variant()));
            section.append_item(&common);
            end(&mut section);
            let (id, mine, over) = (message.id.clone(), mine.clone(), bubble.downgrade());
            // For the button over the message.
            let react = gio::SimpleAction::new("react", None);
            react.connect_activate(clone!(
                #[weak(rename_to = view)]
                self,
                move |_, _| {
                    let Some(bubble) = over.upgrade() else { return };
                    let popover = gtk::Popover::new();
                    popover.set_child(Some(&view.common_reactions(&bubble, &id, mine.clone(), &popover)));
                    view.pop_up(&popover, &bubble, &id);
                }
            ));
            actions.add_action(&react);
            let message = message.clone();
            add(&section, "reply", "Reply", Box::new(move |view, _| view.set_reply(Some(&message))));
        }
        // Those that somebody made, for whoever wants one, too.
        let customs = customs(&members);
        let saving = gio::Menu::new();
        if !customs.is_empty() {
            menu.append_section(None, &saving);
        }
        if answerable && sent {
            let ids = ids.clone();
            add(&section, "forward", "Forward…", Box::new(move |view, ui| forward::show(&ui, &view.id, ids.clone())));
        }
        end(&mut section);
        if let MessageBody::Text { text, .. } = &message.body {
            let (whole, id) = (text.clone(), message.id.clone());
            add(
                &section,
                "copy",
                "Copy Text",
                Box::new(move |view, _| {
                    // What's selected, if this message is part of it.
                    let selected = view.selected().iter().any(|(row, _)| *row == id);
                    let text = if selected { view.selected_text() } else { whole.clone() };
                    view.root.clipboard().set_text(&text);
                }),
            );
            if editable(message) && active {
                let id = message.id.clone();
                add(&section, "edit", "Edit", Box::new(move |view, _| view.start_edit(&id)));
            }
        }
        if let [attachment] = attachments.as_slice()
            && !attachment.voice
        {
            if let Some(caption) = attachment.caption.clone() {
                add(&section, "copy", "Copy Text", Box::new(move |view, _| view.root.clipboard().set_text(&caption)));
            }
            if files::viewable(attachment) && !files::is_video(attachment) {
                let attachment = attachment.clone();
                add(
                    &section,
                    "copy-picture",
                    "Copy Picture",
                    Box::new(move |view, ui| {
                        let attachment = attachment.clone();
                        glib::spawn_future_local(async move {
                            let Some(bytes) = files::fetch(&ui, &attachment).await else { return };
                            match gio::spawn_blocking(move || pictures::large(&bytes)).await {
                                Ok(Ok(texture)) => {
                                    view.root.clipboard().set_texture(&texture);
                                    ui.toast("Picture copied.");
                                }
                                _ => ui.toast("Couldn't copy it."),
                            }
                        });
                    }),
                );
            }
            let attachment = attachment.clone();
            add(
                &section,
                "save",
                "Save…",
                Box::new(move |_, ui| {
                    let window = ui.window.clone().upcast();
                    glib::spawn_future_local(files::save(ui, window, attachment.clone()));
                }),
            );
        } else if attachments.len() > 1 {
            add(
                &section,
                "save",
                "Save All…",
                Box::new(move |_, ui| {
                    let window = ui.window.clone().upcast();
                    glib::spawn_future_local(files::save_all(ui, window, attachments.clone()));
                }),
            );
        }
        end(&mut section);
        if message.outgoing && message.body != MessageBody::Deleted && sent && !is_event(message) {
            let ids = ids.clone();
            add(
                &section,
                "delete",
                "Delete for Everyone…",
                Box::new(move |view, _| drop(glib::spawn_future_local(view.delete(ids.clone())))),
            );
        }
        end(&mut section);
        if menu.n_items() == 0 {
            return;
        }
        bubble.insert_action_group("msg", Some(&actions));
        let (view, id) = (Rc::downgrade(self), message.id.clone());
        let popup = Rc::new(move |bubble: &gtk::Box, x: i32, y: i32| {
            let Some(view) = view.upgrade() else { return };
            view.menu_at.set(Some((x, y)));
            let Some(ui) = view.ui.upgrade() else { return };
            let own: Vec<_> = ui.emojis.own().iter().map(CustomEmoji::id).collect();
            // Those that are there to be had, and aren't yours.
            let is_new = |emoji: &&CustomEmoji| !own.contains(&emoji.id()) && !ui.emojis.is_gone(&emoji.id());
            let new: Vec<_> = customs.iter().filter(is_new).take(MOST_TO_SAVE).collect();
            saving.remove_all();
            for at in 0..new.len() {
                let item = gio::MenuItem::new(None, None);
                item.set_attribute_value("custom", Some(&format!("save-{at}").to_variant()));
                saving.append_item(&item);
            }
            let popover = gtk::PopoverMenu::from_model(Some(&menu));
            for (at, emoji) in new.into_iter().enumerate() {
                popover.add_child(&view.save_emoji(emoji, popover.upcast_ref()), &format!("save-{at}"));
            }
            // Goes nowhere when the menu has no place for it.
            popover.add_child(&view.common_reactions(bubble, &id, mine.clone(), popover.upcast_ref()), "reactions");
            popover.set_has_arrow(false);
            view.pop_up(popover.upcast_ref(), bubble, &id);
        });
        // From the buttons over the message, at its right end.
        let open = gio::SimpleAction::new("menu", None);
        open.connect_activate(clone!(
            #[weak]
            bubble,
            #[strong]
            popup,
            move |_, _| popup(&bubble, bubble.width() - 48, 16)
        ));
        actions.add_action(&open);
        self.offered.borrow_mut().insert(message.id.clone(), actions.list_actions());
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

    /// Whether that message's menu is open.
    fn has_menu(&self, id: &str) -> bool {
        self.menu_on.borrow().as_ref().is_some_and(|(on, menu)| on == id && menu.is_mapped())
    }

    /// Open a popover on a message, where the menu was asked for. Until it's
    /// closed, the message stays as it's drawn.
    fn pop_up(self: &Rc<Self>, popover: &gtk::Popover, bubble: &gtk::Box, id: &str) {
        if let Some((x, y)) = self.menu_at.get() {
            popover.set_pointing_to(Some(&gdk::Rectangle::new(x, y, 1, 1)));
        }
        *self.menu_on.borrow_mut() = Some((id.to_owned(), popover.clone()));
        popover.connect_closed(clone!(
            #[weak(rename_to = view)]
            self,
            move |popover| {
                let popover = popover.downgrade();
                // Another may take its place first, for more reactions.
                glib::idle_add_local_once(clone!(
                    #[weak]
                    view,
                    move || {
                        if view.menu_on.borrow().as_ref().map(|(_, open)| open) != popover.upgrade().as_ref() {
                            return;
                        }
                        view.menu_on.take();
                        if view.rows.borrow().iter().any(|row| row.stale) {
                            view.reload();
                        }
                    }
                ));
            }
        ));
        dialogs::open_on(popover, bubble.upcast_ref());
    }

    /// What's in a message's menu to keep an emoji that somebody made.
    fn save_emoji(self: &Rc<Self>, emoji: &CustomEmoji, popover: &gtk::Popover) -> gtk::Button {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, px(8));
        if let Some(ui) = self.ui.upgrade() {
            line.append(&ui.emojis.face(&ui.client, &emoji.id(), &emoji.name, among_letters(20)));
        }
        line.append(&gtk::Label::new(Some(&format!("Save :{}:", emoji.name))));
        let button = gtk::Button::builder().child(&line).css_classes(["flat", "save-emoji"]).build();
        let emoji = emoji.clone();
        button.connect_clicked(clone!(
            #[weak(rename_to = view)]
            self,
            #[weak]
            popover,
            move |_| {
                popover.popdown();
                if let Some(ui) = view.ui.upgrade() {
                    emojis::save(&ui, &emoji);
                }
            }
        ));
        button
    }

    /// A row with the usual reactions, and a way to any other, as on phones.
    /// `mine` is there already.
    fn common_reactions(
        self: &Rc<Self>,
        bubble: &gtk::Box,
        id: &str,
        mine: Option<Sign>,
        popover: &gtk::Popover,
    ) -> gtk::Box {
        let row = gtk::Box::builder().spacing(px(2)).build();
        row.add_css_class("common-reactions");
        let mut shown = COMMON_REACTIONS.map(Sign::usual);
        // Yours is among them even when it's another, to take it back.
        if let Some(mine) = &mine
            && !shown.contains(mine)
        {
            shown.rotate_right(1);
            shown[0] = mine.clone();
        }
        for sign in shown {
            let is_mine = mine.as_ref() == Some(&sign);
            let button = gtk::Button::new();
            match (&sign.custom, self.ui.upgrade()) {
                (Some(emoji), Some(ui)) => {
                    button.set_child(Some(&ui.emojis.face(&ui.client, &emoji.id(), &emoji.name, among_letters(24))));
                }
                _ => button.set_label(&sign.text),
            }
            if is_mine {
                button.set_tooltip_text(Some("Take Back"));
                button.add_css_class("mine");
            }
            button.add_css_class("flat");
            let id = id.to_owned();
            button.connect_clicked(clone!(
                #[weak(rename_to = view)]
                self,
                #[weak]
                popover,
                move |_| {
                    popover.popdown();
                    view.react(&id, (!is_mine).then_some(&sign));
                }
            ));
            row.append(&button);
        }
        let more = gtk::Button::builder().icon_name("list-add-symbolic").tooltip_text("More Reactions").build();
        let id = id.to_owned();
        more.connect_clicked(clone!(
            #[weak(rename_to = view)]
            self,
            #[weak]
            popover,
            #[weak]
            bubble,
            move |_| {
                popover.popdown();
                view.choose_reaction(&bubble, &id, mine.clone());
            }
        ));
        row.append(&more);
        row
    }

    /// Any emoji, for a reaction to that message. `mine` is there already.
    fn choose_reaction(self: &Rc<Self>, bubble: &gtk::Box, id: &str, mine: Option<Sign>) {
        let Some(ui) = self.ui.upgrade() else { return };
        let choose = clone!(
            #[weak(rename_to = view)]
            self,
            #[to_owned]
            id,
            #[strong]
            mine,
            move |offered: &Offered| {
                // Choosing your current reaction again takes it back.
                let sign = Sign::from(offered);
                view.react(&id, (mine.as_ref() != Some(&sign)).then_some(&sign));
            }
        );
        // It's there with the others then.
        let again = clone!(
            #[weak(rename_to = view)]
            self,
            #[weak]
            bubble,
            #[to_owned]
            id,
            move |_: &Offered| view.choose_reaction(&bubble, &id, mine.clone())
        );
        self.pop_up(emojis::Panel::new(&ui, choose, again).upcast_ref(), bubble, id);
    }

    /// Change a message of yours where it is: its text turns into a box.
    /// Enter saves, Shift+Enter starts a new line, Escape puts it back.
    fn start_edit(self: &Rc<Self>, id: &str) {
        if let Some(editing) = self.editing.borrow().as_ref().filter(|editing| editing.id == id) {
            editing.editor.grab_focus();
            return;
        }
        self.close_box();
        let mut rows = self.rows.borrow_mut();
        let Some(row) = rows.iter_mut().find(|row| row.shown.message.id == id && editable(&row.shown.message)) else {
            return;
        };
        let (Some(label), Some(body)) = (row.label.clone(), row.parts.body.first().cloned()) else { return };
        let Some(content) = body.parent().and_downcast::<gtk::Box>() else { return };
        let original = text_of(&row.shown.message);
        let editor = gtk::TextView::builder()
            .wrap_mode(gtk::WrapMode::WordChar)
            .accepts_tab(false)
            .hexpand(true)
            .top_margin(2)
            .bottom_margin(2)
            .build();
        editor.update_property(&[gtk::accessible::Property::Label("Edit Message")]);
        // Its lines are as far apart as they were (`line-height` of
        // `.message-text`): they stay where they are.
        let line = f64::from(label.pango_context().metrics(None, None).height()) / f64::from(gtk::pango::SCALE);
        let apart = (line * 0.38).round() as i32;
        editor.set_pixels_inside_wrap(apart);
        editor.set_pixels_above_lines(apart / 2);
        editor.set_pixels_below_lines(apart - apart / 2);
        let buffer = editor.buffer();
        buffer.set_text(&original);
        let field = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        field.add_css_class("composer-frame");
        field.set_margin_top(body.margin_top() + 2);
        field.append(&editor);
        let mentions = Mentions::new(self, &editor, &field);
        let hint = gtk::Label::builder().label("Escape to cancel · Enter to save").xalign(0.0).build();
        hint.add_css_class("meta");
        let cancel = gtk::Button::builder().label("Cancel").build();
        cancel.add_css_class("flat");
        cancel.add_css_class("small");
        let save = gtk::Button::builder().label("Save").build();
        save.add_css_class("suggested-action");
        save.add_css_class("small");
        let line = gtk::Box::new(gtk::Orientation::Horizontal, px(6));
        line.set_margin_top(px(4));
        line.set_margin_bottom(px(4));
        hint.set_hexpand(true);
        line.append(&hint);
        line.append(&cancel);
        line.append(&save);
        let typed = look::Eased::new(&field).of_words(&editor).instead_of(high([&body]));
        typed.add_css_class("around");
        let under = look::Eased::new(&line).instead_of(0);
        content.insert_child_after(&typed, Some(&body));
        content.insert_child_after(&under, Some(&typed));
        body.set_visible(false);
        once(&typed, "boxed");
        look::come_up(&line, &look::Since::default());
        row.parts.body.extend([typed.clone().upcast(), under.clone().upcast()]);
        drop(rows);
        let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        keys.connect_key_pressed(clone!(
            #[weak(rename_to = view)]
            self,
            #[weak]
            mentions,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, state| {
                if mentions.key(key) {
                    return glib::Propagation::Stop;
                }
                let enter = matches!(key, gdk::Key::Return | gdk::Key::KP_Enter);
                if enter && !state.contains(gdk::ModifierType::SHIFT_MASK) {
                    view.save_box();
                    return glib::Propagation::Stop;
                }
                if key == gdk::Key::Escape {
                    view.close_box();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
        ));
        editor.add_controller(keys);
        cancel.connect_clicked(clone!(
            #[weak(rename_to = view)]
            self,
            move |_| view.close_box()
        ));
        save.connect_clicked(clone!(
            #[weak(rename_to = view)]
            self,
            move |_| view.save_box()
        ));
        buffer.place_cursor(&buffer.end_iter());
        buffer.connect_changed(clone!(
            #[weak(rename_to = view)]
            self,
            move |_| view.follows.set(true)
        ));
        self.follows.set(true);
        self.without_scrolling(|| {
            editor.grab_focus();
        });
        let id = id.to_owned();
        let saving = Cell::new(false);
        self.editing.replace(Some(Editing { id, original, typed, under, editor, _mentions: mentions, saving }));
    }

    /// The box a message is edited in stays in view, or where the cursor is,
    /// if there's more of it than that.
    fn follow_box(&self) {
        let editing = self.editing.borrow();
        let Some(editing) = editing.as_ref() else { return };
        if editing.typed.settle() || !self.follows.take() {
            return;
        }
        let Some((row, id)) = self.row_of(&editing.id) else { return };
        let Some(top) = self.top_of(&row) else { return };
        let adjustment = self.scroller.vadjustment();
        let (page, near) = (adjustment.page_size(), f64::from(px(8)));
        // Once it's as high as it's going to be.
        let grows = -editing.typed.sinks() - editing.under.sinks();
        let high = f64::from(row.height()) + grows;
        let top = if self.stick_to_bottom.get() { top - grows } else { top };
        let (from, to) = if high + near <= page {
            (0.0, high)
        } else {
            let (cursor, _) = editing.editor.cursor_locations(None);
            let (_, y) = editing.editor.buffer_to_window_coords(gtk::TextWindowType::Widget, 0, cursor.y());
            let at = gtk::graphene::Point::new(0.0, y as f32);
            let Some(at) = editing.editor.compute_point(&row, &at) else { return };
            let from = f64::from(at.y());
            let last = editing.editor.buffer().iter_at_mark(&editing.editor.buffer().get_insert()).is_end();
            (from, if last { high } else { from + f64::from(cursor.height()) })
        };
        let below = if top + from < 0.0 {
            -from
        } else if top + to + near > page {
            page - to - near
        } else {
            return;
        };
        drop(self.seeks.replace(Some((id, below))));
        self.stick_to_bottom.set(false);
        self.want_glide();
    }

    /// Save what's in the box.
    fn save_box(self: &Rc<Self>) {
        let Some(ui) = self.ui.upgrade() else { return };
        let (message_id, text) = {
            let editing = self.editing.borrow();
            let Some(editing) = editing.as_ref().filter(|editing| !editing.saving.get()) else { return };
            let buffer = editing.editor.buffer();
            let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false).trim().to_owned();
            if text.len() > MAX_TEXT_SIZE {
                return ui.toast("That's too long for one message.");
            }
            editing.saving.set(!text.is_empty() && text != editing.original);
            (editing.id.clone(), text)
        };
        // What's typed next goes there already.
        self.focus_composer();
        if !self.saves(&message_id) {
            return self.close_box();
        }
        let (client, id, view) = (ui.client.clone(), self.id.clone(), Rc::downgrade(self));
        glib::spawn_future_local(async move {
            let saves = message_id.clone();
            let saved = rt::run(async move { client.edit_message(&id, &message_id, &text).await }).await;
            if saved.is_ok() {
                // The message says so any moment, and the box goes.
                glib::timeout_future(PATIENCE).await;
            }
            let Some(view) = view.upgrade().filter(|view| view.saves(&saves)) else { return };
            let Err(error) = saved else { return view.close_box() };
            // Nothing that was typed is lost.
            if let Some(editing) = view.editing.borrow().as_ref() {
                editing.saving.set(false);
                if view.input.has_focus() && view.input.buffer().char_count() == 0 {
                    editing.editor.grab_focus();
                }
            }
            ui.toast(&format!("Not saved: {error}"));
        });
    }

    /// Whether that message is just being saved.
    fn saves(&self, id: &str) -> bool {
        self.editing.borrow().as_ref().is_some_and(|editing| editing.id == id && editing.saving.get())
    }

    /// Put the message back in place of the box it was edited in.
    fn close_box(self: &Rc<Self>) {
        let Some(editing) = self.editing.take() else { return };
        if editing.editor.has_focus() {
            self.focus_composer();
        }
        if let Some(row) = self.rows.borrow_mut().iter_mut().find(|row| row.shown.message.id == editing.id) {
            row.stale = true;
        }
        self.reload();
    }

    /// Try messages that weren't sent again, or delete them.
    async fn handle_unsent(self: Rc<Self>, message_ids: Vec<String>, again: bool) {
        let Some(ui) = self.ui.upgrade() else { return };
        for message_id in message_ids {
            let (client, id) = (ui.client.clone(), self.id.clone());
            let result = rt::run(async move {
                if again {
                    client.resend(&id, &message_id).await
                } else {
                    client.delete_message(&id, &message_id).await
                }
            })
            .await;
            if let Err(error) = result {
                ui.toast(&if again { format!("Not sent: {error}") } else { error.to_string() });
            }
        }
    }

    async fn delete(self: Rc<Self>, message_ids: Vec<String>) {
        let Some(ui) = self.ui.upgrade() else { return };
        let (heading, body) = match message_ids.len() {
            1 => ("Delete Message?".to_owned(), "It disappears for everyone in this chat."),
            several => (format!("Delete All {several}?"), "They disappear for everyone in this chat."),
        };
        if !dialogs::confirm(&ui.window, &heading, body, "Delete").await {
            return;
        }
        for message_id in message_ids {
            let (client, id) = (ui.client.clone(), self.id.clone());
            if let Err(error) = rt::run(async move { client.delete_message(&id, &message_id).await }).await {
                return ui.toast(&error.to_string());
            }
        }
    }

    /// Glide down to the newest message, from however far up.
    fn head_for_newest(self: &Rc<Self>) {
        self.wheel.stop();
        self.back_to_newest();
        if self.stick_to_bottom.replace(true) {
            self.want_glide();
        } else {
            self.gliding.set(Glide::Wanted);
        }
        self.scroller.queue_allocate();
    }

    /// Put the files someone picks above the box, to go with the next message.
    async fn send_file(self: Rc<Self>) {
        let Some(ui) = self.ui.upgrade() else { return };
        let files = choosing::files(&ui.window, "Send Files").await;
        let (here, elsewhere): (Vec<_>, Vec<_>) = files.iter().map(choosing::path).partition(Result::is_ok);
        if let Some(Err(why)) = elsewhere.first() {
            ui.toast(&format!("Couldn't attach it: {why}."));
        }
        self.add_files(&ui, here.into_iter().flatten().collect()).await;
    }

    /// Files or a picture from the clipboard; anything else is pasted as text.
    async fn paste(self: Rc<Self>, clipboard: gdk::Clipboard) {
        let Some(ui) = self.ui.upgrade() else { return };
        #[cfg(windows)]
        let paths = crate::copied::files();
        #[cfg(not(windows))]
        let paths: Vec<_> = clipboard
            .read_value_future(gdk::FileList::static_type(), glib::Priority::DEFAULT)
            .await
            .ok()
            .and_then(|value| value.get::<gdk::FileList>().ok())
            .map(|list| list.files().iter().filter_map(|file| file.path()).collect())
            .unwrap_or_default();
        if !paths.is_empty() {
            return self.add_files(&ui, paths).await;
        }
        // Spreadsheets and the like add a picture of what was copied; with
        // a picture from a browser it's the text (its address) that's extra.
        let formats = clipboard.formats();
        let offers = |what: &str| formats.mime_types().iter().any(|kind| kind.starts_with(what));
        let picture = offers("image/");
        // On X11, xclip hands out a picture as text too when it's asked to.
        let words = offers("text/plain") || formats.contains_type(glib::Type::STRING);
        if words
            && let Ok(Some(text)) = clipboard.read_text_future().await
            && !(picture && (text.is_empty() || is_address(&text)))
        {
            let buffer = self.input.buffer();
            buffer.delete_selection(true, true);
            buffer.insert_at_cursor(&text);
            return;
        }
        match pictures::copied(&clipboard).await {
            Ok(Some(texture)) => {
                // A whole screen takes a moment to compress: not while the window waits.
                let made = gio::spawn_blocking(move || {
                    let bytes = texture.save_to_png_bytes();
                    let picture = pictures::thumbnail(&bytes).unwrap_or(texture);
                    (bytes, Some(picture))
                });
                let Ok((bytes, picture)) = made.await else { return };
                self.add_picked(Pending {
                    name: "Pasted picture.png".into(),
                    mime: "image/png".into(),
                    bytes,
                    picture,
                    tile: RefCell::default(),
                });
            }
            Ok(None) => {}
            Err(error) => ui.toast(&format!("Couldn't paste it: {error}")),
        }
    }

    async fn add_files(self: &Rc<Self>, ui: &Rc<Ui>, paths: Vec<std::path::PathBuf>) {
        let mut failed = Vec::new();
        for path in paths {
            let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
            let (content_type, _) = gio::content_type_guess(Some(&path), None::<&[u8]>);
            let mime = gio::content_type_get_mime_type(&content_type)
                .map(|mime| mime.to_string())
                .unwrap_or_else(|| "application/octet-stream".into());
            let bytes = match rt::run(read_sendable(path)).await {
                Ok(bytes) => glib::Bytes::from_owned(bytes),
                Err(error) => {
                    failed.push(format!("Couldn't attach {name}: {error}"));
                    continue;
                }
            };
            let picture = if mime.starts_with("image/") {
                let bytes = bytes.clone();
                gio::spawn_blocking(move || pictures::thumbnail(&bytes)).await.ok().and_then(Result::ok)
            } else if mime.starts_with("video/") {
                let first = media::first_frame(bytes.clone());
                glib::future_with_timeout(FIRST_PICTURE, first).await.ok().flatten()
            } else {
                None
            };
            self.add_picked(Pending { name, mime, bytes, picture, tile: RefCell::default() });
        }
        match failed.as_slice() {
            [] => {}
            [one] => ui.toast(one),
            [first, others @ ..] => ui.toast(&format!("{first} (And {} more.)", others.len())),
        }
    }

    fn add_picked(self: &Rc<Self>, pending: Pending) {
        self.picked.borrow_mut().push(pending);
        self.gently(false);
        // What was sent from there and isn't in the chat yet would be over it.
        self.air.give_up();
        self.show_picked();
        self.input.grab_focus();
    }

    /// The row of what's waiting: click one to see it, or × to take it out.
    fn show_picked(self: &Rc<Self>) {
        let picked = self.picked.borrow();
        let waits =
            |tile: &gtk::Widget| picked.iter().any(|one| one.tile.borrow().as_ref().is_some_and(|it| it == tile));
        let tiles: Vec<gtk::Widget> =
            std::iter::successors(self.picked_row.first_child(), gtk::Widget::next_sibling).collect();
        // Those that are on their way out go by themselves.
        let goes = |tile: &gtk::Widget| tile.downcast_ref::<gtk::Revealer>().is_some_and(|tile| !tile.reveals_child());
        for tile in tiles.iter().filter(|tile| !waits(tile) && !goes(tile)) {
            self.picked_row.remove(tile);
        }
        self.picked_bar.reveal(!picked.is_empty());
        self.show_send();
        let beside = tiles.iter().any(waits);
        let mut before: Option<gtk::Revealer> = None;
        for pending in picked.iter() {
            let tile = pending.tile.borrow().clone().filter(|tile| tile.parent().is_some());
            let tile = tile.unwrap_or_else(|| {
                let tile = self.tile(pending);
                self.picked_row.insert_child_after(&tile, before.as_ref());
                pending.tile.replace(Some(tile.clone()));
                // The first ones come up with the whole row.
                tile.set_reveal_child(!beside);
                tile.set_reveal_child(true);
                tile
            });
            before = Some(tile);
        }
    }

    /// It isn't to be sent after all.
    fn unpick(self: &Rc<Self>, tile: &gtk::Revealer) {
        self.picked.borrow_mut().retain(|one| one.tile.borrow().as_ref() != Some(tile));
        self.input.grab_focus();
        if self.picked.borrow().is_empty() {
            // It goes with the whole row.
            self.picked_bar.reveal(false);
            self.show_send();
            let view = Rc::downgrade(self);
            glib::timeout_add_local_once(Duration::from_millis(600), move || {
                if let Some(view) = view.upgrade() {
                    view.show_picked();
                }
            });
            return;
        }
        self.air.leave(tile);
        tile.set_opacity(0.0);
        tile.set_can_target(false);
        tile.connect_child_revealed_notify(clone!(
            #[weak(rename_to = row)]
            self.picked_row,
            move |tile| {
                if !tile.is_child_revealed() && tile.parent().is_some() {
                    row.remove(tile);
                }
            }
        ));
        tile.set_reveal_child(false);
    }

    fn tile(self: &Rc<Self>, pending: &Pending) -> gtk::Revealer {
        let shown: gtk::Widget = match &pending.picture {
            Some(picture) => gtk::Picture::builder()
                .paintable(picture)
                .content_fit(gtk::ContentFit::Cover)
                .can_shrink(true)
                .build()
                .upcast(),
            None => {
                let sign = gtk::Image::builder().icon_name(files::icon_for(&pending.mime)).pixel_size(px(20)).build();
                sign.add_css_class("dim-label");
                let unbroken = gtk::pango::AttrList::new();
                unbroken.insert(gtk::pango::AttrInt::new_insert_hyphens(false));
                let label = gtk::Label::builder()
                    .label(&pending.name)
                    .attributes(&unbroken)
                    .xalign(0.0)
                    .wrap(true)
                    .wrap_mode(gtk::pango::WrapMode::WordChar)
                    .lines(2)
                    .ellipsize(gtk::pango::EllipsizeMode::Middle)
                    .width_chars(pending.name.chars().count().clamp(4, 18) as i32)
                    .max_width_chars(18)
                    .css_classes(["caption"])
                    .build();
                // Beside what takes it out again.
                let file = gtk::Box::builder().spacing(px(8)).margin_start(px(12)).margin_end(px(34)).build();
                file.append(&sign);
                file.append(&label);
                file.upcast()
            }
        };
        shown.set_size_request(px(72), px(72));
        shown.set_tooltip_text(Some(&pending.name));
        let tile = gtk::Overlay::builder().child(&shown).overflow(gtk::Overflow::Hidden).margin_end(px(8)).build();
        tile.add_css_class("picked");
        let slides = gtk::Revealer::builder()
            .child(&tile)
            .transition_type(gtk::RevealerTransitionType::SlideRight)
            .transition_duration(180)
            .build();
        let remove = gtk::Button::builder()
            .icon_name("window-close-symbolic")
            .tooltip_text(format!("Remove {}", pending.name))
            .halign(gtk::Align::End)
            .valign(gtk::Align::Start)
            .margin_top(px(2))
            .margin_end(px(2))
            .build();
        remove.add_css_class("circular");
        remove.add_css_class(if pending.picture.is_some() { "osd" } else { "flat" });
        remove.connect_clicked(clone!(
            #[weak(rename_to = view)]
            self,
            #[weak]
            slides,
            move |_| view.unpick(&slides)
        ));
        tile.add_overlay(&remove);
        if let Some(picture) = pending.picture.clone() {
            let (name, bytes) = (pending.name.clone(), pending.bytes.clone());
            let is_video = pending.mime.starts_with("video/");
            if is_video {
                let sign = gtk::Image::builder().icon_name("media-playback-start-symbolic").pixel_size(px(24)).build();
                sign.set_can_target(false);
                sign.add_css_class("picked-video");
                tile.add_overlay(&sign);
            }
            let click = gtk::GestureClick::new();
            click.connect_released(clone!(
                #[weak(rename_to = view)]
                self,
                #[weak]
                shown,
                move |_, _, _, _| {
                    let Some(ui) = view.ui.upgrade() else { return };
                    let (name, first, bytes) = (name.clone(), picture.clone(), bytes.clone());
                    viewer::preview(&ui, viewer::Picked { name, first, bytes, is_video }, &shown, px(look::PICKED));
                }
            ));
            shown.add_controller(click);
            shown.set_cursor_from_name(Some("pointer"));
        }
        slides
    }
}

/// How much room some of a message takes now.
fn high<'a>(parts: impl IntoIterator<Item = &'a gtk::Widget>) -> i32 {
    let high = |part: &gtk::Widget| {
        let wide = part.parent().filter(|_| part.is_visible())?.width();
        Some(part.measure(gtk::Orientation::Vertical, wide).1)
    };
    parts.into_iter().filter_map(high).sum()
}

/// Come in with the style sheet's animation of that name, but only this once:
/// when something is put in before a widget, GTK begins its animations again.
fn once(widget: &impl IsA<gtk::Widget>, animation: &'static str) {
    widget.add_css_class(animation);
    let widget = widget.downgrade();
    glib::timeout_add_local_once(Duration::from_millis(600), move || {
        if let Some(widget) = widget.upgrade() {
            widget.remove_css_class(animation);
        }
    });
}

/// How long what's written in waits for what was sent from there.
const PATIENCE: Duration = Duration::from_millis(500);

/// A video that's picked is shown by its name if its first picture takes
/// longer.
const FIRST_PICTURE: Duration = Duration::from_secs(1);

/// Sending usually takes a moment; only say so when it takes longer.
const SLOW_SEND: Duration = Duration::from_millis(1500);

/// A message and what's shown with it.
fn members<'a>(message: &'a Message, part: &'a Part) -> &'a [Message] {
    match part {
        Part::Leads(members) => members,
        Part::Alone | Part::Gone(_) | Part::Follows => std::slice::from_ref(message),
    }
}

/// The emoji in these messages, and on them, that somebody made.
fn customs(messages: &[Message]) -> Vec<CustomEmoji> {
    let mut found: Vec<CustomEmoji> = Vec::new();
    for message in messages {
        let reactions = message.reactions.iter().filter_map(|reaction| reaction.custom.as_ref());
        for emoji in message.body.emojis().iter().chain(reactions) {
            if found.iter().all(|other| other.id() != emoji.id()) {
                found.push(emoji.clone());
            }
        }
    }
    found
}

/// The ones that weren't sent, of a message and what's shown with it.
fn unsent(message: &Message, part: &Part) -> Vec<String> {
    let members = members(message, part);
    let failed = |member: &&Message| {
        member.status == MessageStatus::Failed
            && matches!(member.body, MessageBody::Text { .. } | MessageBody::Attachment(_))
    };
    members.iter().filter(failed).map(|member| member.id.clone()).collect()
}

/// Yours, text, and sent (or on its way).
fn editable(message: &Message) -> bool {
    message.outgoing && matches!(message.body, MessageBody::Text { .. }) && message.status != MessageStatus::Failed
}

/// Whose message it is, as it's written over it.
fn sender(message: &Message) -> &str {
    if message.sender_username.is_empty() { "You" } else { &message.sender_username }
}

/// A call or a notice, rather than something someone wrote or sent.
fn is_event(message: &Message) -> bool {
    matches!(message.body, MessageBody::Call { .. } | MessageBody::Notice { .. })
}

fn sending_slowly(message: &Message) -> bool {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as i64;
    message.status == MessageStatus::Sending && now - message.sent_at >= SLOW_SEND.as_millis() as i64
}

/// What's said of a message, and those shown with it, while they're on their
/// way: how far the files are, if they take a while.
fn sending(message: &Message, part: &Part) -> Option<String> {
    let members = members(message, part);
    if !members.iter().any(sending_slowly) {
        return None;
    }
    let gone = |member: &Message| match member.status {
        MessageStatus::Sending => u32::from(member.uploaded.unwrap_or(0)),
        _ => 100,
    };
    Some(match members.iter().map(gone).sum::<u32>() / members.len() as u32 {
        0 => "Sending…".to_owned(),
        percent => format!("Sending… {percent}%"),
    })
}

/// What goes under a message. Only what's worth saying: edited, or not sent
/// yet.
fn notes(message: &Message, part: &Part) -> String {
    let mut notes = Vec::new();
    if message.edited {
        notes.push("Edited".to_owned());
    }
    match message.status {
        MessageStatus::Failed => notes.push("Not sent".to_owned()),
        MessageStatus::Sending | MessageStatus::Sent if sending(message, part).is_some() => {
            notes.extend(sending(message, part));
        }
        _ => {}
    }
    notes.join(" · ")
}

fn text_of(message: &Message) -> String {
    match &message.body {
        MessageBody::Text { text, .. } => text.clone(),
        _ => String::new(),
    }
}

/// Messages further apart than this start a new run, with its own heading.
const RUN_GAP_MS: i64 = 5 * 60 * 1000;

/// The size of the picture on top.
const FACE: i32 = 30;
/// Of those beside messages.
const AVATAR: i32 = 36;
/// Of your own, where the line ends.
const MINE: i32 = 38;
/// And of whoever is typing.
const TYPING: i32 = 20;
/// Between the messages and what's under them. Only the line goes through it.
const UNDER: i32 = 3;

/// In a large group, only so many are on the line where they've read to.
const MOST_READERS: usize = 30;

/// Messages from the same person close together share one heading.
fn continues(previous: &Message, message: &Message) -> bool {
    previous.sender_user_id == message.sender_user_id
        && !is_event(previous)
        && message.sent_at - previous.sent_at < RUN_GAP_MS
        && same_day(previous.sent_at, message.sent_at)
}

/// How a message looks, coming after the one before it. `new`: the line over
/// what's new is between the two.
fn shown(ui: &Ui, message: &Message, previous: Option<&Message>, part: Part, new: bool) -> Shown {
    // A call says itself who called.
    let continues = is_event(message) || !new && previous.is_some_and(|previous| continues(previous, message));
    // Leaving out what changes without looking any different, other than in
    // the notes.
    let looks = |message: &Message| Message {
        received_at: 0,
        seen_by: 0,
        readers: Vec::new(),
        uploaded: None,
        status: match message.status {
            MessageStatus::Sending => MessageStatus::Sent,
            status => status,
        },
        ..message.clone()
    };
    Shown {
        message: looks(message),
        time: clock_time(message.sent_at),
        day: previous
            .is_none_or(|previous| !same_day(previous.sent_at, message.sent_at))
            .then(|| day_name(message.sent_at)),
        new,
        heading: !continues,
        notes: match &part {
            Part::Leads(_) if message.status != MessageStatus::Failed && !unsent(message, &part).is_empty() => {
                "Some not sent".to_owned()
            }
            _ => notes(message, &part),
        },
        part: match &part {
            Part::Leads(members) => Part::Leads(members.iter().map(looks).collect()),
            _ => part,
        },
        picture: if continues { None } else { ui.picture(&message.sender_user_id) },
        in_call: matches!(message.body, MessageBody::Call { ended: false, .. })
            && ui.calls.joined().as_ref() == Some(&message.conversation_id),
    }
}

fn same_day(a: i64, b: i64) -> bool {
    let day = |milliseconds: i64| {
        glib::DateTime::from_unix_local(milliseconds / 1000).ok().map(|time| (time.year(), time.day_of_year()))
    };
    day(a) == day(b)
}

/// "3:45 PM", or "15:45".
fn clock_time(milliseconds: i64) -> String {
    glib::DateTime::from_unix_local(milliseconds / 1000).map(|time| crate::clock::time(&time)).unwrap_or_default()
}

/// "Today", "Yesterday", "Monday, December 21", with the year when it's another.
fn day_name(milliseconds: i64) -> String {
    let (Ok(time), Ok(now)) = (glib::DateTime::from_unix_local(milliseconds / 1000), glib::DateTime::now_local())
    else {
        return String::new();
    };
    match crate::clock::days_ago(&time, &now) {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ => {
            let format = if time.year() == now.year() { "%A, %B %-e" } else { "%A, %B %-e, %Y" };
            time.format(format).map(|day| day.to_string()).unwrap_or_default()
        }
    }
}

/// "since Monday, December 21", but "since yesterday".
fn in_a_sentence(day: &str) -> String {
    match day {
        "Today" => "today".into(),
        "Yesterday" => "yesterday".into(),
        day => day.to_owned(),
    }
}

/// Words beside something on the line that's `wide`.
fn beside(on_line: &impl IsA<gtk::Widget>, wide: i32, words: &impl IsA<gtk::Widget>) -> gtk::Box {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, px(34 - wide / 2));
    line.set_margin_start(px(look::LINE - wide / 2));
    on_line.set_valign(gtk::Align::Center);
    line.append(on_line);
    line.append(words);
    line
}

/// For a new day the line is wound round itself, and also where what's new
/// begins.
fn add_dividers(row: &gtk::Box, day: Option<&str>, new: bool, hue: Hue) -> Option<look::Piece> {
    let text = match (day, new) {
        (Some(day), true) => format!("{day} · New"),
        (Some(day), false) => day.to_owned(),
        (None, true) => "New".to_owned(),
        (None, false) => return None,
    };
    let words = gtk::Box::builder().spacing(px(12)).hexpand(true).build();
    words.append(&gtk::Label::new(Some(&text)));
    if new {
        words.append(&gtk::Separator::builder().hexpand(true).valign(gtk::Align::Center).build());
    }
    // From what the line comes in to what it leaves in, but what's new is
    // marked in your own.
    let mut round = if new { look::mine() } else { hue }.both();
    round.reverse();
    let wound = look::Piece::wound(&round);
    let line = beside(&wound, 18, &words);
    line.add_css_class("divider");
    if new {
        line.add_css_class("new");
    }
    row.append(&line);
    Some(wound)
}

/// GIFs move.
fn move_along(ui: &Rc<Ui>, picture: &gtk::Picture, attachment: &Attachment) {
    if !moving::may(attachment) {
        return;
    }
    let (ui, attachment) = (Rc::downgrade(ui), attachment.clone());
    let load = async move || files::try_fetch(&ui.upgrade()?, &attachment).await.ok();
    moving::play(picture, load, pictures::THUMBNAIL, |picture, frame| picture.set_paintable(Some(&frame)));
}

/// A voice message's button does this next.
fn show_playing(button: &gtk::Button, playing: bool) {
    let (icon, does) =
        if playing { ("media-playback-pause-symbolic", "Pause") } else { ("media-playback-start-symbolic", "Play") };
    button.set_icon_name(icon);
    button.set_tooltip_text(Some(does));
}

/// A file's contents, unless it can't be sent anyway: looking first, as a
/// film may not even fit into memory.
async fn read_sendable(path: std::path::PathBuf) -> anyhow::Result<Vec<u8>> {
    let about = tokio::fs::metadata(&path).await?;
    anyhow::ensure!(!about.is_dir(), "it's a folder. Put what's in it into a ZIP file first.");
    anyhow::ensure!(about.is_file(), "it isn't a file.");
    anyhow::ensure!(about.len() <= MAX_FILE_SIZE as u64, "files can be at most 100 MB.");
    Ok(tokio::fs::read(path).await?)
}

/// Whether all of it is one link.
fn is_address(text: &str) -> bool {
    let text = text.trim();
    let kinds = ["https://", "http://", "file:", "data:", "blob:"];
    kinds.iter().any(|kind| text.starts_with(kind)) && !text.contains(char::is_whitespace)
}

/// How wide pictures may be: less in a window as narrow as a phone.
fn widest(ui: &Ui) -> i32 {
    if ui.narrow() { 260 } else { ALBUM_PAGE as i32 }
}

/// How big an album's pages are: room for each picture whole, at most
/// [`ALBUM_PAGE`] either way. Sizes not known yet don't count.
fn album_page(sizes: impl Iterator<Item = Option<(u32, u32)>>, widest: i32) -> (i32, i32) {
    let most = f64::from(ALBUM_PAGE);
    let fitted = sizes.flatten().filter(|(width, height)| *width > 0 && *height > 0).map(|(width, height)| {
        let (width, height) = (f64::from(width), f64::from(height));
        let scale = (f64::from(widest) / width).min(most / height).min(1.0);
        ((width * scale).round() as i32, (height * scale).round() as i32)
    });
    // Never too small for the arrows.
    fitted
        .reduce(|page, size| (page.0.max(size.0), page.1.max(size.1)))
        .map_or((widest, widest * 3 / 4), |(width, height)| (width.max(160), height.max(120)))
}

/// Clicks in it are its own. GTK's text views let them through, and the
/// window's lower bar takes a double click for one that makes the window fill
/// the screen: so it did for a word that was to be selected.
fn keep_clicks(widget: &impl IsA<gtk::Widget>) {
    let clicks = gtk::EventControllerLegacy::new();
    clicks.connect_event(|_, event| match event.event_type() {
        gdk::EventType::ButtonPress | gdk::EventType::TouchBegin => glib::Propagation::Stop,
        _ => glib::Propagation::Proceed,
    });
    widget.add_controller(clicks);
}

#[cfg(test)]
mod tests {
    use tether_core::CallRecord;

    use super::*;

    #[test]
    fn addresses_are_one_link_and_nothing_else() {
        assert!(is_address("https://example.org/cat.png\n"));
        assert!(is_address("data:image/png;base64,iVBORw0"));
        for text in ["", "Name\tPrice", "https://example.org is down", "http"] {
            assert!(!is_address(text), "{text}");
        }
    }

    fn message(id: &str, body: MessageBody) -> Message {
        Message {
            id: id.into(),
            conversation_id: "chat".into(),
            sender_user_id: "robin".into(),
            sender_username: "robin".into(),
            outgoing: false,
            sent_at: 0,
            received_at: 0,
            body,
            status: MessageStatus::Received,
            edited: false,
            reactions: Vec::new(),
            seen_by: 0,
            readers: Vec::new(),
            reply: None,
            uploaded: None,
        }
    }

    fn picture(id: &str, album: &str, index: u32) -> Message {
        let attachment = Attachment {
            blob_id: id.into(),
            key: Vec::new(),
            sha256: Vec::new(),
            size: 1,
            mime: "image/png".into(),
            name: "a.png".into(),
            caption: None,
            emojis: Vec::new(),
            voice: false,
            duration_ms: None,
            loudness: Vec::new(),
            width: None,
            height: None,
            album: Some(tether_core::Album { id: album.into(), index, count: 3 }),
            reply_to: None,
        };
        message(id, MessageBody::Attachment(attachment))
    }

    #[test]
    fn the_line_over_whats_new_is_there_once() {
        let gone = |id| message(id, MessageBody::Deleted);
        let messages = [
            gone("1"),
            gone("2"),
            gone("3"),
            picture("4", "a", 0),
            picture("5", "a", 1),
            picture("6", "a", 2),
            gone("7"),
        ];
        let over = |new: Option<&str>| -> Vec<&str> {
            let parts = parts(&messages, new);
            let marked = messages.iter().zip(&parts).filter(|(message, part)| part.has(message, new));
            marked.map(|(message, _)| message.id.as_str()).collect()
        };
        assert_eq!(over(Some("1")), ["1"]);
        assert_eq!(over(Some("2")), ["2"], "those deleted are counted from there on");
        assert_eq!(over(Some("4")), ["4"]);
        assert_eq!(over(Some("5")), ["4"], "over the whole album");
        assert_eq!(over(Some("7")), ["7"]);
        assert!(over(None).is_empty() && over(Some("8")).is_empty());
    }

    #[test]
    fn what_shows_as_one_is_read_as_one() {
        let text = |id: &str| MessageBody::Text { text: id.into(), reply_to: None, link: None, emojis: Vec::new() };
        let said = |id| message(id, text(id));
        let gone = |id| message(id, MessageBody::Deleted);
        let messages = [
            said("0"),
            picture("1", "a", 0),
            said("2"),
            picture("3", "a", 1),
            gone("4"),
            gone("5"),
            gone("6"),
            picture("7", "b", 0),
            picture("8", "c", 0),
            picture("9", "b", 1),
            said("10"),
            picture("11", "c", 1),
        ];
        let from = |at| whole_from(&messages, at);
        assert_eq!(from(0), 0);
        assert_eq!(from(1), 1, "nothing before belongs to it");
        assert_eq!(from(2), 1, "a picture further down belongs to one before");
        assert_eq!(from(3), 1);
        assert_eq!(from(4), 4, "deleted ones after an album");
        assert_eq!(from(6), 4, "all of those deleted");
        assert_eq!(from(7), 7);
        assert_eq!(from(11), 7, "one album leads to the next");
        assert_eq!(from(12), 12, "none at all");
        assert_eq!(whole_from(&messages[..11], 10), 10);
        // Somebody else's album isn't this one, whatever it's called.
        let mut others = [picture("1", "a", 0), picture("2", "a", 1)];
        others[0].sender_user_id = "mira".into();
        assert_eq!(whole_from(&others, 1), 1);
    }

    #[test]
    fn a_call_is_only_new_until_you_take_it() {
        let over = |ended, record| {
            let call = [message("1", MessageBody::Call { call_id: "a".into(), video: false, ended, record })];
            parts(&call, Some("1"))[0].has(&call[0], Some("1"))
        };
        let never = CallRecord::default();
        assert!(over(true, never), "you missed it");
        assert!(over(false, never), "it still goes on, without you");
        assert!(!over(false, CallRecord { joined: true, ..never }));
        assert!(!over(true, CallRecord { declined: true, ..never }));
    }

    #[test]
    fn album_pages_fit_every_picture_whole() {
        // Two desktop screenshots; one with a phone's; none known; tiny.
        assert_eq!(album_page([Some((2560, 1440)), Some((1920, 1080))].into_iter(), 320), (320, 180));
        assert_eq!(album_page([Some((1920, 1080)), Some((1080, 2400)), None].into_iter(), 320), (320, 320));
        assert_eq!(album_page([None, None].into_iter(), 320), (320, 240));
        assert_eq!(album_page([Some((32, 32))].into_iter(), 320), (160, 120));
        assert_eq!(album_page([Some((2560, 1440)), Some((1080, 2400))].into_iter(), 260), (260, 320));
    }
}
