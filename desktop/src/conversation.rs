//! One open conversation: its messages and the composer.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::{Rc, Weak},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use adw::prelude::*;
use gtk::{
    gdk, gio,
    glib::{self, clone},
};
use tether_core::{
    Album, Attachment, Conversation, ConversationKind, ConversationState, LinkPreview, Message, MessageBody,
    MessageStatus,
};

use crate::{
    dialogs,
    media::{self, Video},
    pictures, rt,
    selection::{self, Piece, Selection, Spot},
    ui::Ui,
    voice,
};

/// Pictures and videos up to this size are fetched without asking.
const INLINE_LIMIT: u64 = 20 * 1024 * 1024;
/// How wide and tall an album's pages are at most.
const ALBUM_PAGE: u32 = 320;

/// How many messages are drawn at first: enough to fill a window, few enough
/// that a conversation opens at once.
const PAGE: u32 = 50;
/// How far back following a reply goes, in messages.
const JUMP: usize = 2000;
/// How many older ones come at a time when scrolling up: few enough that
/// adding them doesn't hold up the scrolling.
const OLDER: u32 = 25;
/// How many messages go in one block of the list.
const BLOCK: i32 = 50;
/// The fastest a fling carried on here goes, in pixels a second.
const MAX_FLING: f64 = 12_000.0;

pub struct ConversationView {
    pub id: String,
    ui: Weak<Ui>,
    root: adw::ToolbarView,
    title: gtk::Label,
    subtitle: gtk::Label,
    face: adw::Avatar,
    menu: gtk::MenuButton,
    call: gtk::Button,
    video_call: gtk::Button,
    request: adw::Banner,
    warning: adw::Banner,
    left: adw::Banner,
    /// Blocks of messages, each in a row of its own. Not a box: one added on
    /// top would move every block after it in the style tree, and GTK would
    /// work out the style of every message again.
    messages: gtk::Grid,
    /// The blocks, top to bottom, and the grid row of the first.
    blocks: RefCell<std::collections::VecDeque<gtk::Box>>,
    first_row: Cell<i32>,
    scroller: gtk::ScrolledWindow,
    composer: gtk::Box,
    input: gtk::TextView,
    /// "Message Alice", while the box is empty.
    hint: gtk::Label,
    send: gtk::Button,
    /// Down to the newest message, and how many came since you went up.
    down: gtk::Revealer,
    down_count: gtk::Label,
    missed: Cell<u32>,
    /// The buttons that float over the message under the pointer.
    tools: gtk::Box,
    tool_buttons: [(gtk::Button, &'static str); 4],
    hovered: RefCell<Option<String>>,
    /// Where on its message a menu opens.
    menu_at: Cell<Option<(i32, i32)>>,
    /// The first message that was new when the conversation opened.
    new_from: RefCell<Option<String>>,
    actions: RefCell<Option<gio::SimpleActionGroup>>,
    stick_to_bottom: Cell<bool>,
    /// The adjustment's height and page as last laid out.
    laid_out: Cell<(f64, f64)>,
    gliding: Cell<Glide>,
    /// What stays put on screen while messages around it change size.
    anchor: RefCell<Option<Anchor>>,
    /// The app is moving the scrollbar, not the person.
    placing: Cell<bool>,
    /// What's drawn, in order. Only what changed is drawn again.
    rows: RefCell<Vec<Row>>,
    typing: gtk::Label,
    reply_bar: gtk::Revealer,
    reply_label: gtk::Label,
    /// The message the next one answers.
    replying_to: RefCell<Option<Message>>,
    frame: gtk::Box,
    mic: gtk::Button,
    recording: gtk::Box,
    record_label: gtk::Label,
    recorder: RefCell<Option<voice::Recorder>>,
    playing: RefCell<Option<Rc<Playing>>>,
    /// The bubble of each message on screen, to jump to from a reply.
    bubbles: RefCell<HashMap<String, gtk::Box>>,
    /// What each message's menu can do.
    offered: RefCell<HashMap<String, Vec<glib::GString>>>,
    /// How many messages to draw, and whether there are older ones.
    limit: Cell<u32>,
    more: Cell<bool>,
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
    selection: RefCell<Option<Selection>>,
    /// Where the pointer is (in the scroller) while dragging a selection.
    dragging: Cell<Option<(f64, f64)>>,
    /// Each video on screen, by message: kept when its message is redrawn,
    /// so it plays on.
    videos: RefCell<HashMap<String, Rc<Video>>>,
    /// The message being edited, where it is in the chat.
    editing: RefCell<Option<Editing>>,
    /// Picked or pasted to send: shown above the box until sent, with what's
    /// written there as their caption.
    picked: RefCell<Vec<Pending>>,
    picked_row: gtk::Box,
    picked_bar: gtk::ScrolledWindow,
}

/// What was being written when a conversation was left, for coming back to.
#[derive(Default)]
pub struct Draft {
    pub text: String,
    reply: Option<Message>,
    picked: Vec<Pending>,
}

/// A file waiting above the box to be sent.
struct Pending {
    name: String,
    mime: String,
    bytes: glib::Bytes,
    picture: Option<gdk::Texture>,
}

/// A message's text, swapped for a box to change it in.
struct Editing {
    id: String,
    original: String,
    /// The box and what's under it; moved into the message when it's redrawn.
    frame: gtk::Box,
    editor: gtk::TextView,
}

/// Easing down to a message that just came.
#[derive(Clone, Copy, PartialEq)]
enum Glide {
    No,
    /// Once the new message has its place.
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
    /// When it came: older ones are fetched from before the first.
    received_at: i64,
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
    /// What's under it: edited, not sent yet, seen.
    notes: String,
    picture: Option<gdk::Texture>,
    /// In a group, who has read your newest message: their names and pictures.
    seen: Vec<(String, Option<gdk::Texture>)>,
}

/// Pictures, videos and files sent together show as one: the first of them
/// in the conversation shows them all, the others nothing.
#[derive(Clone, PartialEq)]
enum Part {
    Alone,
    /// The whole album, in order (this one too).
    Leads(Vec<Message>),
    Follows,
}

/// Each message's part, among those loaded.
fn parts(messages: &[Message]) -> Vec<Part> {
    let key = |message: &Message| match &message.body {
        MessageBody::Attachment(Attachment { album: Some(album), voice: false, .. }) => {
            Some((message.sender_user_id.clone(), album.id.clone()))
        }
        _ => None,
    };
    let mut albums: HashMap<(String, String), Vec<&Message>> = HashMap::new();
    for message in messages {
        if let Some(key) = key(message) {
            albums.entry(key).or_default().push(message);
        }
    }
    messages
        .iter()
        .map(|message| {
            let Some(members) = key(message).and_then(|key| albums.get(&key)) else { return Part::Alone };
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
            Part::Leads(
                members
                    .into_iter()
                    .map(|member| Message { received_at: 0, seen_by: 0, readers: Vec::new(), ..member })
                    .collect(),
            )
        })
        .collect()
}

/// The voice message being played.
struct Playing {
    file_id: String,
    player: media::Player,
    paused: Cell<bool>,
    /// The bubble's controls; replaced when the messages are redrawn.
    button: RefCell<gtk::Button>,
    label: RefCell<gtk::Label>,
    slider: RefCell<gtk::Scale>,
    total: String,
    /// Where to go once the player knows the length (it can't seek before).
    pending: Cell<Option<Duration>>,
    /// The slider was just moved: don't move it back to where the sound was.
    moved_at: Cell<Option<std::time::Instant>>,
}

impl ConversationView {
    pub fn new(ui: &Rc<Ui>, id: &str) -> tether_core::Result<Rc<Self>> {
        let conversation = ui.client.conversation(id)?;
        let line = |class: &str| {
            let label = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
            label.add_css_class(class);
            label
        };
        let (title, subtitle) = (line("name"), line("detail"));
        let menu = gtk::MenuButton::builder().icon_name("view-more-symbolic").tooltip_text("Conversation Menu").build();
        let header = adw::HeaderBar::new();
        // Their picture and name: a click shows who's in it.
        let face = pictures::avatar(32, &conversation.title, None);
        let heading = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        heading.append(&face);
        let words = gtk::Box::builder().orientation(gtk::Orientation::Vertical).valign(gtk::Align::Center).build();
        words.append(&title);
        words.append(&subtitle);
        heading.append(&words);
        let details = gtk::Button::builder()
            .child(&heading)
            .tooltip_text("Conversation Details")
            .action_name("conv.details")
            .valign(gtk::Align::Center)
            .build();
        details.add_css_class("flat");
        details.add_css_class("title-button");
        header.set_title_widget(Some(&details));
        header.pack_end(&menu);
        let call = gtk::Button::builder().icon_name("call-start-symbolic").tooltip_text("Call").build();
        header.pack_end(&call);
        let video_call = gtk::Button::builder().icon_name("camera-web-symbolic").tooltip_text("Video Call").build();
        header.pack_end(&video_call);

        let request = adw::Banner::builder().button_label("Accept").build();
        let warning = adw::Banner::new("");
        let left = adw::Banner::new("You're no longer in this conversation.");

        let messages = gtk::Grid::builder().margin_top(4).margin_bottom(12).valign(gtk::Align::End).build();
        let clamp = adw::Clamp::builder().maximum_size(1000).tightening_threshold(600).child(&messages).build();
        let scroller = gtk::ScrolledWindow::builder()
            .child(&clamp)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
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
            .min_content_height(36)
            .max_content_height(220)
            .hexpand(true)
            .build();
        let hint = gtk::Label::builder()
            .xalign(0.0)
            .yalign(0.5)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .can_target(false)
            .build();
        hint.add_css_class("composer-hint");
        let writing = gtk::Overlay::builder().child(&writing).valign(gtk::Align::Center).build();
        writing.add_overlay(&hint);
        let round = |icon: &str, label: &str| {
            let button = gtk::Button::builder().icon_name(icon).tooltip_text(label).valign(gtk::Align::End).build();
            button.add_css_class("circular");
            button
        };
        let emoji = round("face-smile-symbolic", "Insert an Emoji");
        emoji.add_css_class("flat");
        // GTK's own emoji chooser, which types into the message at the cursor.
        emoji.connect_clicked(clone!(
            #[weak]
            input,
            move |_| {
                input.grab_focus();
                input.emit_insert_emoji();
            }
        ));
        let attach = round("mail-attachment-symbolic", "Send a File");
        attach.add_css_class("flat");
        let mic = round("audio-input-microphone-symbolic", "Record a Voice Message");
        mic.add_css_class("flat");
        let cancel_recording = round("user-trash-symbolic", "Throw Away the Recording");
        cancel_recording.add_css_class("flat");
        let dot = gtk::Label::new(Some("●"));
        dot.add_css_class("recording-dot");
        let record_label = gtk::Label::builder().label("Recording 0:00").xalign(0.0).hexpand(true).build();
        record_label.add_css_class("numeric");
        let recording = gtk::Box::builder().spacing(8).hexpand(true).visible(false).build();
        recording.append(&cancel_recording);
        recording.append(&dot);
        recording.append(&record_label);
        // In the microphone's place once there's something to send.
        let send = round("send-message-symbolic", "Send");
        send.add_css_class("suggested-action");
        send.set_visible(false);
        let frame = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        frame.set_hexpand(true);
        frame.append(&attach);
        frame.append(&writing);
        frame.append(&emoji);
        let composer = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(4)
            .margin_top(6)
            .margin_bottom(12)
            .margin_start(12)
            .margin_end(12)
            .build();
        composer.add_css_class("composer");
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
        let reply_line = gtk::Box::builder().spacing(6).margin_start(12).margin_end(12).margin_top(6).build();
        reply_line.add_css_class("replying");
        reply_line.append(&reply_label);
        reply_line.append(&cancel_reply);
        let reply_bar = gtk::Revealer::builder().child(&reply_line).build();
        let picked_row = gtk::Box::builder().spacing(8).build();
        let picked_bar = gtk::ScrolledWindow::builder()
            .child(&picked_row)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .margin_start(16)
            .margin_end(8)
            .margin_top(6)
            .visible(false)
            .build();
        let bottom = gtk::Box::new(gtk::Orientation::Vertical, 0);
        bottom.append(&typing);
        bottom.append(&reply_bar);
        bottom.append(&picked_bar);
        bottom.append(&composer);
        let composer_clamp = adw::Clamp::builder().maximum_size(860).child(&bottom).build();

        let root = adw::ToolbarView::new();
        root.add_top_bar(&header);
        root.add_top_bar(&request);
        root.add_top_bar(&warning);
        root.add_top_bar(&left);
        let over = gtk::Overlay::builder().child(&scroller).build();
        let down_count = gtk::Label::builder().visible(false).valign(gtk::Align::Center).build();
        down_count.add_css_class("unread-badge");
        let down_content = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        down_content.append(&down_count);
        down_content.append(&gtk::Image::from_icon_name("go-bottom-symbolic"));
        let to_newest = gtk::Button::builder().child(&down_content).tooltip_text("Newest Messages").build();
        to_newest.add_css_class("to-newest");
        let down = gtk::Revealer::builder()
            .child(&to_newest)
            .transition_type(gtk::RevealerTransitionType::Crossfade)
            .halign(gtk::Align::End)
            .valign(gtk::Align::End)
            .margin_end(20)
            .margin_bottom(12)
            .can_target(false)
            .build();
        over.add_overlay(&down);
        // One set of buttons, moved to whichever message the pointer is on.
        let tools = gtk::Box::builder().halign(gtk::Align::End).valign(gtk::Align::Start).visible(false).build();
        tools.add_css_class("message-tools");
        let tool = |icon: &str, label: &str| {
            let button = gtk::Button::builder().icon_name(icon).tooltip_text(label).focus_on_click(false).build();
            button.add_css_class("flat");
            tools.append(&button);
            button
        };
        let tool_buttons = [
            (tool("reaction-add-symbolic", "React"), "react"),
            (tool("mail-reply-sender-symbolic", "Reply"), "reply"),
            (tool("document-save-symbolic", "Save"), "save"),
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
        root.add_bottom_bar(&composer_clamp);

        let view = Rc::new(Self {
            id: id.to_owned(),
            ui: Rc::downgrade(ui),
            root,
            title,
            subtitle,
            face,
            menu,
            call,
            video_call,
            request,
            warning,
            left,
            messages,
            blocks: RefCell::default(),
            first_row: Cell::new(0),
            scroller,
            composer,
            input,
            hint,
            send: send.clone(),
            down,
            down_count,
            missed: Cell::new(0),
            tools,
            tool_buttons,
            hovered: RefCell::default(),
            menu_at: Cell::new(None),
            new_from: RefCell::default(),
            actions: RefCell::default(),
            stick_to_bottom: Cell::new(true),
            laid_out: Cell::new((0.0, 0.0)),
            gliding: Cell::new(Glide::No),
            anchor: RefCell::default(),
            placing: Cell::new(false),
            rows: RefCell::default(),
            typing,
            reply_bar,
            reply_label,
            replying_to: RefCell::default(),
            frame,
            mic,
            recording,
            record_label,
            recorder: RefCell::default(),
            playing: RefCell::default(),
            bubbles: RefCell::default(),
            offered: RefCell::default(),
            limit: Cell::new(PAGE),
            more: Cell::new(false),
            flung: Cell::new(false),
            loading: Cell::new(false),
            older: Cell::new(false),
            motion: Cell::new((0, 0.0, 0.0)),
            momentum: Cell::new(false),
            selection: RefCell::default(),
            dragging: Cell::default(),
            videos: RefCell::default(),
            editing: RefCell::default(),
            picked: RefCell::default(),
            picked_row,
            picked_bar,
        });
        view.add_selecting();
        view.add_tools(&over);
        view.add_dropping(&dropping);
        to_newest.connect_clicked(clone!(
            #[weak]
            view,
            move |_| view.go_to_newest()
        ));
        // Back to what was being written here, before anyone's told of typing.
        if let Some(draft) = ui.drafts.borrow_mut().remove(id) {
            view.input.buffer().set_text(&draft.text);
            *view.picked.borrow_mut() = draft.picked;
            view.show_picked();
            view.set_reply(draft.reply.as_ref());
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
                view.show_send();
                let (client, id) = (ui.client.clone(), view.id.clone());
                rt::runtime().spawn(async move {
                    let _ = client.set_typing(&id, typing).await;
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
                    view.note_motion(adjustment.value());
                    let bottom = adjustment.upper() - adjustment.page_size();
                    view.stick_to_bottom.set(adjustment.value() >= bottom - 24.0);
                    // A little ahead, so they're there before the top is.
                    if view.more.get() && !view.loading.get() && adjustment.value() < adjustment.page_size() * 3.0 {
                        view.more.set(false);
                        let view = view.clone();
                        glib::idle_add_local_once(move || view.load_older());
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
                let handler = clock.connect_layout(clone!(
                    #[weak]
                    view,
                    move |_| view.keep_place()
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
                let files = types.iter().any(|kind| kind == "text/uri-list");
                let picture = types.iter().any(|kind| kind.starts_with("image/"));
                if files || picture {
                    input.stop_signal_emission_by_name("paste-clipboard");
                    glib::spawn_future_local(view.paste(clipboard, files));
                }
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
        view.show_send();
        view.mark_new(ui, conversation.unread);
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
        let recorder = self.recorder.borrow_mut().take();
        self.show_recording(false);
        recorder
    }

    fn show_recording(&self, recording: bool) {
        self.frame.set_visible(!recording);
        self.recording.set_visible(recording);
        self.show_send();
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

    /// A voice message: play/pause, where it's at, and a slider to move through it.
    fn voice_widget(self: &Rc<Self>, ui: &Rc<Ui>, attachment: &Attachment) -> gtk::Widget {
        let total = attachment.duration_ms.map(tether_core::format_duration).unwrap_or_default();
        let button = gtk::Button::builder().icon_name("media-playback-start-symbolic").tooltip_text("Play").build();
        button.add_css_class("circular");
        button.add_css_class("voice-play");
        button.set_valign(gtk::Align::Center);
        let label = gtk::Label::builder().label(&total).xalign(0.0).build();
        label.add_css_class("numeric");
        label.add_css_class("meta");
        let length = attachment.duration_ms.filter(|ms| *ms > 0).unwrap_or(1000) as f64;
        let slider = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, length, 100.0);
        slider.set_draw_value(false);
        slider.set_width_request(220);
        slider.set_tooltip_text(Some("Move Through It"));
        slider.update_property(&[gtk::accessible::Property::Label("Where it's at")]);
        let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        column.append(&slider);
        column.append(&label);
        label.set_margin_start(10);
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        line.add_css_class("card-line");
        line.set_halign(gtk::Align::Start);
        line.append(&button);
        line.append(&column);
        // Redrawn while playing: take over the new controls.
        if let Some(playing) = self.playing.borrow().as_ref().filter(|playing| playing.file_id == attachment.file_id())
        {
            *playing.button.borrow_mut() = button.clone();
            *playing.label.borrow_mut() = label.clone();
            *playing.slider.borrow_mut() = slider.clone();
            if let Some(total) = playing.player.duration() {
                slider.set_range(0.0, total.as_millis().max(1) as f64);
            }
            slider.set_value(playing.player.position().as_millis() as f64);
            if !playing.paused.get() {
                button.set_icon_name("media-playback-pause-symbolic");
            }
        }
        button.connect_clicked(clone!(
            #[weak(rename_to = view)]
            self,
            #[weak]
            ui,
            #[weak]
            label,
            #[weak]
            slider,
            #[strong]
            attachment,
            move |button| {
                let current = view.playing.borrow().clone();
                if let Some(playing) = current.filter(|playing| playing.file_id == attachment.file_id()) {
                    if playing.paused.replace(!playing.paused.get()) {
                        playing.player.play();
                        button.set_icon_name("media-playback-pause-symbolic");
                    } else {
                        playing.player.pause();
                        button.set_icon_name("media-playback-start-symbolic");
                    }
                    return;
                }
                // From where the slider is, unless that's the very end.
                let from = Duration::from_millis(slider.value() as u64);
                let from = (slider.value() < slider.adjustment().upper() - 500.0).then_some(from);
                view.start_playing(&ui, &attachment, button, &label, &slider, from);
            }
        ));
        slider.connect_change_value(clone!(
            #[weak(rename_to = view)]
            self,
            #[weak]
            ui,
            #[weak]
            button,
            #[weak]
            label,
            #[strong]
            attachment,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |slider, _, value| {
                let to = Duration::from_millis(value.clamp(0.0, slider.adjustment().upper()) as u64);
                let current = view.playing.borrow().clone();
                match current.filter(|playing| playing.file_id == attachment.file_id()) {
                    Some(playing) => {
                        playing.moved_at.set(Some(std::time::Instant::now()));
                        if playing.player.duration().is_some() {
                            playing.player.seek(to);
                        } else {
                            playing.pending.set(Some(to));
                        }
                    }
                    // Moving it plays from there.
                    None => view.start_playing(&ui, &attachment, &button, &label, slider, Some(to)),
                }
                glib::Propagation::Proceed
            }
        ));
        line.upcast()
    }

    /// Fetch a voice message and play it, from `from` if given.
    fn start_playing(
        self: &Rc<Self>,
        ui: &Rc<Ui>,
        attachment: &Attachment,
        button: &gtk::Button,
        label: &gtk::Label,
        slider: &gtk::Scale,
        from: Option<Duration>,
    ) {
        self.stop_playing();
        let (attachment, button, label, slider) = (attachment.clone(), button.clone(), label.clone(), slider.clone());
        let total = attachment.duration_ms.map(tether_core::format_duration).unwrap_or_default();
        glib::spawn_future_local(clone!(
            #[weak(rename_to = view)]
            self,
            #[weak]
            ui,
            async move {
                let Some(bytes) = fetch(&ui, &attachment).await else { return };
                // Someone else started meanwhile.
                if view.playing.borrow().is_some() {
                    return;
                }
                let ended = Rc::downgrade(&view);
                let player = match media::Player::new(bytes, move |_| {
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
                    file_id: attachment.file_id(),
                    player,
                    paused: Cell::new(false),
                    button: RefCell::new(button),
                    label: RefCell::new(label),
                    slider: RefCell::new(slider),
                    total,
                    pending: Cell::new(from),
                    moved_at: Cell::new(from.map(|_| std::time::Instant::now())),
                });
                *view.playing.borrow_mut() = Some(playing.clone());
                let weak = Rc::downgrade(&playing);
                glib::timeout_add_local(Duration::from_millis(100), move || {
                    let Some(playing) = weak.upgrade() else { return glib::ControlFlow::Break };
                    let length = playing.player.duration();
                    if let Some(length) = length {
                        if let Some(to) = playing.pending.take() {
                            playing.player.seek(to.min(length));
                        }
                        let slider = playing.slider.borrow();
                        if (slider.adjustment().upper() - length.as_millis() as f64).abs() > 1.0 {
                            slider.set_range(0.0, length.as_millis().max(1) as f64);
                        }
                    }
                    let position = playing.player.position();
                    let just_moved = playing.moved_at.get().is_some_and(|at| at.elapsed() < Duration::from_millis(600));
                    if !just_moved && playing.pending.get().is_none() {
                        playing.slider.borrow().set_value(position.as_millis() as f64);
                    }
                    let at = tether_core::format_duration(position.as_millis() as u64);
                    let total = match length {
                        Some(total) if playing.total.is_empty() => {
                            tether_core::format_duration(total.as_millis() as u64)
                        }
                        _ => playing.total.clone(),
                    };
                    playing.label.borrow().set_label(&format!("{at} / {total}"));
                    glib::ControlFlow::Continue
                });
            }
        ));
    }

    /// Stop the voice message that's playing, if any.
    fn stop_playing(&self) {
        if let Some(playing) = self.playing.borrow_mut().take() {
            playing.button.borrow().set_icon_name("media-playback-start-symbolic");
            playing.label.borrow().set_label(&playing.total);
            playing.slider.borrow().set_value(0.0);
            // It may be the player saying it's done: don't drop it from inside that.
            glib::idle_add_local_once(move || drop(playing));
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
                    "<span fgalpha=\"65%\">Replying to</span> {}\n<span fgalpha=\"65%\">{}</span>",
                    glib::markup_escape_text(&who),
                    glib::markup_escape_text(&message.body.preview())
                ));
                *self.replying_to.borrow_mut() = Some(message.clone());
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
        self.title.label().to_string()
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
        self.title.set_label(&conversation.title);
        self.face.set_text(Some(&conversation.title));
        self.face.set_custom_image(self.ui.upgrade().and_then(|ui| ui.picture_of(&conversation)).as_ref());
        self.hint.set_label(&match conversation.state {
            ConversationState::Active => format!("Message {}", conversation.title),
            ConversationState::Request => "Accept to reply".to_owned(),
            ConversationState::Left => "You can't write here any more".to_owned(),
        });
        let subtitle = match conversation.kind {
            // Who's there, while they fit; the rest are in the details.
            ConversationKind::Group if (1..=3).contains(&conversation.members.len()) => {
                let names: Vec<&str> = conversation.members.iter().map(|member| member.username.as_str()).collect();
                format!("{} and you", names.join(", "))
            }
            ConversationKind::Group => format!("{} people", conversation.members.len() + 1),
            _ if conversation.members.iter().all(|member| member.verified) && !conversation.members.is_empty() => {
                "Safety number verified".into()
            }
            _ => String::new(),
        };
        let subtitle = match (conversation.muted, subtitle.is_empty()) {
            (true, true) => muted_note(&conversation),
            (true, false) => format!("{subtitle} · {}", muted_note(&conversation).to_lowercase()),
            _ => subtitle,
        };
        self.subtitle.set_label(&subtitle);
        self.subtitle.set_visible(!subtitle.is_empty());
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

    /// Stay at the newest message or, when the person scrolled up, keep what
    /// they're looking at where it is.
    fn keep_place(self: &Rc<Self>) {
        if !self.scroller.is_mapped() {
            return;
        }
        // Laid out now, older ones and all.
        self.loading.set(false);
        let adjustment = self.scroller.vadjustment();
        let bottom = (adjustment.upper() - adjustment.page_size()).max(0.0);
        // Once what's on screen is drawn, a few screens more above it, so
        // scrolling up has somewhere to go.
        if self.more.get() && adjustment.page_size() > 0.0 && adjustment.upper() < adjustment.page_size() * 4.0 {
            self.more.set(false);
            let view = Rc::downgrade(self);
            glib::idle_add_local_once(move || {
                if let Some(view) = view.upgrade() {
                    view.load_older();
                }
            });
        }
        if self.stick_to_bottom.get() {
            self.anchor.take();
            let left = bottom - adjustment.value();
            if self.gliding.get() == Glide::Wanted {
                let glide =
                    left > 2.0 && left <= adjustment.page_size() && self.scroller.settings().is_gtk_enable_animations();
                self.gliding.set(if glide { Glide::Running } else { Glide::No });
                if glide {
                    self.glide();
                }
            }
            if self.gliding.get() == Glide::No && left.abs() >= 0.5 {
                self.place(bottom);
            }
            return;
        }
        self.gliding.set(Glide::No);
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
        let viewport = self.scroller.child().and_downcast::<gtk::Viewport>();
        if let Some(viewport) = &viewport {
            viewport.set_scroll_to_focus(false);
        }
        if !replacement.is_some_and(|widget| widget.child_focus(gtk::DirectionType::TabForward)) {
            self.input.grab_focus();
        }
        self.take_out(row);
        if let Some(viewport) = &viewport {
            viewport.set_scroll_to_focus(true);
        }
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
                    let viewport = self.scroller.child().and_downcast::<gtk::Viewport>();
                    if let Some(viewport) = &viewport {
                        viewport.set_scroll_to_focus(false);
                    }
                    while let Some(next) = above.next_sibling() {
                        block.remove(&next);
                        rest.append(&next);
                    }
                    if let Some(viewport) = &viewport {
                        viewport.set_scroll_to_focus(true);
                    }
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

    /// Scroll there, without it counting as the person's doing.
    fn place(&self, value: f64) {
        let adjustment = self.scroller.vadjustment();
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

    /// Ease down to the newest message, unless the person scrolls up.
    fn glide(self: &Rc<Self>) {
        let view = Rc::downgrade(self);
        self.scroller.add_tick_callback(move |scroller, _| {
            let Some(view) = view.upgrade() else { return glib::ControlFlow::Break };
            if view.gliding.get() != Glide::Running {
                return glib::ControlFlow::Break;
            }
            let adjustment = scroller.vadjustment();
            let left = adjustment.upper() - adjustment.page_size() - adjustment.value();
            if !view.stick_to_bottom.get() || left < 2.0 {
                view.gliding.set(Glide::No);
                if view.stick_to_bottom.get() {
                    view.place(adjustment.value() + left);
                }
                return glib::ControlFlow::Break;
            }
            view.place(adjustment.value() + left * 0.25);
            glib::ControlFlow::Continue
        });
    }

    pub fn reload(self: &Rc<Self>) {
        let Some(ui) = self.ui.upgrade() else { return };
        let messages = match ui.client.messages(&self.id, None, self.limit.get()) {
            Ok(messages) => messages,
            Err(error) => return ui.toast(&error.to_string()),
        };
        self.more.set(messages.len() as u32 >= self.limit.get());
        let group = self.conversation().is_some_and(|conversation| conversation.kind == ConversationKind::Group);
        let first = self.rows.borrow().is_empty();
        let last = self.rows.borrow().last().map(|row| row.shown.message.id.clone());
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
        }
        let mut rows = Vec::with_capacity(messages.len());
        let mut above: Option<gtk::Widget> = None;
        let mut slow = false;
        // "Seen" goes under your newest message only.
        let newest_mine = messages.iter().rposition(|message| message.outgoing);
        let mut previous: Option<&Message> = None;
        let parts = parts(&messages);
        for (index, message) in messages.iter().enumerate() {
            slow |= message.status == MessageStatus::Sending && !sending_slowly(message);
            let mut shown = shown(&ui, message, previous, newest_mine == Some(index), group, parts[index].clone());
            shown.new = self.new_from.borrow().as_ref() == Some(&message.id);
            let row = match old.remove(&message.id) {
                Some(row) if row.shown == shown => row,
                before => {
                    let noted = before.as_ref().is_some_and(|row| row.shown.notes.is_empty());
                    let (widget, label) = self.message_widget(&ui, &shown, noted);
                    if before.is_none() && !first && !self.older.get() {
                        widget.add_css_class("arriving");
                    }
                    self.place_row(&widget, above.as_ref());
                    if let Some(before) = before {
                        self.remove_row(&before.widget, Some(&widget));
                    }
                    Row { shown, widget, label, received_at: message.received_at }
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
        }
        if !first && !self.stick_to_bottom.get() && last.is_some() {
            let known = rows.iter().rposition(|row| Some(&row.shown.message.id) == last.as_ref());
            let came = rows.iter().skip(known.map_or(rows.len(), |at| at + 1));
            let came = came.filter(|row| {
                !row.shown.message.outgoing && !matches!(row.shown.message.body, MessageBody::Notice { .. })
            });
            self.missed.set(self.missed.get() + came.count() as u32);
            self.show_down();
        }
        if !first && self.gliding.get() == Glide::No && rows.last().map(|row| &row.shown.message.id) != last.as_ref() {
            self.gliding.set(Glide::Wanted);
        }
        *self.rows.borrow_mut() = rows;
        let gone = self.editing.borrow().as_ref().is_some_and(|editing| {
            !self.rows.borrow().iter().any(|row| row.shown.message.id == editing.id && editable(&row.shown.message))
        });
        if gone {
            self.end_edit(false);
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
        let (oldest, shown_already, mine_shown) = {
            let rows = self.rows.borrow();
            let Some(oldest) = rows.first().map(|row| row.received_at) else { return };
            let shown_already: HashSet<String> = rows
                .iter()
                .take_while(|row| row.received_at == oldest)
                .map(|row| row.shown.message.id.clone())
                .collect();
            (oldest, shown_already, rows.iter().any(|row| row.shown.message.outgoing))
        };
        let asked = OLDER + shown_already.len() as u32;
        let mut older = match ui.client.messages(&self.id, Some(oldest.saturating_add(1)), asked) {
            Ok(messages) => messages,
            Err(error) => return ui.toast(&error.to_string()),
        };
        self.more.set(older.len() as u32 >= asked);
        older.retain(|message| !shown_already.contains(&message.id));
        if older.is_empty() {
            return;
        }
        let group = self.conversation().is_some_and(|conversation| conversation.kind == ConversationKind::Group);
        // "Seen" goes under your newest message only.
        let newest_mine = if mine_shown { None } else { older.iter().rposition(|message| message.outgoing) };
        let mut rows = Vec::with_capacity(older.len() + self.rows.borrow().len());
        // In a block of their own, on top.
        let block = self.new_block(0);
        let mut previous: Option<&Message> = None;
        let parts = parts(&older);
        for (index, message) in older.iter().enumerate() {
            let mut shown = shown(&ui, message, previous, newest_mine == Some(index), group, parts[index].clone());
            shown.new = self.new_from.borrow().as_ref() == Some(&message.id);
            let (widget, label) = self.message_widget(&ui, &shown, false);
            block.append(&widget);
            rows.push(Row { shown, widget, label, received_at: message.received_at });
            previous = Some(message);
        }
        // What was first may now carry on from the one before it.
        let joined = self.rows.borrow().first().and_then(|first| {
            let previous = older.last()?;
            let joins = first.shown.heading && continues(previous, &first.shown.message);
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
                seen: first.shown.seen.clone(),
            })
        });
        if let Some(shown) = joined {
            let (widget, label) = self.message_widget(&ui, &shown, false);
            let old = {
                let mut current = self.rows.borrow_mut();
                let first = &mut current[0];
                self.place_row(&widget, Some(&first.widget));
                let old = std::mem::replace(&mut first.widget, widget.clone());
                first.shown = shown;
                first.label = label;
                old
            };
            self.remove_row(&old, Some(&widget));
        }
        rows.append(&mut self.rows.borrow_mut());
        self.limit.set(rows.len() as u32);
        *self.rows.borrow_mut() = rows;
        // Not more until these have their places.
        self.loading.set(true);
        // Going up: on it goes, from where it was, over the new ones.
        if let Some(speed) = fling.filter(|speed| *speed < 0.0) {
            self.keep_flinging(speed);
        }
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
                    gdk::Key::a if control && buffer.char_count() == 0 => view.select_all(),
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

    /// Everything, back to the first message.
    fn select_all(self: &Rc<Self>) {
        if self.more.get() {
            self.limit.set(u32::MAX / 2);
            self.older.set(true);
            self.reload();
            self.older.set(false);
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
                    (start, end)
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
    /// when a new run of messages starts, then the message itself.
    fn message_widget(
        self: &Rc<Self>,
        ui: &Rc<Ui>,
        shown: &Shown,
        // The line under it is new, so it fades in.
        noted: bool,
    ) -> (gtk::Widget, Option<gtk::Label>) {
        let Shown { message, part, time, day, new, heading, notes, picture, seen } = shown;
        if *part == Part::Follows {
            // Shown with the first of its album.
            return (gtk::Box::new(gtk::Orientation::Vertical, 0).upcast(), None);
        }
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
            let row = gtk::Box::new(gtk::Orientation::Vertical, 0);
            add_dividers(&row, day.as_deref(), *new);
            row.append(&label);
            return (row.upcast(), None);
        }
        let row = gtk::Box::new(gtk::Orientation::Vertical, 0);
        add_dividers(&row, day.as_deref(), *new);

        // The message itself: the part that's highlighted, focused and right-clicked.
        // The first of a run from one person starts with their picture, name and time.
        let bubble = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        bubble.add_css_class("message");
        if *heading {
            bubble.set_margin_top(if day.is_some() || *new { 2 } else { 14 });
        }
        let name = if message.sender_username.is_empty() { "You" } else { &message.sender_username };
        if *heading {
            let avatar = pictures::avatar(AVATAR, name, picture.as_ref());
            avatar.set_valign(gtk::Align::Start);
            avatar.set_margin_top(2);
            bubble.append(&avatar);
        } else {
            // When it was sent, where the pointer is.
            let time = gtk::Label::builder().label(short_time(message.sent_at)).width_request(AVATAR).build();
            time.set_valign(gtk::Align::Start);
            time.add_css_class("gutter-time");
            time.set_tooltip_text(Some(&full_time(message.sent_at)));
            bubble.append(&time);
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
            time.set_tooltip_text(Some(&full_time(message.sent_at)));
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
        let mut words = None;
        match &message.body {
            MessageBody::Text { text, link, .. } => {
                let label = text_label(text);
                if let Some(markup) = formatted(text) {
                    label.set_markup(&markup);
                }
                label.add_css_class("message-text");
                label.set_cursor_from_name(Some("text"));
                content.append(&label);
                if let Some(editing) = self.editing.borrow().as_ref().filter(|editing| editing.id == message.id) {
                    let focused = editing.editor.has_focus();
                    editing.frame.unparent();
                    content.append(&editing.frame);
                    label.set_visible(false);
                    if focused {
                        editing.editor.grab_focus();
                    }
                }
                words = Some(label);
                if let Some(link) = link {
                    content.append(&self.link_card(ui, &message.id, link));
                }
            }
            MessageBody::Attachment(attachment) if attachment.voice => {
                content.append(&self.voice_widget(ui, attachment))
            }
            MessageBody::Attachment(_) if let Part::Leads(members) = part => {
                content.append(&self.album_widget(ui, members));
            }
            MessageBody::Attachment(attachment) => {
                content.append(&self.attachment_widget(ui, &message.id, attachment));
            }
            MessageBody::Call { call_id, video, ended } => {
                let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                line.add_css_class("card-line");
                line.set_halign(gtk::Align::Start);
                let icon = if *ended {
                    "call-stop-symbolic"
                } else if *video {
                    "camera-web-symbolic"
                } else {
                    "call-start-symbolic"
                };
                line.append(&gtk::Image::from_icon_name(icon));
                let label = text_label(match (video, ended) {
                    (true, true) => "Video call ended",
                    (true, false) => "Video call",
                    (false, true) => "Call ended",
                    (false, false) => "Call",
                });
                label.set_hexpand(false);
                line.append(&label);
                if *ended {
                    line.add_css_class("dim-label");
                } else {
                    let join = gtk::Button::builder().label("Join").valign(gtk::Align::Center).build();
                    join.add_css_class("suggested-action");
                    join.add_css_class("small");
                    let (conversation_id, call_id) = (self.id.clone(), call_id.clone());
                    join.connect_clicked(clone!(
                        #[weak]
                        ui,
                        move |_| ui.calls.join(&conversation_id, &call_id)
                    ));
                    line.append(&join);
                }
                content.append(&line);
            }
            MessageBody::Deleted => {
                let label = text_label("Message deleted");
                label.add_css_class("dim-label");
                content.append(&label);
            }
            MessageBody::Notice { .. } => unreachable!(),
        }
        if !notes.is_empty() || !seen.is_empty() {
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            if !notes.is_empty() {
                let meta = gtk::Label::builder().label(notes).xalign(0.0).build();
                meta.add_css_class("meta");
                if noted {
                    meta.add_css_class("appearing");
                }
                if message.status == MessageStatus::Failed {
                    meta.add_css_class("error");
                }
                line.append(&meta);
            }
            // Who's seen it, as little pictures; their names on hover.
            if !seen.is_empty() {
                let faces = gtk::Box::new(gtk::Orientation::Horizontal, 2);
                faces.add_css_class("seen");
                faces.set_margin_top(2);
                for (name, picture) in seen.iter().take(SEEN_SHOWN) {
                    faces.append(&pictures::avatar(SEEN_SIZE, name, picture.as_ref()));
                }
                if seen.len() > SEEN_SHOWN {
                    let more = gtk::Label::new(Some(&format!("+{}", seen.len() - SEEN_SHOWN)));
                    more.add_css_class("meta");
                    faces.append(&more);
                }
                let names: Vec<&str> = seen.iter().map(|(name, _)| name.as_str()).collect();
                faces.set_tooltip_text(Some(&format!("Seen by {}", names.join(", "))));
                line.append(&faces);
            }
            content.append(&line);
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
        self.add_message_menu(&bubble, message, unsent(message, part));
        row.append(&bubble);
        self.bubbles.borrow_mut().insert(message.id.clone(), bubble);
        (row.upcast(), words)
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

    /// A picture, fetched and shown at most 320 pixels either way.
    fn picture_widget(&self, ui: &Rc<Ui>, attachment: &Attachment) -> gtk::Widget {
        let picture = gtk::Picture::builder()
            .content_fit(gtk::ContentFit::Contain)
            .can_shrink(true)
            .halign(gtk::Align::Start)
            .width_request(160)
            .height_request(120)
            .build();
        // A click shows it on the whole screen, sharp.
        picture.set_cursor_from_name(Some("zoom-in"));
        picture.add_css_class("photo");
        picture.set_overflow(gtk::Overflow::Hidden);
        let click = gtk::GestureClick::new();
        let shown = attachment.clone();
        click.connect_released(clone!(
            #[weak]
            ui,
            #[weak]
            picture,
            move |_, _, _, _| {
                let attachment = shown.clone();
                let save = clone!(
                    #[weak]
                    ui,
                    #[strong]
                    attachment,
                    move || drop(glib::spawn_future_local(save_attachment(ui.clone(), attachment.clone())))
                );
                let parent = Some(ui.window.clone().upcast::<gtk::Window>());
                let large = media::show_large(parent, picture.paintable().as_ref(), Some(Box::new(save)));
                glib::spawn_future_local(clone!(
                    #[weak]
                    ui,
                    async move {
                        let Some(bytes) = fetch(&ui, &attachment).await else { return };
                        if let Ok(Ok(texture)) = gio::spawn_blocking(move || pictures::large(&bytes)).await {
                            large.set_paintable(Some(&texture));
                        }
                    }
                ));
            }
        ));
        picture.add_controller(click);
        let tall =
            adw::Clamp::builder().orientation(gtk::Orientation::Vertical).maximum_size(320).child(&picture).build();
        if let Some(texture) = ui.thumbnails.get(&attachment.file_id()) {
            picture.set_size_request(-1, -1);
            picture.set_paintable(Some(&texture));
        } else {
            // Room for it until it's here, so nothing moves when it comes.
            if let Some((width, height)) = ui.client.media_size(attachment) {
                picture.set_size_request(-1, -1);
                picture.set_paintable(Some(&gdk::Paintable::new_empty(width as i32, height as i32)));
            }
            let attachment = attachment.clone();
            glib::spawn_future_local(clone!(
                #[weak]
                ui,
                #[weak]
                picture,
                async move {
                    let Some(bytes) = fetch(&ui, &attachment).await else { return };
                    // Large ones take a while: not on the thread that draws.
                    let decoded = gio::spawn_blocking(move || pictures::thumbnail(&bytes)).await;
                    if let Ok(Ok(texture)) = decoded {
                        remember(&ui, &attachment, &texture);
                        picture.set_size_request(-1, -1);
                        picture.set_paintable(Some(&texture));
                    }
                }
            ));
        }
        adw::Clamp::builder()
            .maximum_size(320)
            .tightening_threshold(320)
            .halign(gtk::Align::Start)
            .child(&tall)
            .build()
            .upcast()
    }

    /// Pictures, videos and files sent together: the pictures and videos to
    /// swipe through, the files under them, and one button to save them all.
    fn album_widget(self: &Rc<Self>, ui: &Rc<Ui>, members: &[Message]) -> gtk::Widget {
        let attachments: Vec<(&str, &Attachment)> = members
            .iter()
            .filter_map(|member| match &member.body {
                MessageBody::Attachment(attachment) => Some((member.id.as_str(), attachment)),
                _ => None,
            })
            .collect();
        let column = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let shown_in_grid = |attachment: &Attachment| {
            let mime = mime_of(attachment);
            (mime.starts_with("image/") && attachment.size <= INLINE_LIMIT) || mime.starts_with("video/")
        };
        let media: Vec<_> = attachments.iter().filter(|(_, attachment)| shown_in_grid(attachment)).collect();
        // One at a time, side by side: swipe, drag or use the arrows to see the next.
        let carousel = gtk::Box::new(gtk::Orientation::Vertical, 4);
        carousel.set_halign(gtk::Align::Start);
        let pages = adw::Carousel::builder()
            .allow_mouse_drag(true)
            // The wheel scrolls the chat.
            .allow_scroll_wheel(false)
            .spacing(8)
            .build();
        pages.add_css_class("album");
        // Every page is as big as the biggest picture needs, so each shows
        // whole and nothing moves while swiping.
        let holders: Rc<RefCell<Vec<(adw::Clamp, adw::Clamp)>>> = Rc::default();
        let shown: Vec<Attachment> = media.iter().map(|(_, attachment)| (*attachment).clone()).collect();
        let fit: Rc<dyn Fn()> = Rc::new(clone!(
            #[weak]
            ui,
            #[strong]
            holders,
            move || {
                let (width, height) = album_page(shown.iter().map(|attachment| ui.client.media_size(attachment)));
                for (wide, tall) in holders.borrow().iter() {
                    for (clamp, size) in [(wide, width), (tall, height)] {
                        clamp.set_maximum_size(size);
                        clamp.set_tightening_threshold(size);
                    }
                    wide.set_size_request(width, height);
                }
            }
        ));
        for (id, attachment) in &media {
            let cell = if mime_of(attachment).starts_with("video/") {
                self.video_widget(ui, id, attachment)
            } else {
                self.picture_cell(ui, attachment, fit.clone())
            };
            let tall = adw::Clamp::builder().orientation(gtk::Orientation::Vertical).child(&cell).build();
            let wide = adw::Clamp::builder().child(&tall).build();
            pages.append(&wide);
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
                .margin_start(6)
                .margin_end(6)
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
        let previous = arrow("go-previous-symbolic", "Previous", gtk::Align::Start, -1);
        let next = arrow("go-next-symbolic", "Next", gtk::Align::End, 1);
        let count = gtk::Label::builder().xalign(0.0).build();
        count.add_css_class("meta");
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
                previous.set_visible(at > 0);
                next.set_visible(at + 1 < total);
                count.set_label(&format!("· {} of {total}", at + 1));
            }
        );
        follow();
        pages.connect_position_notify(move |_| follow());
        carousel.append(&overlay);
        if media.len() > 1 {
            let dots = adw::CarouselIndicatorDots::builder().carousel(&pages).halign(gtk::Align::Center).build();
            carousel.append(&dots);
        }
        if !media.is_empty() {
            column.append(&carousel);
        }
        for (id, attachment) in attachments.iter().filter(|(_, attachment)| !shown_in_grid(attachment)) {
            let file = self.attachment_widget(ui, id, &Attachment { caption: None, ..(*attachment).clone() });
            column.append(&file);
        }
        // A caption goes on one of them (the last, from Tether).
        for caption in attachments.iter().filter_map(|(_, attachment)| attachment.caption.as_deref()) {
            column.append(&gtk::Label::builder().label(caption).wrap(true).xalign(0.0).build());
        }
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let summary = gtk::Label::builder().label(album_summary(&attachments)).xalign(0.0).build();
        summary.add_css_class("meta");
        line.append(&summary);
        if media.len() > 1 {
            line.append(&count);
        }
        let save = gtk::Button::builder().icon_name("document-save-symbolic").tooltip_text("Save All").build();
        save.add_css_class("flat");
        save.add_css_class("circular");
        save.update_property(&[gtk::accessible::Property::Label("Save All")]);
        let all: Vec<Attachment> = attachments.iter().map(|(_, attachment)| (*attachment).clone()).collect();
        save.connect_clicked(clone!(
            #[weak]
            ui,
            move |_| drop(glib::spawn_future_local(save_all(ui, all.clone())))
        ));
        line.append(&save);
        column.append(&line);
        column.upcast()
    }

    /// One picture of an album; a click shows it large. `sized` is called
    /// when it's here and its size is known.
    fn picture_cell(&self, ui: &Rc<Ui>, attachment: &Attachment, sized: Rc<dyn Fn()>) -> gtk::Widget {
        let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Contain).can_shrink(true).build();
        picture.set_cursor_from_name(Some("zoom-in"));
        picture.add_css_class("photo");
        picture.set_overflow(gtk::Overflow::Hidden);
        let click = gtk::GestureClick::new();
        let shown = attachment.clone();
        click.connect_released(clone!(
            #[weak]
            ui,
            #[weak]
            picture,
            move |_, _, _, _| {
                let attachment = shown.clone();
                let save = clone!(
                    #[weak]
                    ui,
                    #[strong]
                    attachment,
                    move || drop(glib::spawn_future_local(save_attachment(ui.clone(), attachment.clone())))
                );
                let parent = Some(ui.window.clone().upcast::<gtk::Window>());
                let large = media::show_large(parent, picture.paintable().as_ref(), Some(Box::new(save)));
                glib::spawn_future_local(clone!(
                    #[weak]
                    ui,
                    async move {
                        let Some(bytes) = fetch(&ui, &attachment).await else { return };
                        if let Ok(Ok(texture)) = gio::spawn_blocking(move || pictures::large(&bytes)).await {
                            large.set_paintable(Some(&texture));
                        }
                    }
                ));
            }
        ));
        picture.add_controller(click);
        if let Some(texture) = ui.thumbnails.get(&attachment.file_id()) {
            picture.set_paintable(Some(&texture));
        } else {
            let attachment = attachment.clone();
            glib::spawn_future_local(clone!(
                #[weak]
                ui,
                #[weak]
                picture,
                async move {
                    let Some(bytes) = fetch(&ui, &attachment).await else { return };
                    let decoded = gio::spawn_blocking(move || pictures::thumbnail(&bytes)).await;
                    if let Ok(Ok(texture)) = decoded {
                        remember(&ui, &attachment, &texture);
                        picture.set_paintable(Some(&texture));
                        sized();
                    }
                }
            ));
        }
        picture.upcast()
    }

    /// A video that plays in the conversation. It's the same one when its
    /// message is drawn again.
    fn video_widget(&self, ui: &Rc<Ui>, message_id: &str, attachment: &Attachment) -> gtk::Widget {
        if let Some(video) = self.videos.borrow().get(message_id) {
            if let Some(parent) = video.root.parent().and_downcast::<gtk::Box>() {
                parent.remove(&video.root);
            }
            return video.root.clone().upcast();
        }
        let (weak, wanted) = (Rc::downgrade(ui), attachment.clone());
        let load = move |video: Rc<Video>| {
            let Some(ui) = weak.upgrade() else { return };
            let wanted = wanted.clone();
            glib::spawn_future_local(async move {
                match fetch(&ui, &wanted).await {
                    Some(bytes) => video.play(bytes),
                    None => video.reset(),
                }
            });
        };
        let weak = Rc::downgrade(ui);
        let video = Video::new(load, move |error| {
            if let Some(ui) = weak.upgrade() {
                ui.toast(&format!("Couldn't play it: {error}"));
            }
        });
        if let Some((width, height)) = ui.client.media_size(attachment) {
            video.reserve(width as i32, height as i32);
        }
        if let Some(texture) = ui.thumbnails.get(&attachment.file_id()) {
            video.show(&texture);
        } else if attachment.size <= INLINE_LIMIT {
            let attachment = attachment.clone();
            glib::spawn_future_local(clone!(
                #[weak]
                ui,
                #[weak]
                video,
                async move {
                    let Some(bytes) = fetch(&ui, &attachment).await else { return };
                    let weak = Rc::downgrade(&ui);
                    video.show_first_frame(bytes, move |texture| {
                        if let Some(ui) = weak.upgrade() {
                            remember(&ui, &attachment, texture);
                        }
                    });
                }
            ));
        }
        let root = video.root.clone();
        self.videos.borrow_mut().insert(message_id.to_owned(), video);
        root.upcast()
    }

    /// What a link leads to: the sender's device looked, this one doesn't.
    fn link_card(self: &Rc<Self>, ui: &Rc<Ui>, message_id: &str, link: &LinkPreview) -> gtk::Widget {
        let card = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(4)
            .halign(gtk::Align::Start)
            .margin_top(4)
            .margin_bottom(4)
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
        if let Some(media) = link.media.as_ref().filter(|media| media.size <= INLINE_LIMIT) {
            card.append(&if media.mime.starts_with("video/") {
                self.video_widget(ui, message_id, media)
            } else {
                self.picture_widget(ui, media)
            });
        }
        card.upcast()
    }

    fn attachment_widget(self: &Rc<Self>, ui: &Rc<Ui>, message_id: &str, attachment: &Attachment) -> gtk::Widget {
        let column = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let mime = mime_of(attachment);
        let image = mime.starts_with("image/");
        if image && attachment.size <= INLINE_LIMIT {
            column.append(&self.picture_widget(ui, attachment));
        } else if mime.starts_with("video/") {
            column.append(&self.video_widget(ui, message_id, attachment));
        } else if mime.starts_with("audio/") {
            column.append(&self.voice_widget(ui, attachment));
        }
        // A picture or video speaks for itself; saving is on its buttons.
        let shown = (image && attachment.size <= INLINE_LIMIT) || mime.starts_with("video/");
        if !shown {
            column.append(&file_card(ui, attachment));
        }
        if let Some(caption) = &attachment.caption {
            column.append(&gtk::Label::builder().label(caption).wrap(true).xalign(0.0).build());
        }
        column.upcast()
    }

    /// The microphone in an empty box, Send once there's something to send.
    fn show_send(&self) {
        let written = self.input.buffer().char_count() > 0;
        let recording = self.recorder.borrow().is_some();
        let ready = written || recording || !self.picked.borrow().is_empty();
        self.send.set_visible(ready);
        self.mic.set_visible(!ready);
        self.hint.set_visible(!written);
    }

    /// Leaving this conversation: keep what was being written for next time.
    pub fn stash(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let buffer = self.input.buffer();
        let (start, end) = buffer.bounds();
        let text = buffer.text(&start, &end, false).to_string();
        let draft = Draft { text, reply: self.replying_to.take(), picked: self.picked.take() };
        if !draft.text.is_empty() {
            // Nobody's typing here any more.
            let (client, id) = (ui.client.clone(), self.id.clone());
            rt::runtime().spawn(async move {
                let _ = client.set_typing(&id, false).await;
            });
        }
        if !draft.text.trim().is_empty() || !draft.picked.is_empty() {
            ui.drafts.borrow_mut().insert(self.id.clone(), draft);
        }
    }

    /// Remember where what's new starts: `unread` messages from others back.
    fn mark_new(&self, ui: &Rc<Ui>, unread: u32) {
        if unread == 0 || unread >= PAGE {
            return;
        }
        let Ok(messages) = ui.client.messages(&self.id, None, PAGE) else { return };
        let theirs = messages
            .iter()
            .rev()
            .filter(|message| !message.outgoing && !matches!(message.body, MessageBody::Notice { .. }));
        *self.new_from.borrow_mut() = theirs.take(unread as usize).last().map(|message| message.id.clone());
    }

    /// Offer the way down once the newest message is well out of sight.
    fn show_down(&self) {
        let adjustment = self.scroller.vadjustment();
        let away = adjustment.upper() - adjustment.page_size() - adjustment.value();
        if self.stick_to_bottom.get() {
            self.missed.set(0);
        }
        let missed = self.missed.get();
        let show = !self.stick_to_bottom.get() && (away > adjustment.page_size() / 2.0 || missed > 0);
        self.down_count.set_label(&missed.min(99).to_string());
        self.down_count.set_visible(missed > 0);
        self.down.set_reveal_child(show);
        self.down.set_can_target(show);
    }

    fn go_to_newest(&self) {
        self.momentum.set(false);
        self.stick_to_bottom.set(true);
        self.gliding.set(Glide::Wanted);
        self.scroller.queue_allocate();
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
                    view.hover(x, y);
                }
            }
        ));
        motion.connect_leave(clone!(
            #[weak(rename_to = view)]
            self,
            move |_| view.hide_tools()
        ));
        over.add_controller(motion);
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

    fn hide_tools(&self) {
        if self.hovered.take().is_some() {
            self.tools.set_visible(false);
        }
    }

    /// Put the buttons on the message at that height in the view.
    fn hover(&self, x: f64, y: f64) {
        if self.dragging.get().is_some() {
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
        for (button, action) in &self.tool_buttons {
            button.set_visible(offered.iter().any(|name| name == action));
        }
        let right = f64::from(self.scroller.width()) - f64::from(bounds.x() + bounds.width());
        self.tools.set_margin_end(right.max(0.0) as i32 + 16);
        self.tools.set_margin_top((top - 16.0).max(4.0) as i32);
        *self.hovered.borrow_mut() = Some(id);
        self.tools.set_visible(true);
    }

    fn add_dropping(self: &Rc<Self>, dropping: &adw::StatusPage) {
        let target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        target.connect_enter(clone!(
            #[weak(rename_to = view)]
            self,
            #[weak]
            dropping,
            #[upgrade_or]
            gdk::DragAction::empty(),
            move |_, _, _| {
                if !view.composer.is_sensitive() {
                    return gdk::DragAction::empty();
                }
                dropping.set_visible(true);
                gdk::DragAction::COPY
            }
        ));
        target.connect_leave(clone!(
            #[weak]
            dropping,
            move |_| dropping.set_visible(false)
        ));
        target.connect_drop(clone!(
            #[weak(rename_to = view)]
            self,
            #[weak]
            dropping,
            #[upgrade_or]
            false,
            move |_, value, _, _| {
                dropping.set_visible(false);
                let (Some(ui), Ok(files)) = (view.ui.upgrade(), value.get::<gdk::FileList>()) else { return false };
                if !view.composer.is_sensitive() {
                    return false;
                }
                let paths: Vec<_> = files.files().iter().filter_map(|file| file.path()).collect();
                glib::spawn_future_local(async move { view.add_files(&ui, paths).await });
                true
            }
        ));
        self.root.add_controller(target);
    }

    /// Who's in the conversation, and what can be done with it.
    fn show_details(self: &Rc<Self>, ui: &Rc<Ui>) {
        let Some(conversation) = self.conversation() else { return };
        let group = conversation.kind == ConversationKind::Group;
        let dialog = adw::Dialog::builder().title("Details").content_width(400).build();
        if let Some(actions) = self.actions.borrow().as_ref() {
            dialog.insert_action_group("conv", Some(actions));
        }
        let column = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .margin_top(6)
            .margin_bottom(24)
            .margin_start(18)
            .margin_end(18)
            .build();
        let face = pictures::avatar(96, &conversation.title, ui.picture_of(&conversation).as_ref());
        face.set_halign(gtk::Align::Center);
        column.append(&face);
        let name = gtk::Label::builder()
            .label(&conversation.title)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .justify(gtk::Justification::Center)
            .build();
        name.add_css_class("details-name");
        column.append(&name);
        // A row that does one of the conversation's actions, and closes this.
        let act = |title: &str, icon: &str, action: &'static str| {
            let row = adw::ButtonRow::builder().title(title).start_icon_name(icon).build();
            row.connect_activated(clone!(
                #[weak]
                dialog,
                #[weak(rename_to = view)]
                self,
                move |_| {
                    dialog.close();
                    if let Some(actions) = view.actions.borrow().as_ref() {
                        actions.activate_action(action, None);
                    }
                }
            ));
            row
        };
        let active = conversation.state == ConversationState::Active;
        if group {
            let people = adw::PreferencesGroup::builder().title("People").build();
            let me = ui.client.account();
            let row = adw::ActionRow::builder().title("You").build();
            row.add_prefix(&pictures::avatar(32, &me.username, ui.picture(&me.user_id).as_ref()));
            people.add(&row);
            for person in &conversation.members {
                let row = adw::ActionRow::builder()
                    .title(glib::markup_escape_text(&person.username))
                    .activatable(true)
                    .tooltip_text(format!("Message {}", person.username))
                    .build();
                if person.verified {
                    row.set_subtitle("Safety number verified");
                }
                row.add_prefix(&pictures::avatar(32, &person.username, ui.picture(&person.user_id).as_ref()));
                row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
                let username = person.username.clone();
                row.connect_activated(clone!(
                    #[weak]
                    dialog,
                    #[weak]
                    ui,
                    move |_| {
                        dialog.close();
                        glib::spawn_future_local(ui.start_dm(username.clone()));
                    }
                ));
                people.add(&row);
            }
            column.append(&people);
        }
        if conversation.state != ConversationState::Left {
            let sounds = adw::PreferencesGroup::new();
            let muted = adw::SwitchRow::builder().title("Mute").active(conversation.muted).build();
            let explain = |row: &adw::SwitchRow, conversation: &Conversation| {
                let note = muted_note(conversation);
                let note = if conversation.muted_until.is_some() { note } else { MUTED_MEANS.to_owned() };
                row.set_subtitle(&note);
            };
            explain(&muted, &conversation);
            muted.connect_active_notify(clone!(
                #[weak]
                ui,
                #[weak(rename_to = view)]
                self,
                move |row| {
                    mute(&ui, &view.id, if row.is_active() { ALWAYS } else { 0 });
                    if let Some(conversation) = view.conversation() {
                        explain(row, &conversation);
                    }
                }
            ));
            sounds.add(&muted);
            column.append(&sounds);
        }
        let more = adw::PreferencesGroup::new();
        if group && active {
            more.add(&act("Add People…", "contact-new-symbolic", "add-people"));
            more.add(&act("Rename…", "document-edit-symbolic", "rename"));
            more.add(&act("Change Picture…", "image-x-generic-symbolic", "picture"));
        }
        let numbers = if group { "Safety Numbers" } else { "Safety Number" };
        more.add(&act(numbers, "security-high-symbolic", "safety"));
        if !group || active {
            let end = if group {
                act("Leave Group…", "system-log-out-symbolic", "leave")
            } else {
                act("Block…", "action-unavailable-symbolic", "block")
            };
            end.add_css_class("destructive-action");
            more.add(&end);
        }
        column.append(&more);
        let scroller = gtk::ScrolledWindow::builder()
            .child(&column)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .build();
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::builder().show_title(false).build());
        toolbar.set_content(Some(&scroller));
        dialog.set_child(Some(&toolbar));
        dialog.present(Some(&ui.window));
    }

    /// Scroll to a message and flash it, as when following a reply.
    fn show_message(self: &Rc<Self>, id: &str) {
        if !self.bubbles.borrow().contains_key(id) {
            // Not drawn yet: get it, and go there once it has its place.
            while self.more.get() && self.rows.borrow().len() < JUMP && !self.bubbles.borrow().contains_key(id) {
                self.more.set(false);
                self.load_older();
            }
            if self.bubbles.borrow().contains_key(id) {
                let (view, id, laid_out) = (Rc::downgrade(self), id.to_owned(), Cell::new(false));
                self.scroller.add_tick_callback(move |_, _| {
                    // The first one comes before the layout.
                    if !laid_out.replace(true) {
                        return glib::ControlFlow::Continue;
                    }
                    if let Some(view) = view.upgrade() {
                        view.show_message(&id);
                    }
                    glib::ControlFlow::Break
                });
                return;
            }
        }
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

    fn add_message_menu(self: &Rc<Self>, bubble: &gtk::Box, message: &Message, unsent: Vec<String>) {
        let actions = gio::SimpleActionGroup::new();
        let menu = gio::Menu::new();
        let active = self.composer.is_sensitive();
        let answerable = matches!(message.body, MessageBody::Text { .. } | MessageBody::Attachment(_));
        if !unsent.is_empty() {
            for (name, label, again) in [("resend", "Try Again", true), ("discard", "Delete", false)] {
                if again && !active {
                    continue;
                }
                let action = gio::SimpleAction::new(name, None);
                let ids = unsent.clone();
                action.connect_activate(clone!(
                    #[weak(rename_to = view)]
                    self,
                    move |_, _| {
                        glib::spawn_future_local(view.handle_unsent(ids.clone(), again));
                    }
                ));
                actions.add_action(&action);
                menu.append(Some(label), Some(&format!("msg.{name}")));
            }
        }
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
                    if let Some((x, y)) = view.menu_at.get() {
                        chooser.set_pointing_to(Some(&gdk::Rectangle::new(x, y, 1, 1)));
                    }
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
            let (whole, id) = (text.clone(), message.id.clone());
            copy.connect_activate(clone!(
                #[weak(rename_to = view)]
                self,
                move |_, _| {
                    // What's selected, if this message is part of it.
                    let selected = view.selected().iter().any(|(row, _)| *row == id);
                    let text = if selected { view.selected_text() } else { whole.clone() };
                    view.root.clipboard().set_text(&text);
                }
            ));
            actions.add_action(&copy);
            menu.append(Some("Copy Text"), Some("msg.copy"));
            if editable(message) {
                let edit = gio::SimpleAction::new("edit", None);
                let id = message.id.clone();
                edit.connect_activate(clone!(
                    #[weak(rename_to = view)]
                    self,
                    move |_, _| view.start_edit(&id)
                ));
                actions.add_action(&edit);
                menu.append(Some("Edit"), Some("msg.edit"));
            }
        }
        if let MessageBody::Attachment(attachment) = &message.body
            && !attachment.voice
        {
            let save = gio::SimpleAction::new("save", None);
            let attachment = attachment.clone();
            save.connect_activate(clone!(
                #[weak(rename_to = view)]
                self,
                move |_, _| {
                    if let Some(ui) = view.ui.upgrade() {
                        glib::spawn_future_local(save_attachment(ui, attachment.clone()));
                    }
                }
            ));
            actions.add_action(&save);
            menu.append(Some("Save…"), Some("msg.save"));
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
        let view = Rc::downgrade(self);
        let popup = Rc::new(move |bubble: &gtk::Box, x: i32, y: i32| {
            if let Some(view) = view.upgrade() {
                view.menu_at.set(Some((x, y)));
            }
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

    /// Change a message of yours where it is: its text turns into a box.
    /// Enter saves, Shift+Enter starts a new line, Escape puts it back.
    fn start_edit(self: &Rc<Self>, id: &str) {
        if self.editing.borrow().as_ref().is_some_and(|editing| editing.id == id) {
            if let Some(editing) = self.editing.borrow().as_ref() {
                editing.editor.grab_focus();
            }
            return;
        }
        self.end_edit(false);
        let rows = self.rows.borrow();
        let Some(row) = rows.iter().find(|row| row.shown.message.id == id && editable(&row.shown.message)) else {
            return;
        };
        let Some(label) = row.label.clone() else { return };
        let original = text_of(&row.shown.message);
        drop(rows);
        let editor = gtk::TextView::builder()
            .wrap_mode(gtk::WrapMode::WordChar)
            .accepts_tab(false)
            .hexpand(true)
            .top_margin(2)
            .bottom_margin(2)
            .build();
        editor.update_property(&[gtk::accessible::Property::Label("Edit Message")]);
        editor.buffer().set_text(&original);
        let field = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        field.add_css_class("composer-frame");
        field.append(&editor);
        let hint = gtk::Label::builder().label("Escape to cancel · Enter to save").xalign(0.0).build();
        hint.add_css_class("meta");
        let cancel = gtk::Button::builder().label("Cancel").build();
        cancel.add_css_class("flat");
        cancel.add_css_class("small");
        let save = gtk::Button::builder().label("Save").build();
        save.add_css_class("suggested-action");
        save.add_css_class("small");
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        hint.set_hexpand(true);
        line.append(&hint);
        line.append(&cancel);
        line.append(&save);
        let frame = gtk::Box::new(gtk::Orientation::Vertical, 4);
        frame.add_css_class("editing");
        frame.append(&field);
        frame.append(&line);
        if let Some(content) = label.parent().and_downcast::<gtk::Box>() {
            content.insert_child_after(&frame, Some(&label));
        }
        label.set_visible(false);
        let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        keys.connect_key_pressed(clone!(
            #[weak(rename_to = view)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, state| {
                let enter = matches!(key, gdk::Key::Return | gdk::Key::KP_Enter);
                if enter && !state.contains(gdk::ModifierType::SHIFT_MASK) {
                    view.end_edit(true);
                    return glib::Propagation::Stop;
                }
                if key == gdk::Key::Escape {
                    view.end_edit(false);
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
        ));
        editor.add_controller(keys);
        cancel.connect_clicked(clone!(
            #[weak(rename_to = view)]
            self,
            move |_| view.end_edit(false)
        ));
        save.connect_clicked(clone!(
            #[weak(rename_to = view)]
            self,
            move |_| view.end_edit(true)
        ));
        *self.editing.borrow_mut() = Some(Editing { id: id.to_owned(), original, frame, editor: editor.clone() });
        editor.grab_focus();
        let buffer = editor.buffer();
        buffer.place_cursor(&buffer.end_iter());
    }

    /// Stop editing, saving what's in the box if `save`.
    fn end_edit(self: &Rc<Self>, save: bool) {
        let Some(editing) = self.editing.borrow_mut().take() else { return };
        let buffer = editing.editor.buffer();
        let (start, end) = buffer.bounds();
        let text = buffer.text(&start, &end, false).trim().to_owned();
        let had_focus = editing.editor.has_focus();
        if let Some(content) = editing.frame.parent().and_downcast::<gtk::Box>() {
            // The text it stood in for.
            if let Some(label) = editing.frame.prev_sibling() {
                label.set_visible(true);
            }
            content.remove(&editing.frame);
        }
        if had_focus || save {
            self.focus_composer();
        }
        if !save || text.is_empty() || text == editing.original {
            return;
        }
        let Some(ui) = self.ui.upgrade() else { return };
        let (client, id, message_id) = (ui.client.clone(), self.id.clone(), editing.id);
        glib::spawn_future_local(async move {
            if let Err(error) = rt::run(async move { client.edit_message(&id, &message_id, &text).await }).await {
                ui.toast(&format!("Not saved: {error}"));
            }
        });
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
        if !self.picked.borrow().is_empty() {
            // What's written goes with them, as their caption.
            buffer.set_text("");
            let picked = self.picked.take();
            self.show_picked();
            glib::spawn_future_local(self.clone().send_picked(ui, picked, text));
            return;
        }
        if text.is_empty() {
            return;
        }
        buffer.set_text("");
        self.new_from.take();
        self.stick_to_bottom.set(true);
        // Down to it, also from further up.
        self.gliding.set(Glide::Wanted);
        self.scroller.queue_allocate();
        let reply_to = self.replying_to.borrow().as_ref().map(|message| message.id.clone());
        self.set_reply(None);
        let (client, id) = (ui.client.clone(), self.id.clone());
        glib::spawn_future_local(async move {
            let sent = rt::run(async move { client.send_reply(&id, &text, reply_to.as_deref()).await }).await;
            if let Err(error) = sent {
                ui.toast(&format!("Not sent: {error}"));
            }
        });
    }

    /// Put the files someone picks above the box, to go with the next message.
    async fn send_file(self: Rc<Self>) {
        let Some(ui) = self.ui.upgrade() else { return };
        let dialog = gtk::FileDialog::builder().title("Send Files").build();
        let Ok(files) = dialog.open_multiple_future(Some(&ui.window)).await else { return };
        let paths: Vec<_> = files.iter::<gio::File>().filter_map(|file| file.ok()?.path()).collect();
        self.add_files(&ui, paths).await;
    }

    /// Pictures or files from the clipboard; anything else is pasted as text.
    async fn paste(self: Rc<Self>, clipboard: gdk::Clipboard, files: bool) {
        let Some(ui) = self.ui.upgrade() else { return };
        if files {
            let read = clipboard.read_value_future(gdk::FileList::static_type(), glib::Priority::DEFAULT).await;
            let paths: Vec<_> = read
                .ok()
                .and_then(|value| value.get::<gdk::FileList>().ok())
                .map(|list| list.files().iter().filter_map(|file| file.path()).collect())
                .unwrap_or_default();
            // Links, say, rather than files here.
            if paths.is_empty() {
                if let Ok(Some(text)) = clipboard.read_text_future().await {
                    let buffer = self.input.buffer();
                    buffer.delete_selection(true, true);
                    buffer.insert_at_cursor(&text);
                }
                return;
            }
            return self.add_files(&ui, paths).await;
        }
        match clipboard.read_texture_future().await {
            Ok(Some(texture)) => {
                // A whole screen takes a moment to compress: not while the window waits.
                let png = texture.clone();
                let Ok(bytes) = gio::spawn_blocking(move || png.save_to_png_bytes()).await else { return };
                self.add_picked(Pending {
                    name: "Pasted picture.png".into(),
                    mime: "image/png".into(),
                    bytes,
                    picture: Some(texture),
                });
            }
            Ok(None) => {}
            Err(error) => ui.toast(&format!("Couldn't paste it: {error}")),
        }
    }

    async fn add_files(self: &Rc<Self>, ui: &Rc<Ui>, paths: Vec<std::path::PathBuf>) {
        for path in paths {
            let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("file").to_owned();
            let (content_type, _) = gio::content_type_guess(Some(&path), None::<&[u8]>);
            let mime = gio::content_type_get_mime_type(&content_type)
                .map(|mime| mime.to_string())
                .unwrap_or_else(|| "application/octet-stream".into());
            let bytes = match rt::run(tokio::fs::read(path)).await {
                Ok(bytes) => glib::Bytes::from_owned(bytes),
                Err(error) => {
                    ui.toast(&format!("Couldn't read {name}: {error}"));
                    continue;
                }
            };
            let picture = if mime.starts_with("image/") {
                let bytes = bytes.clone();
                gio::spawn_blocking(move || pictures::thumbnail(&bytes)).await.ok().and_then(Result::ok)
            } else {
                None
            };
            self.add_picked(Pending { name, mime, bytes, picture });
        }
    }

    fn add_picked(self: &Rc<Self>, pending: Pending) {
        self.picked.borrow_mut().push(pending);
        self.show_picked();
        self.input.grab_focus();
    }

    /// The row of what's waiting: click one to see it, or × to take it out.
    fn show_picked(self: &Rc<Self>) {
        while let Some(child) = self.picked_row.first_child() {
            self.picked_row.remove(&child);
        }
        let picked = self.picked.borrow();
        self.picked_bar.set_visible(!picked.is_empty());
        self.send.set_visible(!picked.is_empty() || self.input.buffer().char_count() > 0);
        self.mic.set_visible(!self.send.is_visible());
        for (at, pending) in picked.iter().enumerate() {
            let shown: gtk::Widget = match &pending.picture {
                Some(picture) => gtk::Picture::builder()
                    .paintable(picture)
                    .content_fit(gtk::ContentFit::Cover)
                    .can_shrink(true)
                    .build()
                    .upcast(),
                None => {
                    let label = gtk::Label::builder()
                        .label(format!("📎\n{}", pending.name))
                        .justify(gtk::Justification::Center)
                        .wrap(true)
                        .wrap_mode(gtk::pango::WrapMode::WordChar)
                        .lines(3)
                        .ellipsize(gtk::pango::EllipsizeMode::End)
                        .max_width_chars(8)
                        .build();
                    label.add_css_class("caption");
                    label.upcast()
                }
            };
            shown.set_size_request(72, 72);
            shown.set_tooltip_text(Some(&pending.name));
            let tile = gtk::Overlay::builder().child(&shown).overflow(gtk::Overflow::Hidden).build();
            tile.add_css_class("picked");
            let remove = gtk::Button::builder()
                .icon_name("window-close-symbolic")
                .tooltip_text(format!("Remove {}", pending.name))
                .halign(gtk::Align::End)
                .valign(gtk::Align::Start)
                .margin_top(2)
                .margin_end(2)
                .build();
            remove.add_css_class("circular");
            remove.add_css_class("osd");
            remove.connect_clicked(clone!(
                #[weak(rename_to = view)]
                self,
                move |_| {
                    if at < view.picked.borrow().len() {
                        view.picked.borrow_mut().remove(at);
                    }
                    view.show_picked();
                }
            ));
            tile.add_overlay(&remove);
            if let Some(picture) = pending.picture.clone() {
                let bytes = pending.bytes.clone();
                let click = gtk::GestureClick::new();
                click.connect_released(clone!(
                    #[weak(rename_to = view)]
                    self,
                    move |_, _, _, _| {
                        let Some(ui) = view.ui.upgrade() else { return };
                        let parent = Some(ui.window.clone().upcast::<gtk::Window>());
                        let large = media::show_large(parent, Some(picture.upcast_ref()), None);
                        let bytes = bytes.clone();
                        glib::spawn_future_local(async move {
                            if let Ok(Ok(texture)) = gio::spawn_blocking(move || pictures::large(&bytes)).await {
                                large.set_paintable(Some(&texture));
                            }
                        });
                    }
                ));
                shown.add_controller(click);
                shown.set_cursor_from_name(Some("pointer"));
            }
            self.picked_row.append(&tile);
        }
    }

    /// Send files one after another, in the order they were picked; the
    /// caption goes with the last, right under them all.
    async fn send_picked(self: Rc<Self>, ui: Rc<Ui>, picked: Vec<Pending>, caption: String) {
        let several = picked.len() > 1;
        ui.toast(&if several {
            format!("Sending {} files…", picked.len())
        } else {
            format!("Sending {}…", picked[0].name)
        });
        let last = picked.len() - 1;
        // Sent together, they're shown together.
        let album_id = format!("{:016x}", rand::random::<u64>());
        let count = picked.len() as u32;
        for (at, Pending { name, mime, bytes, .. }) in picked.into_iter().enumerate() {
            self.stick_to_bottom.set(true);
            let caption = (at == last && !caption.is_empty()).then(|| caption.clone());
            let album = several.then(|| Album { id: album_id.clone(), index: at as u32, count });
            let (client, id, file_name) = (ui.client.clone(), self.id.clone(), name.clone());
            let result = rt::run(async move {
                client.send_album_item(&id, &bytes, &mime, &file_name, caption.as_deref(), album).await
            })
            .await;
            if let Err(error) = result {
                ui.toast(&format!("{name} not sent: {error}"));
            }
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
        add("details", |view, ui| view.show_details(&ui));
        add("add-people", |view, ui| {
            glib::spawn_future_local(async move {
                let there: HashSet<String> = view
                    .conversation()
                    .map(|conversation| conversation.members.into_iter().map(|member| member.user_id).collect())
                    .unwrap_or_default();
                let known = ui.people().into_iter().filter(|person| !there.contains(&person.user_id)).collect();
                let Some(names) = dialogs::ask_people(&ui, known).await else {
                    return;
                };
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
        let muting = gio::SimpleAction::new("mute", Some(glib::VariantTy::INT64));
        muting.connect_activate(clone!(
            #[weak(rename_to = view)]
            self,
            move |_, minutes| {
                if let (Some(ui), Some(minutes)) = (view.ui.upgrade(), minutes.and_then(|minutes| minutes.get())) {
                    mute(&ui, &view.id, minutes);
                }
            }
        ));
        actions.add_action(&muting);
        let _ = conversation;
        self.root.insert_action_group("conv", Some(&actions));
        *self.actions.borrow_mut() = Some(actions);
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
    if !left {
        let quiet = gio::Menu::new();
        add_mute(&quiet, conversation, "conv.mute");
        menu.prepend_section(None, &quiet);
    }
    menu
}

/// How long a conversation can be muted for, in minutes. `ALWAYS`: until
/// it's turned back on.
const MUTE_FOR: [(&str, i64); 4] =
    [("For 1 Hour", 60), ("For 8 Hours", 8 * 60), ("For 1 Week", 7 * 24 * 60), ("Until You Turn It Back On", ALWAYS)];
const ALWAYS: i64 = -1;
const MUTED_MEANS: &str = "No notifications, except for calls";

/// Muting a conversation, or having it notify again. `action` takes how
/// many minutes, none to have it notify.
pub fn add_mute(menu: &gio::Menu, conversation: &Conversation, action: &str) {
    if conversation.muted {
        menu.append(Some("Unmute"), Some(&format!("{action}(int64 0)")));
        return;
    }
    let times = gio::Menu::new();
    for (label, minutes) in MUTE_FOR {
        times.append(Some(label), Some(&format!("{action}(int64 {minutes})")));
    }
    menu.append_submenu(Some("Mute"), &times);
}

pub fn mute(ui: &Ui, conversation_id: &str, minutes: i64) {
    let until = (minutes > 0).then(|| crate::clock::now_ms() + minutes * 60_000);
    if let Err(error) = ui.client.set_muted(conversation_id, minutes != 0, until) {
        ui.toast(&error.to_string());
    }
}

/// "Muted until 9:30 PM", or just "Muted".
fn muted_note(conversation: &Conversation) -> String {
    match conversation.muted_until {
        Some(until) => format!("Muted until {}", crate::clock::brief_ahead(until)),
        None => "Muted".to_owned(),
    }
}

/// The attachment's type, guessed from its name when the sender didn't say.
/// Sending usually takes a moment; only say so when it takes longer.
const SLOW_SEND: Duration = Duration::from_millis(1500);

/// The ones that weren't sent, of a message and what's shown with it.
fn unsent(message: &Message, part: &Part) -> Vec<String> {
    let members = match part {
        Part::Leads(members) => members.as_slice(),
        Part::Alone | Part::Follows => std::slice::from_ref(message),
    };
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
        // A group shows who instead, with their pictures.
        MessageStatus::Sent if newest && message.seen_by > 0 && !group => notes.push("seen".to_owned()),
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

/// The pictures of who's seen a message in a group: how big, and how many
/// before the rest are just counted.
const SEEN_SIZE: i32 = 16;
const SEEN_SHOWN: usize = 8;

/// Messages from the same person close together share one heading.
fn continues(previous: &Message, message: &Message) -> bool {
    previous.sender_user_id == message.sender_user_id
        && !matches!(previous.body, MessageBody::Notice { .. })
        && message.sent_at - previous.sent_at < RUN_GAP_MS
        && same_day(previous.sent_at, message.sent_at)
}

/// How a message looks, coming after the one before it.
fn shown(ui: &Ui, message: &Message, previous: Option<&Message>, newest_mine: bool, group: bool, part: Part) -> Shown {
    let continues = previous.is_some_and(|previous| continues(previous, message));
    // Leaving out what changes without looking any different.
    let status = match message.status {
        MessageStatus::Sending if !sending_slowly(message) => MessageStatus::Sent,
        status => status,
    };
    Shown {
        message: Message { received_at: 0, seen_by: 0, readers: Vec::new(), status, ..message.clone() },
        time: clock_time(message.sent_at),
        day: previous
            .is_none_or(|previous| !same_day(previous.sent_at, message.sent_at))
            .then(|| day_name(message.sent_at)),
        new: false,
        heading: !continues,
        notes: match &part {
            Part::Leads(_) if message.status != MessageStatus::Failed && !unsent(message, &part).is_empty() => {
                "some not sent".to_owned()
            }
            _ => notes(message, newest_mine, group),
        },
        part,
        picture: if continues { None } else { ui.picture(&message.sender_user_id) },
        seen: if newest_mine && group && message.status == MessageStatus::Sent {
            message.readers.iter().map(|reader| (reader.username.clone(), ui.picture(&reader.user_id))).collect()
        } else {
            Vec::new()
        },
    }
}

fn same_day(a: i64, b: i64) -> bool {
    let day = |milliseconds: i64| {
        glib::DateTime::from_unix_local(milliseconds / 1000).ok().map(|time| (time.year(), time.day_of_year()))
    };
    day(a) == day(b)
}

/// The text as markup, formatted (see the core's `markup`) with its links
/// clickable, unless it's plain. One label for it all, so selecting and
/// copying work across it.
fn formatted(text: &str) -> Option<String> {
    use tether_core::markup::{Block, Span};
    let blocks = tether_core::markup::format(text);
    if let [Block::Paragraph(spans)] = blocks.as_slice()
        && spans.iter().all(|span| Span { text: String::new(), ..span.clone() } == Span::default())
    {
        return None;
    }
    let shaded = "bgcolor=\"#808080\" bgalpha=\"18%\"";
    let spans = |spans: &[Span]| {
        let mut markup = String::new();
        for span in spans {
            let mut piece = glib::markup_escape_text(&span.text).to_string();
            if let Some(link) = &span.link {
                piece = format!("<a href=\"{}\" title=\"\">{piece}</a>", glib::markup_escape_text(link));
            }
            if span.code {
                piece = format!("<span font_family=\"monospace\" {shaded}>{piece}</span>");
            }
            for (on, tag) in [(span.strike, "s"), (span.italic, "i"), (span.bold, "b")] {
                if on {
                    piece = format!("<{tag}>{piece}</{tag}>");
                }
            }
            markup += &piece;
        }
        markup
    };
    let lines: Vec<String> = blocks
        .iter()
        .map(|block| match block {
            Block::Paragraph(parts) => spans(parts),
            Block::Code(code) => {
                format!("<span font_family=\"monospace\" {shaded}>{}</span>", glib::markup_escape_text(code))
            }
            Block::Quote(parts) => {
                let bar = "<span fgalpha=\"40%\">▎</span> ";
                format!("<span fgalpha=\"75%\">{bar}{}</span>", spans(parts).replace('\n', &format!("\n{bar}")))
            }
            Block::Item { marker, indent, spans: parts } => {
                format!("{}<span fgalpha=\"75%\">{marker}</span> {}", "    ".repeat(usize::from(*indent)), spans(parts))
            }
        })
        .collect();
    Some(lines.join("\n"))
}

/// "3:45 PM", or "15:45".
fn clock_time(milliseconds: i64) -> String {
    glib::DateTime::from_unix_local(milliseconds / 1000).map(|time| crate::clock::time(&time)).unwrap_or_default()
}

/// The same without AM or PM, for the narrow space beside a message.
fn short_time(milliseconds: i64) -> String {
    clock_time(milliseconds).split(' ').next().unwrap_or_default().to_owned()
}

/// "Monday, December 21, 3:45 PM".
fn full_time(milliseconds: i64) -> String {
    let Ok(time) = glib::DateTime::from_unix_local(milliseconds / 1000) else { return String::new() };
    let day = time.format("%A, %B %-e").map(|day| day.to_string()).unwrap_or_default();
    format!("{day}, {}", crate::clock::time(&time))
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

/// The day over its first message, and the line over what's new.
fn add_dividers(row: &gtk::Box, day: Option<&str>, new: bool) {
    let divider = |text: &str, class: &str| {
        let line = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        line.add_css_class("divider");
        line.add_css_class(class);
        let rule = || gtk::Separator::builder().hexpand(true).valign(gtk::Align::Center).build();
        line.append(&rule());
        line.append(&gtk::Label::new(Some(text)));
        line.append(&rule());
        line
    };
    match (day, new) {
        (Some(day), true) => row.append(&divider(&format!("{day} · New"), "new")),
        (Some(day), false) => row.append(&divider(day, "day")),
        (None, true) => row.append(&divider("New", "new")),
        (None, false) => {}
    }
}

/// A file: what it is, how big, and a button to save it.
fn file_card(ui: &Rc<Ui>, attachment: &Attachment) -> gtk::Widget {
    let mime = mime_of(attachment);
    let icon = match mime.split('/').next() {
        Some("image") => "image-x-generic-symbolic",
        Some("audio") => "audio-x-generic-symbolic",
        _ => "text-x-generic-symbolic",
    };
    let icon = gtk::Image::from_icon_name(icon);
    icon.add_css_class("file-icon");
    let name = gtk::Label::builder()
        .label(&attachment.name)
        .ellipsize(gtk::pango::EllipsizeMode::Middle)
        .max_width_chars(36)
        .xalign(0.0)
        .build();
    let size = gtk::Label::builder().label(glib::format_size(attachment.size)).xalign(0.0).build();
    size.add_css_class("meta");
    let words = gtk::Box::builder().orientation(gtk::Orientation::Vertical).valign(gtk::Align::Center).build();
    words.append(&name);
    words.append(&size);
    let save = gtk::Button::builder()
        .icon_name("document-save-symbolic")
        .tooltip_text("Save")
        .valign(gtk::Align::Center)
        .margin_start(8)
        .build();
    save.add_css_class("flat");
    save.add_css_class("circular");
    let attachment = attachment.clone();
    save.connect_clicked(clone!(
        #[weak]
        ui,
        move |_| drop(glib::spawn_future_local(save_attachment(ui, attachment.clone())))
    ));
    let card = gtk::Box::builder().spacing(10).halign(gtk::Align::Start).build();
    card.add_css_class("card-line");
    card.append(&icon);
    card.append(&words);
    card.append(&save);
    card.upcast()
}

/// The decrypted bytes of an attachment, from the cache or the server.
async fn fetch(ui: &Rc<Ui>, attachment: &Attachment) -> Option<glib::Bytes> {
    if let Some(bytes) = ui.files.borrow().get(&attachment.file_id()) {
        return Some(bytes.clone());
    }
    let (client, wanted) = (ui.client.clone(), attachment.clone());
    match rt::run(async move { client.download_attachment(&wanted).await }).await {
        Ok(bytes) => {
            let bytes = glib::Bytes::from_owned(bytes);
            ui.files.borrow_mut().insert(attachment.file_id(), bytes.clone());
            Some(bytes)
        }
        Err(error) => {
            ui.toast(&format!("Couldn't get {}: {error}", attachment.name));
            None
        }
    }
}

/// Keep what's shown of a picture or video, and its size for next time.
fn remember(ui: &Ui, attachment: &Attachment, texture: &gdk::Texture) {
    ui.thumbnails.put(&attachment.file_id(), texture);
    // Most are known already, from the file itself.
    if ui.client.media_size(attachment).is_none()
        && let Err(error) =
            ui.client.set_media_size(attachment, Some((texture.width() as u32, texture.height() as u32)))
    {
        tracing::warn!("couldn't remember a picture's size: {error}");
    }
}

/// How big an album's pages are: room for each picture whole, at most
/// [`ALBUM_PAGE`] either way. Sizes not known yet don't count.
fn album_page(sizes: impl Iterator<Item = Option<(u32, u32)>>) -> (i32, i32) {
    let most = f64::from(ALBUM_PAGE);
    let fitted = sizes.flatten().filter(|(width, height)| *width > 0 && *height > 0).map(|(width, height)| {
        let (width, height) = (f64::from(width), f64::from(height));
        let scale = (most / width).min(most / height).min(1.0);
        ((width * scale).round() as i32, (height * scale).round() as i32)
    });
    // Never too small for the arrows.
    fitted
        .reduce(|page, size| (page.0.max(size.0), page.1.max(size.1)))
        .map_or((ALBUM_PAGE as i32, ALBUM_PAGE as i32 * 3 / 4), |(width, height)| (width.max(160), height.max(120)))
}

/// "3 photos", "2 photos, 1 video", "4 files".
fn album_summary(attachments: &[(&str, &Attachment)]) -> String {
    let (mut photos, mut videos) = (0, 0);
    for (_, attachment) in attachments {
        let mime = mime_of(attachment);
        if mime.starts_with("image/") {
            photos += 1;
        } else if mime.starts_with("video/") {
            videos += 1;
        }
    }
    let files = attachments.len() - photos - videos;
    let count = |number: usize, one: &str, many: &str| match number {
        0 => None,
        1 => Some(format!("1 {one}")),
        _ => Some(format!("{number} {many}")),
    };
    [count(photos, "photo", "photos"), count(videos, "video", "videos"), count(files, "file", "files")]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ")
}

/// Save everything sent together into a folder, each under its own name.
async fn save_all(ui: Rc<Ui>, attachments: Vec<Attachment>) {
    let dialog = gtk::FileDialog::builder().title("Save All To").build();
    let Ok(folder) = dialog.select_folder_future(Some(&ui.window)).await else {
        return;
    };
    let Some(folder) = folder.path() else { return };
    let mut saved = 0;
    for attachment in &attachments {
        let Some(bytes) = fetch(&ui, attachment).await else { continue };
        let path = free_name(&folder, &attachment.name);
        let data = bytes.to_vec();
        match rt::run(async move { tokio::fs::write(&path, data).await }).await {
            Ok(()) => saved += 1,
            Err(error) => {
                ui.toast(&format!("Couldn't save {}: {error}", attachment.name));
                return;
            }
        }
    }
    ui.toast(&format!("Saved {saved} of {}", attachments.len()));
}

/// `name` in `folder`, numbered if something there has that name already.
fn free_name(folder: &std::path::Path, name: &str) -> std::path::PathBuf {
    // Only the name: what came in a message mustn't point anywhere else.
    let name = std::path::Path::new(name).file_name().and_then(|name| name.to_str()).unwrap_or("file");
    let path = folder.join(name);
    if !path.exists() {
        return path;
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name, String::new()),
    };
    (2..)
        .map(|number| folder.join(format!("{stem} ({number}){extension}")))
        .find(|path| !path.exists())
        .expect("some number is free")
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

#[cfg(test)]
mod album_tests {
    use super::*;

    #[test]
    fn album_pages_fit_every_picture_whole() {
        // Two desktop screenshots; one with a phone's; none known; tiny.
        assert_eq!(album_page([Some((2560, 1440)), Some((1920, 1080))].into_iter()), (320, 180));
        assert_eq!(album_page([Some((1920, 1080)), Some((1080, 2400)), None].into_iter()), (320, 320));
        assert_eq!(album_page([None, None].into_iter()), (320, 240));
        assert_eq!(album_page([Some((32, 32))].into_iter()), (160, 120));
    }

    #[test]
    fn saving_all_never_overwrites_or_leaves_the_folder() {
        let folder = std::env::temp_dir().join(format!("tether-save-all-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(free_name(&folder, "a.png"), folder.join("a.png"));
        std::fs::write(folder.join("a.png"), b"x").unwrap();
        assert_eq!(free_name(&folder, "a.png"), folder.join("a (2).png"));
        std::fs::write(folder.join("a (2).png"), b"x").unwrap();
        assert_eq!(free_name(&folder, "a.png"), folder.join("a (3).png"));
        assert_eq!(free_name(&folder, "../../etc/passwd"), folder.join("passwd"));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}

#[cfg(test)]
mod format_tests {
    use super::*;

    #[test]
    fn formatted_text_is_valid_markup() {
        assert_eq!(formatted("just text"), None);
        let text = "**bold <b>** _it_ ~~gone~~ `a&b` https://a.example/x_y\n> quote\n> two\n  - item\n```\nfn x() -> &'a T {}\n```";
        let markup = formatted(text).unwrap();
        // Links are GTK's own addition to Pango's markup.
        let opening = markup.find("<a ").unwrap();
        let closing = opening + markup[opening..].find('>').unwrap() + 1;
        let markup = format!("{}{}", &markup[..opening], &markup[closing..]).replace("</a>", "");
        let (_, shown, _) = gtk::pango::parse_markup(&markup, '\0').unwrap();
        assert_eq!(shown, "bold <b> it gone a&b https://a.example/x_y\n▎ quote\n▎ two\n    • item\nfn x() -> &'a T {}");
    }
}
