//! What notifications say on this computer, and whether they make a sound.

use std::{
    rc::Rc,
    sync::{LazyLock, Mutex},
};

use adw::prelude::*;
use gtk::glib::{self, clone};
use tether_core::{NotificationContent, NotificationSettings};

use crate::{call::ring, ui::Ui};

const GROUP: &str = "Notifications";
const SOUND: &str = "sound";

fn path() -> std::path::PathBuf {
    glib::user_data_dir().join("tether").join("notifications.ini")
}

static WITH_SOUND: LazyLock<Mutex<bool>> = LazyLock::new(|| {
    let file = glib::KeyFile::new();
    let read = file.load_from_file(path(), glib::KeyFileFlags::NONE).and_then(|()| file.boolean(GROUP, SOUND));
    Mutex::new(read.unwrap_or(true))
});

/// The core keeps the rest; only computers leave the sound to Tether.
pub fn sound() -> bool {
    *WITH_SOUND.lock().unwrap()
}

fn set_sound(on: bool) {
    *WITH_SOUND.lock().unwrap() = on;
    let file = glib::KeyFile::new();
    file.set_boolean(GROUP, SOUND, on);
    if let Err(error) = file.save_to_file(path()) {
        tracing::warn!("saving the notification settings: {error}");
    }
}

const CONTENTS: [(NotificationContent, &str, &str); 3] = [
    (NotificationContent::Everything, "Name and Message", "bob: See you at eight!"),
    (NotificationContent::Sender, "Name Only", "bob: New message"),
    (NotificationContent::Nothing, "Neither", "Tether: New message"),
];

pub fn show(ui: &Rc<Ui>) {
    let now = ui.client.notification_settings();
    let names: Vec<&str> = CONTENTS.iter().map(|(_, name, _)| *name).collect();
    let content = adw::ComboRow::builder().title("Show").model(&gtk::StringList::new(&names)).build();
    let chosen = CONTENTS.iter().position(|(content, ..)| *content == now.content).unwrap_or(0);
    content.set_selected(chosen as u32);
    content.set_subtitle(CONTENTS[chosen].2);
    let switch = |title: &str, subtitle: &str, on: bool| {
        adw::SwitchRow::builder().title(title).subtitle(subtitle).active(on).build()
    };
    let with_sound = switch("Sound", "Not while you're in a call", sound());
    let reactions = switch("Reactions", "When someone reacts to a message of yours", now.reactions);
    let mentions = switch("Mentions in Muted Groups", "When someone replies to you or writes your @name", now.mentions);

    let look = adw::PreferencesGroup::new();
    look.add(&content);
    look.add(&with_sound);
    let what = adw::PreferencesGroup::builder().title("Also Tell Me About").build();
    what.add(&reactions);
    what.add(&mentions);
    let page = adw::PreferencesPage::new();
    page.add(&look);
    page.add(&what);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&page));
    let dialog = adw::Dialog::builder().title("Notifications").content_width(480).child(&toolbar).build();

    let change = clone!(
        #[weak]
        ui,
        move |change: &dyn Fn(&mut NotificationSettings)| {
            let mut settings = ui.client.notification_settings();
            change(&mut settings);
            if let Err(error) = ui.client.set_notification_settings(settings) {
                ui.toast(&error.to_string());
            }
        }
    );
    content.connect_selected_notify(clone!(
        #[weak]
        ui,
        #[strong]
        change,
        move |row| {
            let Some((content, _, example)) = CONTENTS.get(row.selected() as usize) else { return };
            row.set_subtitle(example);
            change(&|settings| settings.content = *content);
            ui.notifications.forget();
        }
    ));
    with_sound.connect_active_notify(|row| {
        set_sound(row.is_active());
        if row.is_active() {
            ring::play(ring::Sound::Message);
        }
    });
    reactions.connect_active_notify(clone!(
        #[strong]
        change,
        move |row| change(&|settings| settings.reactions = row.is_active())
    ));
    mentions.connect_active_notify(move |row| change(&|settings| settings.mentions = row.is_active()));
    dialog.present(Some(&ui.window));
}
