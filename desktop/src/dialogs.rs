//! Small dialogs: questions, confirmations, about.

use std::{cell::Cell, rc::Rc, time::Duration};

use adw::prelude::*;
use gtk::{
    gdk, gio,
    glib::{self, clone},
};

use tether_core::Client;

use crate::{default_server, look, people, zoom::px};

/// Open a popover on a widget. It goes when the widget does: GTK would leave
/// it with a parent that's gone, and crash once it's closed.
pub fn open_on(popover: &gtk::Popover, parent: &gtk::Widget) {
    look::pops(popover);
    popover.set_parent(parent);
    let gone = Rc::new(Cell::new(Some(parent.connect_destroy(clone!(
        #[weak]
        popover,
        move |_| popover.unparent()
    )))));
    popover.connect_closed(move |popover| {
        // Unparent after any chosen action has run.
        glib::idle_add_local_once(clone!(
            #[weak]
            popover,
            #[strong]
            gone,
            move || {
                if let (Some(parent), Some(gone)) = (popover.parent(), gone.take()) {
                    parent.disconnect(gone);
                }
                popover.unparent();
            }
        ));
    });
    popover.popup();
}

/// While its menu is open a button doesn't say what it is: that would lie
/// over the menu's first entries.
pub fn hush_while_open(button: &gtk::MenuButton) {
    let pops = |button: &gtk::MenuButton| button.popover().iter().for_each(look::pops);
    pops(button);
    button.connect_popover_notify(pops);
    button.connect_active_notify(|button| button.set_has_tooltip(!button.is_active()));
}

/// What a widget's menu opens on: around the list it's in, as a chat's row is
/// replaced when a message comes in, and the menu would close.
fn menu_parent(widget: &gtk::Widget) -> gtk::Widget {
    let list = widget.ancestor(gtk::ScrolledWindow::static_type());
    // Others don't make a menu larger when a part of it opens.
    std::iter::successors(list, |above| above.parent())
        .find(|above| above.layout_manager().is_some())
        .unwrap_or_else(|| widget.clone())
}

/// A menu on a right click, a long press, or the Menu key; `menu` gives what
/// it says then, and puts its actions on the widget it's given.
pub fn add_context_menu(widget: &gtk::Widget, menu: impl Fn(&gtk::Widget) -> Option<gio::Menu> + 'static) {
    let widget = widget.clone();
    let popup = Rc::new(clone!(
        #[weak]
        widget,
        move |x: f64, y: f64| {
            let popover = gtk::PopoverMenu::from_model(None::<&gio::MenuModel>);
            let Some(menu) = menu(popover.upcast_ref()) else { return };
            popover.set_menu_model(Some(&menu));
            let parent = menu_parent(&widget);
            let Some(at) = widget.compute_point(&parent, &gtk::graphene::Point::new(x as f32, y as f32)) else {
                return;
            };
            popover.set_has_arrow(false);
            popover.set_halign(gtk::Align::Start);
            popover.set_pointing_to(Some(&gdk::Rectangle::new(at.x() as i32, at.y() as i32, 1, 1)));
            // The keyboard goes back to it, not to the list.
            popover.connect_closed(clone!(
                #[weak]
                widget,
                move |_| {
                    if widget.is_mapped() {
                        widget.grab_focus();
                    }
                }
            ));
            open_on(popover.upcast_ref(), &parent);
        }
    ));
    let click = gtk::GestureClick::builder()
        .button(gdk::BUTTON_SECONDARY)
        .propagation_phase(gtk::PropagationPhase::Capture)
        .build();
    click.connect_pressed(clone!(
        #[strong]
        popup,
        move |gesture, _, x, y| {
            gesture.set_state(gtk::EventSequenceState::Claimed);
            popup(x, y);
        }
    ));
    widget.add_controller(click);
    let hold = gtk::GestureLongPress::builder().touch_only(true).build();
    hold.connect_pressed(clone!(
        #[strong]
        popup,
        move |_, x, y| popup(x, y)
    ));
    widget.add_controller(hold);
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(clone!(
        #[weak]
        widget,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, state| {
            let menu_key =
                key == gdk::Key::Menu || (key == gdk::Key::F10 && state.contains(gdk::ModifierType::SHIFT_MASK));
            if !menu_key {
                return glib::Propagation::Proceed;
            }
            popup(f64::from(widget.width()) / 2.0, f64::from(widget.height()) / 2.0);
            glib::Propagation::Stop
        }
    ));
    widget.add_controller(keys);
}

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

/// Ask for a username, saying what it has to look like while it doesn't.
pub async fn ask_username(
    parent: &impl IsA<gtk::Widget>,
    heading: &str,
    body: &str,
    current: &str,
    confirm: &str,
) -> Option<String> {
    let row = adw::EntryRow::builder().title("Username").text(current).activates_default(true).build();
    row.set_input_hints(gtk::InputHints::LOWERCASE | gtk::InputHints::NO_SPELLCHECK);
    let rows = adw::PreferencesGroup::new();
    rows.add(&row);
    let rules = gtk::Label::builder()
        .label(people::USERNAMES)
        .wrap(true)
        .xalign(0.0)
        .margin_top(px(8))
        .margin_start(px(12))
        .css_classes(["caption", "dim-label"])
        .build();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.append(&rows);
    content.append(&rules);
    let dialog = adw::AlertDialog::new(Some(heading), Some(body));
    dialog.add_responses(&[("cancel", "Cancel"), ("ok", confirm)]);
    dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("ok"));
    dialog.set_close_response("cancel");
    dialog.set_response_enabled("ok", false);
    dialog.set_extra_child(Some(&content));
    let current = current.to_owned();
    row.connect_changed(clone!(
        #[weak]
        dialog,
        move |row| {
            let wanted = people::username(&row.text());
            dialog.set_response_enabled("ok", wanted.as_ref().is_some_and(|wanted| *wanted != current));
        }
    ));
    row.connect_map(|row| {
        row.grab_focus();
    });
    let response = dialog.choose_future(Some(parent)).await;
    (response == "ok").then(|| people::username(&row.text())).flatten()
}

/// The code a new device shows, which lets it into this account.
pub async fn ask_link_code(parent: &impl IsA<gtk::Widget>, client: &Client) -> Option<String> {
    let entry = gtk::Entry::builder()
        .placeholder_text("0000-0000-0000")
        .max_length(14)
        .input_purpose(gtk::InputPurpose::Digits)
        .activates_default(true)
        .halign(gtk::Align::Center)
        .width_chars(16)
        .css_classes(["link-entry"])
        .build();
    gtk::prelude::EntryExt::set_alignment(&entry, 0.5);
    entry.update_property(&[gtk::accessible::Property::Label("Code")]);
    let dialog = adw::AlertDialog::new(
        Some("Link a Device"),
        Some(&format!(
            "{}\n\nOnly do this for your own devices: they can read your messages.",
            client.how_to_link(&default_server())
        )),
    );
    dialog.add_responses(&[("cancel", "Cancel"), ("ok", "Link")]);
    dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("ok"));
    dialog.set_close_response("cancel");
    dialog.set_response_enabled("ok", false);
    dialog.set_extra_child(Some(&entry));
    entry.connect_changed(clone!(
        #[weak]
        dialog,
        move |entry| {
            let typed = entry.text();
            let shown = grouped(&typed);
            dialog.set_response_enabled("ok", shown.len() == 14);
            if shown != typed {
                // Not from inside its own change, and with the cursor after
                // as many digits as before.
                let digits = typed.chars().take(entry.position() as usize).filter(char::is_ascii_digit).count();
                let entry = entry.clone();
                glib::idle_add_local_once(move || {
                    entry.set_text(&shown);
                    entry.set_position((digits + digits.saturating_sub(1) / 4) as i32);
                });
            }
        }
    ));
    entry.connect_map(|entry| {
        entry.grab_focus();
    });
    let response = dialog.choose_future(Some(parent)).await;
    (response == "ok").then(|| entry.text().to_string())
}

/// A code in groups of four digits: "1234-5678-9012".
fn grouped(typed: &str) -> String {
    let digits: Vec<char> = typed.chars().filter(char::is_ascii_digit).take(12).collect();
    digits.chunks(4).map(|group| group.iter().collect::<String>()).collect::<Vec<_>>().join("-")
}

/// A shortcut drawn as its keys: "Ctrl+K".
pub fn keys(shortcut: &str) -> gtk::Box {
    let line = gtk::Box::new(gtk::Orientation::Horizontal, px(4));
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
                ("Search chats and messages", "Ctrl+K"),
                ("New chat", "Ctrl+N"),
                ("New group", "Ctrl+Shift+N"),
                ("Next chat", "Alt+↓"),
                ("Previous chat", "Alt+↑"),
                ("One of the first nine chats", "Ctrl+1–9"),
            ]
            .as_slice(),
        ),
        (
            "Messages",
            &[
                ("Send", "Enter"),
                ("New line", "Shift+Enter"),
                ("Search in this chat", "Ctrl+F"),
                ("Edit your last message", "↑"),
                ("Insert an emoji", "Ctrl+."),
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
        ("Tether", &[("Settings", "Ctrl+,"), ("Close the window", "Ctrl+W"), ("Quit", "Ctrl+Q")]),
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
        .content_width(px(460))
        .content_height(px(620))
        .child(&toolbar)
        .build();
    dialog.present(Some(parent));
}

/// A toast with these words as they are: names can have a "<" or "&" in them.
pub fn toast(text: &str) -> adw::Toast {
    adw::Toast::builder().title(text).use_markup(false).build()
}

/// Something to know, with nothing to decide.
pub fn tell(parent: &impl IsA<gtk::Widget>, heading: &str, body: &str) {
    let dialog = adw::AlertDialog::new(Some(heading), Some(body));
    dialog.add_response("ok", "OK");
    dialog.set_default_response(Some("ok"));
    dialog.set_close_response("ok");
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

pub fn children(widget: &gtk::Widget) -> impl Iterator<Item = gtk::Widget> + use<> {
    std::iter::successors(widget.first_child(), gtk::Widget::next_sibling)
}

/// The parts in there that scroll.
pub fn viewports(within: &gtk::Widget) -> Vec<gtk::Viewport> {
    let here = within.downcast_ref::<gtk::Viewport>().cloned();
    here.into_iter().chain(children(within).flat_map(|child| viewports(&child))).collect()
}

/// Give something in there the keyboard without scrolling to it, for when
/// the person didn't ask to go anywhere.
pub fn focus_quietly(within: &impl IsA<gtk::Widget>, focus: impl FnOnce()) {
    let viewports = viewports(within.upcast_ref());
    viewports.iter().for_each(|viewport| viewport.set_scroll_to_focus(false));
    focus();
    // Not at once: they only get to it with the next frame.
    glib::timeout_add_local_once(Duration::from_millis(200), move || {
        viewports.iter().for_each(|viewport| viewport.set_scroll_to_focus(true));
    });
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
    let content = gtk::Box::new(gtk::Orientation::Vertical, px(12));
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
    dialog.add_legal_section(
        "Bricolage Grotesque, the typeface",
        Some("© The Bricolage Grotesque Project Authors"),
        gtk::License::Custom,
        Some("<a href=\"https://openfontlicense.org\">SIL Open Font License 1.1</a>"),
    );
    dialog.add_legal_section(
        "Lucide, the small signs",
        Some("© Lucide Contributors, and for some of them © Cole Bemis"),
        gtk::License::Custom,
        Some("<a href=\"https://lucide.dev/license\">ISC License, and MIT for those from Feather</a>"),
    );
    dialog.add_legal_section(
        "Emojibase, the names of the emojis",
        Some("© 2017-2019 Miles Johnson"),
        gtk::License::MitX11,
        None,
    );
    dialog.add_legal_section(
        "DeepFilterNet, the noise removal",
        Some("© 2021 Hendrik Schröter"),
        gtk::License::MitX11,
        None,
    );
    dialog.present(Some(parent));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_shown_in_groups() {
        assert_eq!(grouped(""), "");
        assert_eq!(grouped("1234"), "1234");
        assert_eq!(grouped("12345"), "1234-5");
        assert_eq!(grouped("1234 5678 9012 34"), "1234-5678-9012");
    }
}
