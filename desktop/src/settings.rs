//! Settings: your account, what notifies you, and how calls hear you.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use adw::prelude::*;
use gtk::{
    gio,
    glib::{self, clone},
};

use crate::{autostart, dialogs, microphone, notify, people, pictures, rt, ui::Ui};

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Account,
    Notifications,
    Microphone,
}

impl Page {
    fn name(self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::Notifications => "notifications",
            Self::Microphone => "microphone",
        }
    }
}

const PRIVACY: &str = "https://github.com/5TN1rcZRS79VAEFuUCRB/tether/blob/main/PRIVACY.md";
const TERMS: &str = "https://github.com/5TN1rcZRS79VAEFuUCRB/tether/blob/main/TERMS.md";

pub fn show(ui: &Rc<Ui>, open: Page) {
    let dialog = adw::PreferencesDialog::builder()
        .title("Settings")
        .content_width(560)
        .content_height(680)
        .search_enabled(true)
        .build();
    let calls = ui.calls.clone();
    for (page, title, icon, content) in [
        (Page::Account, "Account", "avatar-default-symbolic", account(ui, &dialog)),
        (Page::Notifications, "Notifications", "preferences-system-notifications-symbolic", notify::settings_page(ui)),
        (
            Page::Microphone,
            "Microphone",
            "audio-input-microphone-symbolic",
            microphone::page(move |change| calls.microphone_changed(change)),
        ),
    ] {
        content.set_title(title);
        content.set_icon_name(Some(icon));
        content.set_name(Some(page.name()));
        dialog.add(&content);
    }
    dialog.set_visible_page_name(open.name());
    dialog.present(Some(&ui.window));
}

/// A row to press, with an icon.
fn row(title: &str, icon: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(title).activatable(true).build();
    row.add_prefix(&gtk::Image::from_icon_name(icon));
    row
}

fn onward(row: &adw::ActionRow) {
    row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
}

fn say(dialog: &adw::PreferencesDialog, text: &str) {
    tracing::info!(text, "toast");
    dialog.add_toast(adw::Toast::new(text));
}

fn account(ui: &Rc<Ui>, dialog: &adw::PreferencesDialog) -> adw::PreferencesPage {
    let account = ui.client.account();
    let page = adw::PreferencesPage::new();

    // A group of its own: a group puts its rows before anything else in it.
    let picture = adw::PreferencesGroup::new();
    picture.add(&portrait(ui, dialog, &account.user_id, &account.username));
    page.add(&picture);

    let you = adw::PreferencesGroup::new();
    let username = row("Username", "avatar-default-symbolic");
    username.set_subtitle(&ui.client.username());
    username.add_suffix(&gtk::Image::from_icon_name("document-edit-symbolic"));
    username.set_tooltip_text(Some("Change Username"));
    username.connect_activated(clone!(
        #[weak]
        ui,
        #[weak]
        dialog,
        move |row| {
            let row = row.clone();
            glib::spawn_future_local(async move { change_username(ui, dialog, row).await });
        }
    ));
    you.add(&username);
    page.add(&you);

    page.add(&recovery(ui, dialog));

    let devices = adw::PreferencesGroup::builder().title("Devices").build();
    let link = row("Link a Device", "phone-symbolic");
    link.set_subtitle("Use Tether on your phone or another computer too");
    link.set_action_name(Some("app.link-device"));
    onward(&link);
    devices.add(&link);
    let start = adw::SwitchRow::builder()
        .title("Start When You Log In")
        .subtitle("In the background, so messages and calls reach you")
        .active(autostart::enabled())
        .build();
    start.connect_active_notify(clone!(
        #[weak]
        dialog,
        move |row| {
            if row.is_active() != autostart::enabled()
                && let Err(error) = autostart::set(row.is_active())
            {
                say(&dialog, &format!("Couldn't change that: {error:#}"));
                row.set_active(autostart::enabled());
            }
        }
    ));
    devices.add(&start);
    page.add(&devices);

    let privacy = adw::PreferencesGroup::builder().title("Privacy").build();
    let blocked = row("Blocked People", "action-unavailable-symbolic");
    onward(&blocked);
    blocked.connect_activated(clone!(
        #[weak]
        ui,
        #[weak]
        dialog,
        move |_| dialog.push_subpage(&blocked_page(&ui, &dialog))
    ));
    privacy.add(&blocked);
    for (title, icon, address) in
        [("Privacy Policy", "security-high-symbolic", PRIVACY), ("Terms of Use", "text-x-generic-symbolic", TERMS)]
    {
        let row = row(title, icon);
        row.add_suffix(&gtk::Image::from_icon_name("adw-external-link-symbolic"));
        row.connect_activated(clone!(
            #[weak]
            ui,
            move |_| gtk::UriLauncher::new(address).launch(Some(&ui.window), gio::Cancellable::NONE, |_| {})
        ));
        privacy.add(&row);
    }
    page.add(&privacy);

    let end = adw::PreferencesGroup::new();
    let delete = row("Delete Account…", "user-trash-symbolic");
    delete.add_css_class("danger");
    delete.connect_activated(clone!(
        #[weak]
        ui,
        #[weak]
        dialog,
        move |row| {
            let row = row.clone();
            glib::spawn_future_local(async move {
                let username = ui.client.username();
                if !dialogs::confirm_deletion(&dialog, &username).await {
                    return;
                }
                row.set_sensitive(false);
                if let Err(error) = ui.delete_account(username).await {
                    row.set_sensitive(true);
                    say(&dialog, &format!("Couldn't delete your account: {error}"));
                }
            });
        }
    ));
    end.add(&delete);
    let server = account.server_url.split_once("://").map_or(account.server_url.as_str(), |(_, rest)| rest);
    let about = gtk::Label::builder()
        .label(format!("Tether {} · {server}\nThis device: {}", env!("CARGO_PKG_VERSION"), account.device_id))
        .selectable(true)
        .can_focus(false)
        .wrap(true)
        .justify(gtk::Justification::Center)
        .margin_top(18)
        .css_classes(["dim-label", "caption"])
        .build();
    end.add(&about);
    page.add(&end);
    page
}

/// Your picture, which a click changes.
fn portrait(ui: &Rc<Ui>, dialog: &adw::PreferencesDialog, me: &str, username: &str) -> gtk::Widget {
    let avatar = pictures::avatar(112, username, ui.picture(me).as_ref());
    let badge = gtk::Image::builder()
        .icon_name("camera-photo-symbolic")
        .halign(gtk::Align::End)
        .valign(gtk::Align::End)
        .css_classes(["picture-badge"])
        .build();
    let over = gtk::Overlay::builder().child(&avatar).build();
    over.add_overlay(&badge);
    let choose = gtk::Button::builder()
        .child(&over)
        .tooltip_text("Choose Picture…")
        .halign(gtk::Align::Center)
        .css_classes(["flat", "circular", "picture-button"])
        .build();
    let remove = gtk::Button::builder().label("Remove Picture").halign(gtk::Align::Center).build();
    remove.add_css_class("flat");
    remove.set_visible(avatar.custom_image().is_some());
    let note = gtk::Label::builder()
        .label("Only the people you talk to can see your picture: it's end-to-end encrypted.")
        .wrap(true)
        .justify(gtk::Justification::Center)
        .css_classes(["dim-label", "caption"])
        .build();
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).margin_bottom(18).build();
    column.append(&choose);
    column.append(&note);
    column.append(&remove);

    // Set (Some) or remove (None) the picture, then show the result.
    let me = me.to_owned();
    let apply = Rc::new(clone!(
        #[weak]
        ui,
        #[weak]
        dialog,
        #[weak]
        avatar,
        #[weak]
        remove,
        #[weak]
        column,
        move |image: Option<glib::Bytes>| {
            let me = me.clone();
            glib::spawn_future_local(async move {
                column.set_sensitive(false);
                let client = ui.client.clone();
                let bytes = image.map(|image| image.to_vec());
                let result = rt::run(async move { client.set_picture(bytes.as_deref(), "image/png").await }).await;
                column.set_sensitive(true);
                match result {
                    Ok(()) => {
                        ui.picture_changed(&me);
                        let picture = ui.picture(&me);
                        avatar.set_custom_image(picture.as_ref());
                        remove.set_visible(picture.is_some());
                    }
                    Err(error) => say(&dialog, &format!("Couldn't change your picture: {error}")),
                }
            });
        }
    ));
    choose.connect_clicked(clone!(
        #[weak]
        ui,
        #[weak]
        dialog,
        #[strong]
        apply,
        move |_| {
            let apply = apply.clone();
            glib::spawn_future_local(async move {
                match pictures::choose(&ui.window).await {
                    Some(Ok(image)) => apply(Some(image)),
                    Some(Err(problem)) => say(&dialog, &problem),
                    None => {}
                }
            });
        }
    ));
    remove.connect_clicked(move |_| apply(None));
    column.upcast()
}

async fn change_username(ui: Rc<Ui>, dialog: adw::PreferencesDialog, row: adw::ActionRow) {
    let current = ui.client.username();
    let wanted = dialogs::ask_username(
        &dialog,
        "Change Username",
        "Everyone you talk to will see the new one. Your old username stays reserved for you for 30 days, and you can \
         change it once a week.",
        &current,
        "Change",
    )
    .await;
    let Some(wanted) = wanted.filter(|wanted| *wanted != current) else { return };
    let client = ui.client.clone();
    match rt::run(async move { client.change_username(&wanted).await }).await {
        Ok(()) => {
            row.set_subtitle(&ui.client.username());
            say(&dialog, "Username changed.");
        }
        Err(error) => say(&dialog, &error.to_string()),
    }
}

/// Set a recovery key up, replace it, or turn it off.
fn recovery(ui: &Rc<Ui>, dialog: &adw::PreferencesDialog) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title("Recovery Key").build();
    let status = adw::ActionRow::builder().title("Checking…").build();
    let icon = gtk::Image::from_icon_name("dialog-password-symbolic");
    status.add_prefix(&icon);
    group.add(&status);
    let set_up = adw::ButtonRow::builder().title("Set Up Recovery Key…").sensitive(false).build();
    group.add(&set_up);
    let turn_off = adw::ButtonRow::builder().title("Turn Off…").visible(false).build();
    turn_off.add_css_class("destructive-action");
    group.add(&turn_off);

    let enabled = Rc::new(Cell::new(false));
    let show = Rc::new(clone!(
        #[weak]
        status,
        #[weak]
        set_up,
        #[weak]
        turn_off,
        #[strong]
        enabled,
        move |on: bool| {
            enabled.set(on);
            status.set_title(if on { "On" } else { "Off" });
            status.set_subtitle(if on {
                "If you lose all your devices, your username and this key bring back your account and chats on a new one."
            } else {
                "If you lose every device with Tether on it, your account and chats are gone. A recovery key brings \
                 them back on a new one."
            });
            set_up.set_title(if on { "Make a New Recovery Key…" } else { "Set Up Recovery Key…" });
            if on {
                set_up.remove_css_class("suggested-action");
            } else {
                set_up.add_css_class("suggested-action");
            }
            set_up.set_sensitive(true);
            turn_off.set_visible(on);
            turn_off.set_sensitive(true);
        }
    ));
    glib::spawn_future_local(clone!(
        #[weak]
        ui,
        #[weak]
        status,
        #[strong]
        show,
        async move {
            let client = ui.client.clone();
            match rt::run(async move { client.recovery_enabled().await }).await {
                Ok(on) => show(on),
                Err(error) => {
                    status.set_title("Couldn't check");
                    status.set_subtitle(&glib::markup_escape_text(&error.to_string()));
                }
            }
        }
    ));
    set_up.connect_activated(clone!(
        #[weak]
        ui,
        #[weak]
        dialog,
        #[strong]
        show,
        move |button| {
            let (show, button, replacing) = (show.clone(), button.clone(), enabled.get());
            glib::spawn_future_local(async move {
                if replacing
                    && !dialogs::confirm(
                        &dialog,
                        "Make a New Recovery Key?",
                        "Your current recovery key stops working.",
                        "Make New Key",
                    )
                    .await
                {
                    return;
                }
                button.set_sensitive(false);
                let client = ui.client.clone();
                match rt::run(async move { client.set_up_recovery().await }).await {
                    Ok(key) => {
                        show(true);
                        dialogs::show_recovery_key(&dialog, &key).await;
                    }
                    Err(error) => {
                        button.set_sensitive(true);
                        say(&dialog, &format!("Couldn't set up a recovery key: {error}"));
                    }
                }
            });
        }
    ));
    turn_off.connect_activated(clone!(
        #[weak]
        ui,
        #[weak]
        dialog,
        move |button| {
            let (show, button) = (show.clone(), button.clone());
            glib::spawn_future_local(async move {
                if !dialogs::confirm(
                    &dialog,
                    "Turn Off the Recovery Key?",
                    "If you then lose every device with Tether on it, your account and chats can't be brought back.",
                    "Turn Off",
                )
                .await
                {
                    return;
                }
                button.set_sensitive(false);
                let client = ui.client.clone();
                match rt::run(async move { client.turn_off_recovery().await }).await {
                    Ok(()) => show(false),
                    Err(error) => {
                        button.set_sensitive(true);
                        say(&dialog, &format!("Couldn't turn it off: {error}"));
                    }
                }
            });
        }
    ));
    group
}

/// Who's blocked, and letting them back in.
fn blocked_page(ui: &Rc<Ui>, dialog: &adw::PreferencesDialog) -> adw::NavigationPage {
    let group = adw::PreferencesGroup::new();
    let page = adw::PreferencesPage::new();
    page.add(&group);
    let nobody = adw::StatusPage::builder()
        .icon_name("action-unavailable-symbolic")
        .title("Nobody's Blocked")
        .description("People you block can't message or call you, and they aren't told.")
        .build();
    let stack = gtk::Stack::new();
    stack.add_named(&page, Some("some"));
    stack.add_named(&nobody, Some("none"));
    let blocked = ui.client.blocked().unwrap_or_default();
    stack.set_visible_child_name(if blocked.is_empty() { "none" } else { "some" });
    let left = Rc::new(RefCell::new(blocked.len()));
    group.set_description(Some(
        "They can't message or call you, and they aren't told. Your chats are kept, out of sight.",
    ));
    for person in blocked {
        let row = people::row(&person.username, ui.picture(&person.user_id).as_ref());
        let unblock = gtk::Button::builder().label("Unblock").valign(gtk::Align::Center).build();
        row.add_suffix(&unblock);
        group.add(&row);
        unblock.connect_clicked(clone!(
            #[weak]
            ui,
            #[weak]
            dialog,
            #[weak]
            row,
            #[weak]
            stack,
            #[strong]
            left,
            move |button| {
                let (button, left, client, id) =
                    (button.clone(), left.clone(), ui.client.clone(), person.user_id.clone());
                button.set_sensitive(false);
                let name = person.username.clone();
                glib::spawn_future_local(async move {
                    match rt::run(async move { client.unblock(&id).await }).await {
                        Ok(()) => {
                            row.set_visible(false);
                            left.replace_with(|left| *left - 1);
                            if *left.borrow() == 0 {
                                stack.set_visible_child_name("none");
                            }
                            say(&dialog, &format!("{name} can message you again."));
                        }
                        Err(error) => {
                            button.set_sensitive(true);
                            say(&dialog, &error.to_string());
                        }
                    }
                });
            }
        ));
    }
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&stack));
    adw::NavigationPage::builder().title("Blocked People").child(&toolbar).build()
}
