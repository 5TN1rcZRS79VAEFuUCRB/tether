//! What can be done with a conversation, wherever that's offered: in its
//! header, in its details, and on its row in the list. The actions are
//! `conv.…`.

use std::rc::Rc;

use adw::prelude::*;
use gtk::{
    gio,
    glib::{self, clone},
};
use tether_core::{Conversation, ConversationKind, ConversationState, Person};

use crate::{clock, details, details::Page, dialogs, people, pictures, rt, ui::Ui};

/// How long a conversation can be muted for, in minutes. `ALWAYS`: until
/// it's turned back on.
pub const MUTE_FOR: [(&str, i64); 4] =
    [("For 1 Hour", 60), ("For 8 Hours", 8 * 60), ("For 1 Week", 7 * 24 * 60), ("Until You Turn It Back On", ALWAYS)];
const ALWAYS: i64 = -1;

/// Everything that can be done with that conversation.
pub fn group(ui: &Rc<Ui>, id: &str) -> gio::SimpleActionGroup {
    let actions = gio::SimpleActionGroup::new();
    let add = |name: &str, run: fn(Rc<Ui>, String)| {
        let action = gio::SimpleAction::new(name, None);
        let id = id.to_owned();
        action.connect_activate(clone!(
            #[weak]
            ui,
            move |_, _| run(ui, id.clone())
        ));
        actions.add_action(&action);
    };
    add("details", |ui, id| show(&ui, &id, Page::Details));
    add("shared", |ui, id| show(&ui, &id, Page::Shared));
    add("safety", |ui, id| show(&ui, &id, Page::Safety));
    add("find", |ui, id| {
        if let Some(view) = ui.view(&id) {
            view.open_find();
        }
    });
    add("video", |ui, id| {
        if let Some(view) = ui.view(&id) {
            view.start_call(true);
        }
    });
    add("read", |ui, id| {
        ui.read(&id);
        ui.queue_refresh();
    });
    add("unread", |ui, id| {
        // Open, it would be read again at once.
        ui.close_if_open(&id);
        if let Err(error) = ui.client.mark_unread(&id) {
            ui.toast(&error.to_string());
        }
    });
    add("pin", |ui, id| {
        let pinned = ui.client.conversation(&id).is_ok_and(|conversation| conversation.pinned);
        if let Err(error) = ui.client.set_pinned(&id, !pinned) {
            ui.toast(&error.to_string());
        }
    });
    add("move-up", |ui, id| ui.step_pinned(&id, false));
    add("move-down", |ui, id| ui.step_pinned(&id, true));
    add("add-people", |ui, id| people::add_to(&ui, &id, || ()));
    add("rename", |ui, id| drop(glib::spawn_future_local(rename(ui, id))));
    add("picture", |ui, id| {
        glib::spawn_future_local(async move {
            match pictures::choose(&ui.window).await {
                Some(Ok(image)) => set_picture(&ui, id, Some(image.to_vec())).await,
                Some(Err(problem)) => ui.toast(&problem),
                None => {}
            }
        });
    });
    add("remove-picture", |ui, id| drop(glib::spawn_future_local(async move { set_picture(&ui, id, None).await })));
    add("leave", |ui, id| drop(glib::spawn_future_local(leave(ui, id))));
    add("forget", |ui, id| drop(glib::spawn_future_local(forget(ui, id))));
    add("block", |ui, id| drop(glib::spawn_future_local(block(ui, id))));
    add("unblock", |ui, id| {
        glib::spawn_future_local(async move {
            if let Some(person) = person(&ui, &id) {
                unblock(ui, person).await;
            }
        });
    });
    add("report", |ui, id| {
        glib::spawn_future_local(async move {
            let Some(person) = person(&ui, &id) else { return };
            match details::report(&ui, &ui.window, &person).await {
                None => {}
                Some(Ok(blocked)) => {
                    ui.toast("Report sent.");
                    if blocked {
                        ui.close_if_open(&id);
                    }
                }
                Some(Err(error)) => ui.toast(&error),
            }
        });
    });
    let muting = gio::SimpleAction::new("mute", Some(glib::VariantTy::INT64));
    let id = id.to_owned();
    muting.connect_activate(clone!(
        #[weak]
        ui,
        move |_, minutes| {
            if let Some(minutes) = minutes.and_then(|minutes| minutes.get()) {
                mute(&ui, &id, minutes);
            }
        }
    ));
    actions.add_action(&muting);
    actions
}

fn show(ui: &Rc<Ui>, id: &str, page: Page) {
    if let Some(view) = ui.view(id) {
        view.show_details(ui, page);
    }
}

/// Who a conversation with one person is with.
fn person(ui: &Ui, id: &str) -> Option<Person> {
    let conversation = ui.client.conversation(id).ok()?;
    (conversation.kind != ConversationKind::Group).then(|| conversation.members.into_iter().next())?
}

async fn rename(ui: Rc<Ui>, id: String) {
    let current = ui.client.conversation(&id).map(|conversation| conversation.title).unwrap_or_default();
    let name = dialogs::ask_text(
        &ui.window,
        "Rename Group",
        "Everyone in it sees the new name.",
        "Group name",
        &current,
        "Rename",
    );
    let Some(name) = name.await.filter(|name| *name != current) else { return };
    let client = ui.client.clone();
    if let Err(error) = rt::run(async move { client.rename_group(&id, &name).await }).await {
        ui.toast(&error.to_string());
    }
}

async fn set_picture(ui: &Rc<Ui>, id: String, image: Option<Vec<u8>>) {
    let (client, group) = (ui.client.clone(), id.clone());
    match rt::run(async move { client.set_group_picture(&group, image.as_deref(), "image/png").await }).await {
        Ok(()) => ui.picture_changed(&id),
        Err(error) => ui.toast(&format!("Couldn't change the group's picture: {error}")),
    }
}

async fn leave(ui: Rc<Ui>, id: String) {
    let title = ui.client.conversation(&id).map(|conversation| conversation.title).unwrap_or_default();
    let sure = dialogs::confirm(
        &ui.window,
        &format!("Leave {title}?"),
        "You won't get its messages any more. Someone in it can add you back.",
        "Leave",
    )
    .await;
    if !sure {
        return;
    }
    let (client, group) = (ui.client.clone(), id.clone());
    match rt::run(async move { client.leave(&group).await }).await {
        Ok(()) => ui.close_if_open(&id),
        Err(error) => ui.toast(&error.to_string()),
    }
}

/// Take a group that was left off the list.
async fn forget(ui: Rc<Ui>, id: String) {
    let title = ui.client.conversation(&id).map(|conversation| conversation.title).unwrap_or_default();
    let sure = dialogs::confirm(
        &ui.window,
        &format!("Delete {title}?"),
        "It goes from your list, with all its messages on this computer. The others keep theirs.",
        "Delete",
    )
    .await;
    if !sure {
        return;
    }
    match ui.client.forget(&id) {
        Ok(()) => ui.close_if_open(&id),
        Err(error) => ui.toast(&error.to_string()),
    }
}

async fn block(ui: Rc<Ui>, id: String) {
    let Some(person) = person(&ui, &id) else { return };
    let sure = dialogs::confirm(
        &ui.window,
        &format!("Block {}?", person.username),
        "They can't message or call you, and they aren't told. This chat goes from your list. You can unblock them in \
         Settings, under Blocked People.",
        "Block",
    )
    .await;
    if sure {
        block_person(&ui, &id, person).await;
    }
}

/// Block who that conversation is with, with a way to undo it. `false` if
/// it didn't work.
pub async fn block_person(ui: &Rc<Ui>, id: &str, person: Person) -> bool {
    let (client, user_id) = (ui.client.clone(), person.user_id.clone());
    if let Err(error) = rt::run(async move { client.block(&user_id).await }).await {
        ui.toast(&error.to_string());
        return false;
    }
    ui.close_if_open(id);
    let toast = adw::Toast::builder().title(format!("{} is blocked.", person.username)).button_label("Undo").build();
    toast.connect_button_clicked(clone!(
        #[weak]
        ui,
        move |_| drop(glib::spawn_future_local(unblock(ui, person.clone())))
    ));
    ui.add_toast(toast);
    true
}

pub async fn unblock(ui: Rc<Ui>, person: Person) {
    let client = ui.client.clone();
    match rt::run(async move { client.unblock(&person.user_id).await }).await {
        Ok(()) => ui.toast(&format!("{} is unblocked.", person.username)),
        Err(error) => ui.toast(&error.to_string()),
    }
}

fn mute(ui: &Ui, conversation_id: &str, minutes: i64) {
    let until = (minutes > 0).then(|| clock::now_ms() + minutes * 60_000);
    if let Err(error) = ui.client.set_muted(conversation_id, minutes != 0, until) {
        ui.toast(&error.to_string());
    }
}

/// "Muted until 9:30 PM", or just "Muted".
pub fn muted_note(conversation: &Conversation) -> String {
    match conversation.muted_until {
        Some(until) => format!("Muted until {}", clock::brief_ahead(until)),
        None => "Muted".to_owned(),
    }
}

/// Where the menu is: the header has the conversation open already.
#[derive(Clone, Copy, PartialEq)]
pub enum From {
    /// `narrow`: with what there's no room for as buttons.
    Header { narrow: bool },
    /// Where a pinned chat can go from its place.
    List { up: bool, down: bool },
}

pub fn menu(conversation: &Conversation, from: From) -> gio::Menu {
    let menu = gio::Menu::new();
    let section = |items: &[(&str, &str)]| {
        let part = gio::Menu::new();
        for (label, action) in items {
            part.append(Some(label), Some(&format!("conv.{action}")));
        }
        if part.n_items() > 0 {
            menu.append_section(None, &part);
        }
        part
    };
    let left = conversation.state == ConversationState::Left;
    match from {
        From::Header { narrow } => {
            if narrow {
                let call = (conversation.state == ConversationState::Active).then_some(("Video Call", "video"));
                section(&call.into_iter().chain([("Search in This Chat", "find")]).collect::<Vec<_>>());
            }
            section(&[("Details", "details"), ("Photos, Files and Links", "shared")]);
        }
        From::List { up, down } => {
            let mut items = Vec::new();
            if !left {
                items.push((if conversation.pinned { "Unpin" } else { "Pin to Top" }, "pin"));
            }
            for (can, label, action) in [(up, "Move Up", "move-up"), (down, "Move Down", "move-down")] {
                if can {
                    items.push((label, action));
                }
            }
            if conversation.unread > 0 || conversation.marked_unread {
                items.push(("Mark as Read", "read"));
            } else if !left {
                items.push(("Mark as Unread", "unread"));
            }
            items.push(("Details", "details"));
            section(&items);
        }
    }
    if !left {
        let quiet = gio::Menu::new();
        if matches!(from, From::Header { .. }) {
            quiet.append(Some(if conversation.pinned { "Unpin" } else { "Pin to Top" }), Some("conv.pin"));
        }
        if conversation.muted {
            quiet.append(Some("Unmute"), Some("conv.mute(int64 0)"));
        } else {
            let times = gio::Menu::new();
            for (label, minutes) in MUTE_FOR {
                times.append(Some(label), Some(&format!("conv.mute(int64 {minutes})")));
            }
            quiet.append_submenu(Some("Mute"), &times);
        }
        menu.append_section(None, &quiet);
    }
    match conversation.kind {
        ConversationKind::Group if left => section(&[("Delete Chat…", "forget")]),
        ConversationKind::Group => section(&[("Leave Group…", "leave")]),
        _ => section(&[("Block…", "block"), ("Report…", "report")]),
    };
    menu
}
