//! Settings: your account, how Tether looks, what notifies you, and how calls
//! hear you and you hear them.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use adw::prelude::*;
use gtk::{
    gio,
    glib::{self, clone},
};

use tether_core::{Client, Device, Event, server_name};
use tokio::sync::broadcast::error::RecvError;

use crate::{
    autostart, call, clock, default_server, devices, dialogs, emojis, look, microphone, notify, people, pictures, rt,
    ui::Ui, zoom::px,
};

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Account,
    Look,
    Notifications,
    Calls,
}

impl Page {
    fn name(self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::Look => "look",
            Self::Notifications => "notifications",
            Self::Calls => "calls",
        }
    }
}

const PRIVACY: &str = "https://github.com/5TN1rcZRS79VAEFuUCRB/tether/blob/main/PRIVACY.md";
const TERMS: &str = "https://github.com/5TN1rcZRS79VAEFuUCRB/tether/blob/main/TERMS.md";

/// The window: what there is on the left (above, in a narrow one), and beside
/// it what can be set.
pub fn show(ui: &Rc<Ui>, open: Page) {
    let dialog = adw::Dialog::builder()
        .title("Settings")
        .content_width(px(700))
        .content_height(px(600))
        // Without a least size it couldn't tell when it's narrow.
        .width_request(px(320))
        .height_request(px(280))
        .build();
    dialog.add_css_class("settings");
    let title = gtk::Label::builder().xalign(0.0).hexpand(true).css_classes(["settings-title"]).build();
    let close = gtk::Button::builder()
        .icon_name("window-close-symbolic")
        .tooltip_text("Close")
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    close.connect_clicked(clone!(
        #[weak]
        dialog,
        move |_| {
            dialog.close();
        }
    ));
    let top = gtk::Box::new(gtk::Orientation::Horizontal, px(8));
    top.add_css_class("settings-top");
    top.append(&title);
    top.append(&close);
    let pages = gtk::Stack::builder().vexpand(true).hexpand(true).build();
    let right = gtk::Box::new(gtk::Orientation::Vertical, 0);
    right.append(&top);
    right.append(&pages);
    // One page goes as the next one comes, with what it's called.
    let right = look::Melts::new(&right);

    let list = gtk::Box::new(gtk::Orientation::Vertical, px(2));
    list.add_css_class("settings-list");
    let mut tabs: Vec<gtk::ToggleButton> = Vec::new();
    for (page, name, icon, content) in [
        (Page::Account, "You", "avatar-default-symbolic", account(ui, &dialog).upcast::<gtk::Widget>()),
        (Page::Look, "Look", "applications-graphics-symbolic", look::settings_page().upcast()),
        (Page::Calls, "Calls", "audio-headphones-symbolic", calls(ui).upcast()),
        (
            Page::Notifications,
            "Notifications",
            "preferences-system-notifications-symbolic",
            notify::settings_page(ui).upcast(),
        ),
    ] {
        pages.add_named(&content, Some(page.name()));
        let inside = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
        inside.append(&gtk::Image::from_icon_name(icon));
        inside.append(&gtk::Label::builder().label(name).ellipsize(gtk::pango::EllipsizeMode::End).build());
        let tab = gtk::ToggleButton::builder().child(&inside).css_classes(["flat"]).build();
        tab.set_group(tabs.first());
        tab.connect_active_notify(clone!(
            #[weak]
            right,
            #[weak]
            pages,
            #[weak]
            title,
            move |tab| {
                if tab.is_active() {
                    right.turn();
                    pages.set_visible_child_name(page.name());
                    title.set_label(name);
                }
            }
        ));
        tab.set_active(page == open);
        list.append(&tab);
        tabs.push(tab);
    }
    let both = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    both.append(&list);
    both.append(&right);

    let narrow = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
        adw::BreakpointConditionLengthType::MaxWidth,
        580.0,
        adw::LengthUnit::Sp,
    ));
    let arrange = Rc::new(clone!(
        #[weak]
        both,
        #[weak]
        list,
        move |narrow: bool| {
            let (outside, inside) = if narrow {
                (gtk::Orientation::Vertical, gtk::Orientation::Horizontal)
            } else {
                (gtk::Orientation::Horizontal, gtk::Orientation::Vertical)
            };
            both.set_orientation(outside);
            list.set_orientation(inside);
            list.set_homogeneous(narrow);
            if narrow {
                list.add_css_class("narrow");
            } else {
                list.remove_css_class("narrow");
            }
            for tab in &tabs {
                if let Some(inside) = tab.child().and_downcast::<gtk::Box>() {
                    inside.set_orientation(outside);
                    inside.set_spacing(if narrow { px(3) } else { px(10) });
                }
            }
        }
    ));
    narrow.connect_apply(clone!(
        #[strong]
        arrange,
        move |_| arrange(true)
    ));
    narrow.connect_unapply(move |_| arrange(false));
    dialog.add_breakpoint(narrow);

    let all = adw::NavigationView::new();
    all.add(&adw::NavigationPage::builder().title("Settings").child(&both).build());
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&all));
    dialog.set_child(Some(&toasts));
    dialog.present(Some(&ui.window));
}

/// What belongs to calls. It comes once it's known which microphones and
/// speakers there are.
fn calls(ui: &Rc<Ui>) -> look::Melts {
    let place = look::Melts::new(&gtk::Box::new(gtk::Orientation::Vertical, 0));
    glib::spawn_future_local(clone!(
        #[strong]
        ui,
        #[weak]
        place,
        async move {
            let there = gio::spawn_blocking(devices::Devices::now).await.unwrap_or_default();
            let calls = ui.calls.clone();
            let page = microphone::page(there, move |change| calls.sound_changed(change));
            page.add(&call::keys::group(&ui));
            place.show(&page);
        }
    ));
    place
}

/// Another page over the ones of the settings, with a way back.
fn push(dialog: &adw::Dialog, page: &adw::NavigationPage) {
    let toasts = dialog.child().and_downcast::<adw::ToastOverlay>();
    if let Some(all) = toasts.and_then(|toasts| toasts.child()).and_downcast::<adw::NavigationView>() {
        all.push(page);
    }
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

fn say(dialog: &adw::Dialog, text: &str) {
    tracing::info!(text, "toast");
    if let Some(toasts) = dialog.child().and_downcast::<adw::ToastOverlay>() {
        toasts.add_toast(dialogs::toast(text));
    }
}

/// What you're called, and on which server, if it isn't Tether's own.
fn called(client: &Client) -> String {
    match client.other_server(&default_server()) {
        Some(server) => format!("{} on {}", client.username(), glib::markup_escape_text(server)),
        None => client.username(),
    }
}

fn account(ui: &Rc<Ui>, dialog: &adw::Dialog) -> adw::PreferencesPage {
    let account = ui.client.account();
    let page = adw::PreferencesPage::new();

    // A group of its own: a group puts its rows before anything else in it.
    let picture = adw::PreferencesGroup::new();
    picture.add(&portrait(ui, dialog, &account.user_id, &account.username));
    page.add(&picture);

    let you = adw::PreferencesGroup::new();
    let username = row("Username", "avatar-default-symbolic");
    username.set_subtitle(&called(&ui.client));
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
    let own = row("Your Emojis", "emoji-own-symbolic");
    own.set_subtitle("Pictures and GIFs you can use like any emoji");
    onward(&own);
    own.connect_activated(clone!(
        #[weak]
        ui,
        #[weak]
        dialog,
        move |_| push(&dialog, &emojis::page(&ui, &dialog))
    ));
    you.add(&own);
    page.add(&you);

    page.add(&recovery(ui, dialog));

    let sign_out = row("Sign Out…", "system-log-out-symbolic");
    // Until it's known how many devices there are.
    sign_out.set_visible(false);
    let devices = Devices::new(ui, dialog, &sign_out);
    page.add(&devices.group);

    let computer = adw::PreferencesGroup::new();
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
    computer.add(&start);
    page.add(&computer);

    let privacy = adw::PreferencesGroup::builder().title("Privacy").build();
    let blocked = row("Blocked People", "action-unavailable-symbolic");
    onward(&blocked);
    blocked.connect_activated(clone!(
        #[weak]
        ui,
        #[weak]
        dialog,
        move |_| push(&dialog, &blocked_page(&ui, &dialog))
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
    end.add(&sign_out);
    sign_out.connect_activated(move |row| {
        glib::spawn_future_local(devices.clone().sign_out(row.clone()));
    });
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
    let server = server_name(&account.server_url);
    let about = gtk::Label::builder()
        .label(format!("Tether {} · {server}\nThis device: {}", env!("CARGO_PKG_VERSION"), account.device_id))
        .selectable(true)
        .can_focus(false)
        .wrap(true)
        .justify(gtk::Justification::Center)
        .margin_top(px(18))
        .css_classes(["dim-label", "caption"])
        .build();
    end.add(&about);
    page.add(&end);
    page
}

/// Your devices, each of the others with a button to sign it out.
struct Devices {
    ui: Weak<Ui>,
    dialog: glib::WeakRef<adw::Dialog>,
    group: adw::PreferencesGroup,
    link: adw::ActionRow,
    sign_out: adw::ActionRow,
    rows: RefCell<Vec<adw::ActionRow>>,
    /// As shown.
    devices: RefCell<Vec<Device>>,
}

impl Devices {
    fn new(ui: &Rc<Ui>, dialog: &adw::Dialog, sign_out: &adw::ActionRow) -> Rc<Self> {
        let group = adw::PreferencesGroup::builder().title("Devices").build();
        let link = row("Link a Device", "list-add-symbolic");
        link.set_subtitle("Use Tether on your phone or another computer too");
        link.set_action_name(Some("app.link-device"));
        onward(&link);
        group.add(&link);
        let devices = Rc::new(Self {
            ui: Rc::downgrade(ui),
            dialog: dialog.downgrade(),
            group,
            link,
            sign_out: sign_out.clone(),
            rows: RefCell::default(),
            devices: RefCell::default(),
        });
        // One linked or removed meanwhile changes who's in the chats.
        let mut events = ui.client.events();
        let watching = glib::spawn_future_local(clone!(
            #[strong]
            devices,
            async move {
                loop {
                    devices.load().await;
                    loop {
                        match events.recv().await {
                            Ok(Event::ConversationsChanged) | Err(RecvError::Lagged(_)) => break,
                            Ok(_) => {}
                            Err(RecvError::Closed) => return,
                        }
                    }
                }
            }
        ));
        dialog.connect_closed(move |_| watching.abort());
        devices
    }

    async fn load(self: &Rc<Self>) {
        let Some(client) = self.ui.upgrade().map(|ui| ui.client.clone()) else { return };
        match rt::run(async move { client.devices().await }).await {
            Ok(devices) => self.show(devices),
            // Without a connection the rest still works.
            Err(error) => tracing::info!("couldn't list the account's devices: {error}"),
        }
    }

    fn show(self: &Rc<Self>, devices: Vec<Device>) {
        if *self.devices.borrow() == devices {
            return;
        }
        look::turn(&self.group);
        self.sign_out.set_visible(!devices.is_empty());
        for row in self.rows.take() {
            self.group.remove(&row);
        }
        // Rows only go in at the end.
        self.group.remove(&self.link);
        let rows = devices.iter().map(|device| {
            let phone = matches!(device.platform.as_str(), "ios" | "android");
            let row = row("", if phone { "phone-symbolic" } else { "computer-symbolic" });
            row.set_activatable(false);
            row.set_use_markup(false);
            row.set_title(&device.name);
            row.set_subtitle(&if device.current {
                "This computer".to_owned()
            } else {
                clock::last_used(device.last_used)
            });
            if !device.current {
                let remove = gtk::Button::builder().label("Remove…").valign(gtk::Align::Center).build();
                remove.update_property(&[gtk::accessible::Property::Label(&format!("Remove {}…", device.name))]);
                let device = device.clone();
                remove.connect_clicked(clone!(
                    #[weak(rename_to = devices)]
                    self,
                    move |button| {
                        glib::spawn_future_local(devices.remove(device.clone(), button.clone()));
                    }
                ));
                row.add_suffix(&remove);
            }
            self.group.add(&row);
            row
        });
        let rows = rows.collect();
        self.group.add(&self.link);
        *self.rows.borrow_mut() = rows;
        *self.devices.borrow_mut() = devices;
    }

    async fn remove(self: Rc<Self>, device: Device, button: gtk::Button) {
        let (Some(ui), Some(dialog)) = (self.ui.upgrade(), self.dialog.upgrade()) else { return };
        let heading = format!("Remove {}?", device.name);
        let sure = dialogs::confirm(
            &dialog,
            &heading,
            "It's signed out at once, and no messages or calls reach it any more. If you still have it, you can link \
             it again.",
            "Remove",
        );
        if !sure.await {
            return;
        }
        button.set_sensitive(false);
        let (client, id) = (ui.client.clone(), device.id);
        let result = rt::run(async move { client.remove_device(&id).await }).await;
        button.set_sensitive(true);
        match result {
            Ok(()) => say(&dialog, &format!("{} was signed out.", device.name)),
            Err(error) => say(&dialog, &format!("Couldn't remove it: {error}")),
        }
        self.load().await;
    }

    async fn sign_out(self: Rc<Self>, row: adw::ActionRow) {
        let (Some(ui), Some(dialog)) = (self.ui.upgrade(), self.dialog.upgrade()) else { return };
        let alone = self.devices.borrow().len() == 1;
        if alone {
            row.set_sensitive(false);
            let client = ui.client.clone();
            let recoverable = rt::run(async move { client.recovery_enabled().await }).await;
            row.set_sensitive(true);
            match recoverable {
                Ok(true) => {}
                Ok(false) => {
                    return dialogs::tell(
                        &dialog,
                        "Set Up a Recovery Key First",
                        "This is your only device. Without a recovery key, signing out would lose your account and \
                         chats for good.",
                    );
                }
                Err(error) => return say(&dialog, &format!("Couldn't sign out: {error}")),
            }
        }
        let sure = dialogs::confirm(
            &dialog,
            "Sign Out of This Computer?",
            if alone {
                "Everything in Tether on this computer is erased. It's your only device: only your username and \
                 recovery key bring your account and chats back, so make sure you have the key."
            } else {
                "Everything in Tether on this computer is erased. Your account and chats stay on your other devices."
            },
            "Sign Out",
        );
        if !sure.await {
            return;
        }
        row.set_sensitive(false);
        if let Err(error) = ui.sign_out().await {
            row.set_sensitive(true);
            say(&dialog, &format!("Couldn't sign out: {error}"));
        }
    }
}

/// Your picture, which a click changes.
fn portrait(ui: &Rc<Ui>, dialog: &adw::Dialog, me: &str, username: &str) -> gtk::Widget {
    let avatar = pictures::avatar(112, username, ui.picture(me).as_ref());
    let badge = gtk::Image::builder()
        .icon_name("camera-photo-symbolic")
        .halign(gtk::Align::End)
        .valign(gtk::Align::End)
        .css_classes(["picture-badge"])
        .build();
    let over = gtk::Overlay::builder().child(&look::Ring::large(&avatar, look::hue_of(username))).build();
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
    let column =
        gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(px(8)).margin_bottom(px(18)).build();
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
                        pictures::show(&avatar, picture.as_ref());
                        look::shows(&remove, picture.is_some());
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

async fn change_username(ui: Rc<Ui>, dialog: adw::Dialog, row: adw::ActionRow) {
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
            row.set_subtitle(&called(&ui.client));
            say(&dialog, "Username changed.");
        }
        Err(error) => say(&dialog, &error.to_string()),
    }
}

/// Set a recovery key up, replace it, or turn it off.
fn recovery(ui: &Rc<Ui>, dialog: &adw::Dialog) -> adw::PreferencesGroup {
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
            look::turn(&status);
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
fn blocked_page(ui: &Rc<Ui>, dialog: &adw::Dialog) -> adw::NavigationPage {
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
                            look::shows(&row, false);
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
    toolbar.set_content(Some(&look::Melts::new(&stack)));
    adw::NavigationPage::builder().title("Blocked People").child(&toolbar).build()
}
