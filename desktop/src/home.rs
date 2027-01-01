//! The first page: your people, all on one line.

use std::{
    cell::RefCell,
    collections::HashMap,
    rc::{Rc, Weak},
};

use adw::prelude::*;
use gtk::{glib, glib::clone};
use tether_core::{Conversation, ConversationKind, ConversationState};

use crate::{
    look::{self, Head, Mate, Rope},
    ui::{Call, Ui},
    zoom::px,
};

/// More than this many wouldn't have room on any screen.
const MOST: usize = 40;
const YOU: &str = "you";
const INVITE: &str = "invite";

pub struct Home {
    pub root: adw::ToolbarView,
    rope: Rope,
    title: gtk::Label,
    said: gtk::Label,
    /// To give to somebody, while there's nobody yet.
    username: gtk::Button,
    /// Who's on the line. It's by who wrote last, but only at first: nobody
    /// should jump to and fro.
    order: RefCell<Vec<String>>,
    /// Which call the label is about.
    call: RefCell<Option<(String, Call)>>,
}

/// What there is to say about somebody.
#[derive(Default)]
struct About {
    name: String,
    /// The chat with only them.
    chat: Option<String>,
    said: String,
}

impl Home {
    pub fn new(ui: &Rc<Ui>) -> Self {
        let title = gtk::Label::builder().xalign(0.0).css_classes(["title"]).build();
        let said = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["said"]).build();
        let words = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        words.append(&title);
        words.append(&said);
        let head = Head::new("people-top");
        head.start.append(&words);
        let rope = Rope::default();
        let start = gtk::Button::builder().action_name("app.new-dm").build();
        start.set_child(Some(&with_icon("chat-message-new-symbolic", "New chat")));
        let username = gtk::Button::builder().tooltip_text("Copy Your Username").build();
        let foot = gtk::Box::builder().spacing(px(8)).halign(gtk::Align::Center).css_classes(["people-foot"]).build();
        foot.append(&start);
        foot.append(&username);
        let root = adw::ToolbarView::new();
        root.add_css_class("home");
        root.add_top_bar(&head.root);
        root.set_content(Some(&rope));
        root.add_bottom_bar(&foot);

        let weak: Weak<Ui> = Rc::downgrade(ui);
        rope.connect_clicked(clone!(
            #[weak]
            rope,
            #[strong]
            weak,
            move |id| {
                let Some(ui) = weak.upgrade() else { return };
                match id {
                    YOU => ui.act("account"),
                    INVITE => ui.act("new-dm"),
                    id => ui.fly_to(id, |pages| rope.whereabouts(id, pages)),
                }
            }
        ));
        username.connect_clicked(move |button| {
            let Some(ui) = weak.upgrade() else { return };
            button.clipboard().set_text(&ui.client.username());
            button.set_child(Some(&with_icon("object-select-symbolic", "Copied")));
        });
        Self { root, rope, title, said, username, order: RefCell::default(), call: RefCell::default() }
    }

    /// Everybody as they are now. `calls` are those going on, by chat.
    pub fn fill(&self, ui: &Rc<Ui>, conversations: &[Conversation], calls: &HashMap<String, Call>) {
        let mut known: Vec<String> = Vec::new();
        let mut about: HashMap<String, About> = HashMap::new();
        for conversation in conversations.iter().filter(|one| one.state == ConversationState::Active) {
            let alone = conversation.kind != ConversationKind::Group;
            for person in conversation.members.iter().filter(|person| !person.blocked) {
                let one = about.entry(person.user_id.clone()).or_insert_with(|| {
                    known.push(person.user_id.clone());
                    About { name: person.username.clone(), ..About::default() }
                });
                // A group's call hangs between those who are in it.
                if !alone {
                    continue;
                }
                if calls.contains_key(&conversation.id) {
                    one.said = "in a call".into();
                }
                one.chat = Some(conversation.id.clone());
                if !ui.client.typing(&conversation.id).is_empty() {
                    one.said = "typing…".into();
                } else if one.said.is_empty() {
                    one.said = match conversation.unread {
                        0 => String::new(),
                        1 => "1 new message".into(),
                        unread => format!("{unread} new messages"),
                    };
                }
            }
        }
        let mut order = self.order.borrow_mut();
        order.retain(|id| about.contains_key(id));
        for id in known {
            if !order.contains(&id) {
                order.push(id);
            }
        }
        let nobody = order.is_empty();
        let mut mates: Vec<Mate> = order
            .iter()
            .take(MOST)
            .map(|id| Mate {
                id: id.clone(),
                name: about[id].name.clone(),
                letters: about[id].name.clone(),
                said: about[id].said.clone(),
                picture: ui.picture(id),
                hue: look::hue_of(&about[id].name),
                room: false,
            })
            .collect();
        let username = ui.client.username();
        let hue = look::hue_of(&username);
        let mine = ui.picture(&ui.client.account().user_id);
        let you = |id: &str, name: &str, picture, room| Mate {
            id: id.into(),
            name: name.into(),
            letters: username.to_string(),
            said: String::new(),
            picture,
            hue,
            room,
        };
        mates.push(you(YOU, "You", mine, false));
        mates.push(you(INVITE, if nobody { "Somebody" } else { "Somebody new" }, None, true));
        self.rope.set(mates, 2);
        self.title.set_label(if nobody { "Say hello to somebody" } else { "Your people" });
        self.said.set_label(if nobody {
            "Start a chat with their username, or give them yours."
        } else {
            "Click somebody to talk, or pull at them."
        });
        self.username.set_visible(nobody);
        if nobody {
            self.username.set_child(Some(&with_icon("edit-copy-symbolic", &username)));
        }
        self.hang_call(ui, conversations, calls);
    }

    /// A call that goes on hangs from the line where its people are.
    fn hang_call(&self, ui: &Rc<Ui>, conversations: &[Conversation], calls: &HashMap<String, Call>) {
        let on = conversations.iter().filter_map(|conversation| Some((conversation, calls.get(&conversation.id)?)));
        // The one you're in, if there are several.
        let on = on.min_by_key(|(_, call)| call.to_join.is_some());
        let wanted = on.map(|(conversation, call)| (conversation.id.clone(), call.clone()));
        if *self.call.borrow() == wanted {
            return;
        }
        *self.call.borrow_mut() = wanted;
        let Some((conversation, call)) = on else { return self.rope.hang(None) };
        let joined = call.to_join.is_none();
        let name = if joined { "Back to the call" } else { conversation.title.as_str() };
        let button = gtk::Button::builder()
            .child(&with_icon("call-start-symbolic", name))
            .tooltip_text(if joined { "You're in This Call" } else { "Join the Call" })
            .build();
        let hue = look::hue_of(&conversation.title);
        look::wear(&button, hue);
        let id = conversation.id.clone();
        // With several people there's nobody it's about.
        let other = conversation.members.first().filter(|_| conversation.kind != ConversationKind::Group);
        let other = other.map(|person| person.user_id.clone());
        button.connect_clicked(clone!(
            #[weak]
            ui,
            #[weak(rename_to = rope)]
            self.rope,
            move |_| ui.join_from(&id, |pages| rope.whereabouts(other.as_ref()?, pages))
        ));
        let mut people = call.people.clone();
        // Not known yet, or nobody else is there: it's still theirs.
        if people.is_empty() {
            people.extend(conversation.members.iter().map(|person| person.user_id.clone()));
        }
        if joined {
            people.push(YOU.into());
        }
        self.rope.hang(Some((button, people, hue)));
    }
}

fn with_icon(icon: &str, words: &str) -> gtk::Box {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, px(8));
    line.append(&gtk::Image::builder().icon_name(icon).pixel_size(px(18)).build());
    let label =
        gtk::Label::builder().label(words).ellipsize(gtk::pango::EllipsizeMode::End).max_width_chars(24).build();
    line.append(&label);
    line
}
