//! Small dialogs: questions, confirmations, about.

use adw::prelude::*;
use gtk::gdk;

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

/// Something picked to send, as the check before sending shows it.
pub struct Picked {
    pub name: String,
    pub picture: Option<gdk::Texture>,
}

/// Show what's about to be sent, with room for a caption. `None` if
/// cancelled, else the caption (maybe empty).
pub async fn confirm_send(parent: &impl IsA<gtk::Widget>, picked: &[Picked]) -> Option<String> {
    let column = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let pictures = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let tall = if picked.len() == 1 { 280 } else { 140 };
    for picture in picked.iter().filter_map(|item| item.picture.as_ref()) {
        // As tall as the rest, as wide as its shape says (within reason).
        let wide = (tall * picture.width() / picture.height().max(1)).clamp(40, 320);
        let shown = gtk::Picture::builder()
            .paintable(picture)
            .content_fit(gtk::ContentFit::Contain)
            .can_shrink(true)
            .width_request(wide)
            .height_request(tall)
            .build();
        pictures.append(&shown);
    }
    if pictures.first_child().is_some() {
        pictures.set_halign(gtk::Align::Center);
        let scroller = gtk::ScrolledWindow::builder()
            .child(&pictures)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .min_content_height(tall)
            .max_content_height(tall)
            .propagate_natural_width(true)
            .build();
        column.append(&scroller);
    }
    for item in picked.iter().filter(|item| item.picture.is_none()) {
        let label = gtk::Label::builder()
            .label(format!("📎 {}", item.name))
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            .build();
        column.append(&label);
    }
    let caption = gtk::Entry::builder().placeholder_text("Add a caption").activates_default(true).build();
    caption.update_property(&[gtk::accessible::Property::Label("Caption")]);
    column.append(&caption);
    let heading = match picked.len() {
        1 => "Send This?".to_owned(),
        count => format!("Send These {count}?"),
    };
    let dialog = adw::AlertDialog::new(Some(&heading), None);
    dialog.set_prefer_wide_layout(true);
    dialog.add_responses(&[("cancel", "Cancel"), ("send", "Send")]);
    dialog.set_response_appearance("send", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("send"));
    dialog.set_close_response("cancel");
    dialog.set_extra_child(Some(&column));
    caption.connect_map(|entry| {
        entry.grab_focus();
    });
    let response = dialog.choose_future(Some(parent)).await;
    (response == "send").then(|| caption.text().trim().to_owned())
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
