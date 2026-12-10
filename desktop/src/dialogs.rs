//! Small dialogs: questions, confirmations, about.

use adw::prelude::*;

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

/// Ask for a group's name and members.
pub async fn ask_group(parent: &impl IsA<gtk::Widget>) -> Option<(String, Vec<String>)> {
    let name = gtk::Entry::builder().placeholder_text("Group name").activates_default(true).build();
    let people =
        gtk::Entry::builder().placeholder_text("Usernames, separated by spaces").activates_default(true).build();
    name.update_property(&[gtk::accessible::Property::Label("Group name")]);
    people.update_property(&[gtk::accessible::Property::Label("Usernames")]);
    let fields = gtk::Box::new(gtk::Orientation::Vertical, 8);
    fields.append(&name);
    fields.append(&people);
    let dialog = adw::AlertDialog::new(Some("New Group"), None);
    dialog.add_responses(&[("cancel", "Cancel"), ("ok", "Create")]);
    dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("ok"));
    dialog.set_close_response("cancel");
    dialog.set_extra_child(Some(&fields));
    let response = dialog.choose_future(Some(parent)).await;
    let usernames: Vec<String> = people
        .text()
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|name| !name.is_empty())
        .map(|name| name.trim_start_matches('@').to_owned())
        .collect();
    let name = name.text().trim().to_owned();
    (response == "ok" && !name.is_empty()).then_some((name, usernames))
}

/// Ask before doing something. `true` to go ahead.
pub async fn confirm(parent: &impl IsA<gtk::Widget>, heading: &str, body: &str, action: &str) -> bool {
    let dialog = adw::AlertDialog::new(Some(heading), Some(body));
    dialog.add_responses(&[("cancel", "Cancel"), ("ok", action)]);
    dialog.set_response_appearance("ok", adw::ResponseAppearance::Destructive);
    dialog.set_close_response("cancel");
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
        .application_icon("security-high-symbolic")
        .version(env!("CARGO_PKG_VERSION"))
        .comments("Private messages and calls, encrypted end to end.")
        .website("https://github.com/5TN1rcZRS79VAEFuUCRB/tether")
        .license_type(gtk::License::Agpl30Only)
        .build();
    dialog.present(Some(parent));
}
