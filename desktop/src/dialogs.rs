//! Small dialogs: questions, confirmations, about.

use std::{cell::RefCell, collections::BTreeSet, rc::Rc};

use adw::prelude::*;
use gtk::glib::{self, clone};
use tether_core::Person;

use crate::{pictures, ui::Ui};

/// Ask for one line of text. `None` if cancelled or empty.
pub async fn ask_text(
    parent: &impl IsA<gtk::Widget>,
    heading: &str,
    body: &str,
    placeholder: &str,
    initial: &str,
    confirm: &str,
) -> Option<String> {
    let entry = gtk::Entry::builder().placeholder_text(placeholder).text(initial).activates_default(true).build();
    entry.update_property(&[gtk::accessible::Property::Label(placeholder)]);
    let dialog = adw::AlertDialog::new(Some(heading), Some(body).filter(|body| !body.is_empty()));
    dialog.add_responses(&[("cancel", "Cancel"), ("ok", confirm)]);
    dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("ok"));
    dialog.set_close_response("cancel");
    dialog.set_extra_child(Some(&entry));
    // Ready to type into once it's on screen (asking any earlier does nothing).
    entry.connect_map(|entry| {
        entry.grab_focus();
    });
    let response = dialog.choose_future(Some(parent)).await;
    let text = entry.text().trim().to_owned();
    (response == "ok" && !text.is_empty()).then_some(text)
}

/// People to tick, and a box for usernames that aren't among them.
struct Picker {
    root: gtk::Box,
    others: gtk::Entry,
    ticked: Rc<RefCell<BTreeSet<String>>>,
}

impl Picker {
    fn new(ui: &Rc<Ui>, known: Vec<Person>) -> Self {
        let ticked: Rc<RefCell<BTreeSet<String>>> = Rc::default();
        let root = gtk::Box::new(gtk::Orientation::Vertical, 12);
        if !known.is_empty() {
            let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
            list.add_css_class("boxed-list");
            for person in known {
                let tick = gtk::CheckButton::builder().valign(gtk::Align::Center).build();
                tick.add_css_class("selection-mode");
                let row = adw::ActionRow::builder()
                    .title(glib::markup_escape_text(&person.username))
                    .activatable_widget(&tick)
                    .build();
                row.add_prefix(&pictures::avatar(32, &person.username, ui.picture(&person.user_id).as_ref()));
                row.add_suffix(&tick);
                tick.connect_toggled(clone!(
                    #[strong]
                    ticked,
                    move |tick| {
                        if tick.is_active() {
                            ticked.borrow_mut().insert(person.username.clone());
                        } else {
                            ticked.borrow_mut().remove(&person.username);
                        }
                    }
                ));
                list.append(&row);
            }
            let scroller = gtk::ScrolledWindow::builder()
                .child(&list)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .propagate_natural_height(true)
                .max_content_height(260)
                .build();
            scroller.add_css_class("people-picker");
            root.append(&scroller);
        }
        let others = gtk::Entry::builder().placeholder_text("Other usernames").activates_default(true).build();
        others.update_property(&[gtk::accessible::Property::Label("Other usernames, separated by spaces")]);
        root.append(&others);
        Self { root, others, ticked }
    }

    fn chosen(&self) -> Vec<String> {
        let mut names = self.ticked.borrow().clone();
        let text = self.others.text().to_lowercase();
        let typed = text.split(|c: char| c.is_whitespace() || c == ',').map(|name| name.trim_start_matches('@'));
        names.extend(typed.filter(|name| !name.is_empty()).map(str::to_owned));
        names.into_iter().collect()
    }
}

/// Ask for a group's name and members.
pub async fn ask_group(ui: &Rc<Ui>, known: Vec<Person>) -> Option<(String, Vec<String>)> {
    let name = gtk::Entry::builder().placeholder_text("Group name").activates_default(true).build();
    name.update_property(&[gtk::accessible::Property::Label("Group name")]);
    let picker = Picker::new(ui, known);
    let fields = gtk::Box::new(gtk::Orientation::Vertical, 12);
    fields.append(&name);
    fields.append(&picker.root);
    let dialog = adw::AlertDialog::new(Some("New Group"), None);
    dialog.add_responses(&[("cancel", "Cancel"), ("ok", "Create")]);
    dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("ok"));
    dialog.set_close_response("cancel");
    dialog.set_extra_child(Some(&fields));
    // A group needs a name before it can be made.
    dialog.set_response_enabled("ok", false);
    name.connect_changed(clone!(
        #[weak]
        dialog,
        move |name| dialog.set_response_enabled("ok", !name.text().trim().is_empty())
    ));
    name.connect_map(|name| {
        name.grab_focus();
    });
    let response = dialog.choose_future(Some(&ui.window)).await;
    let name = name.text().trim().to_owned();
    (response == "ok" && !name.is_empty()).then(|| (name, picker.chosen()))
}

/// Ask who to add to a group. `None` if cancelled or nobody.
pub async fn ask_people(ui: &Rc<Ui>, known: Vec<Person>) -> Option<Vec<String>> {
    let picker = Picker::new(ui, known);
    let dialog = adw::AlertDialog::new(Some("Add People"), None);
    dialog.add_responses(&[("cancel", "Cancel"), ("ok", "Add")]);
    dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("ok"));
    dialog.set_close_response("cancel");
    dialog.set_extra_child(Some(&picker.root));
    let response = dialog.choose_future(Some(&ui.window)).await;
    let names = picker.chosen();
    (response == "ok" && !names.is_empty()).then_some(names)
}

/// A shortcut drawn as its keys: "Ctrl+K".
pub fn keys(shortcut: &str) -> gtk::Box {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    for key in shortcut.split('+') {
        let cap = gtk::Label::new(Some(key));
        cap.add_css_class("keycap");
        line.append(&cap);
    }
    line
}

pub fn shortcuts(parent: &impl IsA<gtk::Widget>) {
    let page = adw::PreferencesPage::new();
    for (title, rows) in [
        (
            "Chats",
            [
                ("Search", "Ctrl+K"),
                ("New chat", "Ctrl+N"),
                ("New group", "Ctrl+Shift+N"),
                ("Next chat", "Alt+↓"),
                ("Previous chat", "Alt+↑"),
            ]
            .as_slice(),
        ),
        (
            "Messages",
            &[
                ("Send", "Enter"),
                ("New line", "Shift+Enter"),
                ("Edit your last message", "↑"),
                ("Paste a picture or file", "Ctrl+V"),
                ("Select all messages", "Ctrl+A"),
            ],
        ),
        (
            "Calls",
            &[
                ("Mute or unmute", "Ctrl+M"),
                ("Deafen or undeafen", "Ctrl+Shift+M"),
                ("Camera on or off", "Ctrl+E"),
                ("Share your screen", "Ctrl+Shift+E"),
                ("Full screen", "F11"),
                ("Leave the call", "Ctrl+Shift+H"),
            ],
        ),
        ("Tether", &[("Your account", "Ctrl+,"), ("Close the window", "Ctrl+W"), ("Quit", "Ctrl+Q")]),
    ] {
        let group = adw::PreferencesGroup::builder().title(title).build();
        for (what, shortcut) in rows {
            let row = adw::ActionRow::builder().title(*what).build();
            let keys = keys(shortcut);
            keys.set_valign(gtk::Align::Center);
            row.add_suffix(&keys);
            group.add(&row);
        }
        page.add(&group);
    }
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&page));
    let dialog = adw::Dialog::builder()
        .title("Keyboard Shortcuts")
        .content_width(460)
        .content_height(620)
        .child(&toolbar)
        .build();
    dialog.present(Some(parent));
}

/// Ask before doing something. `true` to go ahead.
pub async fn confirm(parent: &impl IsA<gtk::Widget>, heading: &str, body: &str, action: &str) -> bool {
    let dialog = adw::AlertDialog::new(Some(heading), Some(body));
    dialog.add_responses(&[("cancel", "Cancel"), ("ok", action)]);
    dialog.set_response_appearance("ok", adw::ResponseAppearance::Destructive);
    dialog.set_close_response("cancel");
    dialog.choose_future(Some(parent)).await == "ok"
}

/// Ask before deleting the account, by having its username typed out.
pub async fn confirm_deletion(parent: &impl IsA<gtk::Widget>, username: &str) -> bool {
    let entry = gtk::Entry::builder().placeholder_text("Your username").activates_default(true).build();
    let heading = format!("Type {username} to delete your account");
    entry.update_property(&[gtk::accessible::Property::Label(&heading)]);
    let dialog = adw::AlertDialog::new(
        Some(&heading),
        Some(
            "This can't be undone. Your account, its backup and the files you sent are deleted from the server, all \
             your devices are signed out, and everything in Tether on this computer is erased. People keep the \
             messages you already sent them.",
        ),
    );
    dialog.add_responses(&[("cancel", "Cancel"), ("ok", "Delete Account")]);
    dialog.set_response_appearance("ok", adw::ResponseAppearance::Destructive);
    dialog.set_response_enabled("ok", false);
    dialog.set_default_response(Some("ok"));
    dialog.set_close_response("cancel");
    dialog.set_extra_child(Some(&entry));
    let username = username.to_owned();
    entry.connect_changed(clone!(
        #[weak]
        dialog,
        move |entry| dialog.set_response_enabled("ok", entry.text().trim().to_lowercase() == username)
    ));
    entry.connect_map(|entry| {
        entry.grab_focus();
    });
    dialog.choose_future(Some(parent)).await == "ok"
}

/// Show a new recovery key, once, until it's been saved.
pub async fn show_recovery_key(parent: &impl IsA<gtk::Widget>, key: &str) {
    let dialog = adw::AlertDialog::new(
        Some("Your Recovery Key"),
        Some(
            "Write it down, or keep it in a password manager: it's shown only this once. With it and your \
             username, anyone can take over your account, so keep it private.",
        ),
    );
    // Two lines of four groups, rather than wherever it happens to wrap.
    let groups: Vec<&str> = key.split('-').collect();
    let shown = groups.chunks(4).map(|line| line.join("-")).collect::<Vec<_>>().join("\n");
    let label = gtk::Label::builder().label(&shown).selectable(true).justify(gtk::Justification::Center).build();
    label.add_css_class("link-code");
    label.add_css_class("title-4");
    let copy = gtk::Button::builder().label("Copy").halign(gtk::Align::Center).build();
    copy.add_css_class("pill");
    let key = key.to_owned();
    copy.connect_clicked(move |button| {
        button.clipboard().set_text(&key);
        button.set_label("Copied");
    });
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.append(&label);
    content.append(&copy);
    dialog.set_extra_child(Some(&content));
    dialog.add_responses(&[("done", "I've Saved It")]);
    dialog.set_response_appearance("done", adw::ResponseAppearance::Suggested);
    dialog.set_close_response("done");
    // Not the key: a selectable label that starts focused shows up selected.
    dialog.set_focus(Some(&copy));
    dialog.choose_future(Some(parent)).await;
}

pub fn about(parent: &impl IsA<gtk::Widget>) {
    let dialog = adw::AboutDialog::builder()
        .application_name("Tether")
        .application_icon("tether-logo")
        .version(env!("CARGO_PKG_VERSION"))
        .comments("Private messages and calls, encrypted end to end.")
        .website("https://github.com/5TN1rcZRS79VAEFuUCRB/tether")
        .license_type(gtk::License::Agpl30Only)
        .build();
    dialog.present(Some(parent));
}
