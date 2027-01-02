//! Keys that mute and deafen from anywhere, also while a game has the
//! keyboard. They're only taken during calls; the rest of the time they do
//! what they did before.
//!
//! On Linux the desktop does it, through the GlobalShortcuts portal (Plasma,
//! GNOME from 48, Hyprland): it asks which keys, keeps them, and says when
//! they're pressed. On Windows they're hot keys (`RegisterHotKey`), which
//! Windows takes out of the keyboard's input by itself: nothing here looks at
//! other keys or into the game.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::{LazyLock, Mutex},
};

use adw::prelude::*;
use gtk::{
    gdk,
    glib::{self, clone},
};

#[cfg(target_os = "linux")]
use self::linux as system;
#[cfg(windows)]
use self::windows as system;

use super::Press;
use crate::{dialogs, look, ui::Ui, zoom::px};

pub use system::{Held, hold};

/// What can be done with one: the name it's kept by, and what people read.
struct Action {
    name: &'static str,
    title: &'static str,
    press: Press,
}

/// The keys to begin with are in `system::FIRST`, in the same order: those of
/// Tether's window, and Alt.
const ACTIONS: [Action; 2] = [
    Action { name: "mute", title: "Mute or Unmute", press: Press::Mute },
    Action { name: "deafen", title: "Deafen or Undeafen", press: Press::Deafen },
];

const GROUP: &str = "Keys";

#[derive(Debug, Clone, Default, PartialEq)]
struct Settings {
    on: bool,
    /// The keys of each action, by its name: on Windows as GTK writes them,
    /// on Linux in the desktop's words, only to be shown.
    keys: HashMap<String, String>,
}

impl Settings {
    fn parse(text: &str) -> Self {
        let file = glib::KeyFile::new();
        if file.load_from_data(text, glib::KeyFileFlags::NONE).is_err() {
            return Self::default();
        }
        let keys = ACTIONS.iter().filter_map(|action| {
            let keys = file.string(GROUP, action.name).ok().filter(|keys| !keys.is_empty())?;
            Some((action.name.to_owned(), keys.into()))
        });
        Self { on: file.boolean(GROUP, "on").unwrap_or(false), keys: keys.collect() }
    }

    fn text(&self) -> String {
        let file = glib::KeyFile::new();
        file.set_boolean(GROUP, "on", self.on);
        for (name, keys) in &self.keys {
            file.set_string(GROUP, name, keys);
        }
        file.to_data().into()
    }
}

fn path() -> std::path::PathBuf {
    glib::user_data_dir().join("tether").join("keys.ini")
}

static SETTINGS: LazyLock<Mutex<Settings>> = LazyLock::new(|| {
    Mutex::new(std::fs::read_to_string(path()).map(|text| Settings::parse(&text)).unwrap_or_default())
});

fn settings() -> Settings {
    SETTINGS.lock().unwrap().clone()
}

fn change(how: impl FnOnce(&mut Settings)) {
    let mut settings = SETTINGS.lock().unwrap();
    let before = settings.clone();
    how(&mut settings);
    if *settings != before
        && let Err(error) = std::fs::write(path(), settings.text())
    {
        tracing::warn!("saving the keys that work everywhere: {error}");
    }
}

pub fn wanted() -> bool {
    settings().on
}

/// The part of Settings about them.
pub fn group(ui: &Rc<Ui>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title("While You're in a Game").build();
    let switch = adw::SwitchRow::builder()
        .title("Mute From Anywhere")
        .subtitle("With keys that work during calls, whatever is on the screen")
        .active(settings().on)
        .build();
    group.add(&switch);
    let rows: Rc<Vec<(adw::ActionRow, adw::Bin)>> = Rc::new(
        ACTIONS
            .iter()
            .map(|action| {
                let row = adw::ActionRow::builder().title(action.title).activatable(system::ASKED_HERE).build();
                let keys = adw::Bin::builder().valign(gtk::Align::Center).build();
                row.add_suffix(&keys);
                group.add(&row);
                (row, keys)
            })
            .collect(),
    );
    let note = (!system::ASKED_HERE).then(|| {
        let note = adw::ActionRow::builder().title("Change them in your system's keyboard settings").build();
        note.add_css_class("dim-label");
        group.add(&note);
        note
    });
    let show = Rc::new(clone!(
        #[strong]
        rows,
        move || {
            let settings = settings();
            look::turn(&rows[0].0);
            for (action, (row, bin)) in ACTIONS.iter().zip(rows.iter()) {
                row.set_visible(settings.on);
                let keys = settings.keys.get(action.name).map(|keys| system::said(keys)).unwrap_or_default();
                bin.set_child(Some(&dialogs::keys(if keys.is_empty() { "None" } else { &keys })));
            }
            if let Some(note) = &note {
                note.set_visible(settings.on);
            }
        }
    ));
    show();
    for (index, (row, _)) in rows.iter().enumerate() {
        let action = &ACTIONS[index];
        row.connect_activated(clone!(
            #[weak]
            ui,
            #[strong]
            show,
            move |row| {
                let (row, show) = (row.clone(), show.clone());
                glib::spawn_future_local(async move {
                    let Some(keys) = ask(&row, action.title).await else { return };
                    // Those of a call that's on would seem to be taken.
                    ui.calls.let_go_of_keys();
                    if system::taken(&keys) {
                        row.set_subtitle("Another program has those keys already");
                    } else {
                        row.set_subtitle("");
                        change(|settings| {
                            settings.keys.retain(|_, other| *other != keys);
                            settings.keys.insert(action.name.to_owned(), keys);
                        });
                    }
                    ui.calls.hold_keys();
                    show();
                });
            }
        ));
    }
    switch.connect_active_notify(clone!(
        #[weak]
        ui,
        #[strong]
        show,
        move |switch| {
            let on = switch.is_active();
            if on == settings().on {
                return;
            }
            if !on {
                change(|settings| settings.on = false);
                show();
                return ui.calls.let_go_of_keys();
            }
            switch.set_sensitive(false);
            let (switch, show) = (switch.clone(), show.clone());
            glib::spawn_future_local(async move {
                match system::choose().await {
                    Ok(Some(keys)) => {
                        change(|settings| (settings.on, settings.keys) = (true, keys));
                        ui.calls.hold_keys();
                    }
                    // Changed their mind.
                    Ok(None) => switch.set_active(false),
                    Err(error) => {
                        tracing::warn!("keys that work everywhere: {error:#}");
                        switch.set_active(false);
                        switch.set_subtitle(system::NOT_HERE);
                    }
                }
                switch.set_sensitive(true);
                show();
            });
        }
    ));
    group
}

/// Asks for keys by having them pressed. None if it's left as it was.
async fn ask(parent: &impl IsA<gtk::Widget>, title: &str) -> Option<String> {
    let heading = gtk::Label::builder().label("Press the new keys").build();
    heading.add_css_class("title-2");
    let note = gtk::Label::builder()
        .label("With Ctrl or Alt, so they aren't taken from what you type.")
        .wrap(true)
        .justify(gtk::Justification::Center)
        .build();
    note.add_css_class("dim-label");
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(px(8))
        .margin_top(px(24))
        .margin_bottom(px(36))
        .margin_start(px(24))
        .margin_end(px(24))
        .focusable(true)
        .build();
    content.append(&heading);
    content.append(&note);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&content));
    let dialog = adw::Dialog::builder().title(title).content_width(px(360)).child(&toolbar).build();
    dialog.set_focus(Some(&content));
    let chosen: Rc<RefCell<Option<String>>> = Rc::default();
    let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
    keys.connect_key_pressed(clone!(
        #[weak]
        dialog,
        #[strong]
        chosen,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, modifiers| {
            if key == gdk::Key::Escape {
                dialog.close();
            } else if let Some(held) = usable(key, modifiers) {
                *chosen.borrow_mut() = Some(gtk::accelerator_name(key.to_lower(), held).into());
                dialog.close();
            }
            glib::Propagation::Stop
        }
    ));
    dialog.add_controller(keys);
    // Tether's own shortcuts would come first.
    let application = gtk::gio::Application::default().and_downcast::<gtk::Application>();
    let own: Vec<(glib::GString, Vec<glib::GString>)> = application
        .iter()
        .flat_map(|application| application.list_action_descriptions())
        .map(|action| {
            let keys = application.as_ref().map(|application| application.accels_for_action(&action));
            (action, keys.unwrap_or_default())
        })
        .collect();
    if let Some(application) = &application {
        own.iter().for_each(|(action, _)| application.set_accels_for_action(action, &[]));
    }
    let (closed, closing) = async_channel::bounded(1);
    dialog.connect_closed(move |_| {
        let _ = closed.try_send(());
    });
    dialog.present(Some(parent));
    let _ = closing.recv().await;
    if let Some(application) = application {
        for (action, keys) in own {
            let keys: Vec<&str> = keys.iter().map(glib::GString::as_str).collect();
            application.set_accels_for_action(&action, &keys);
        }
    }
    chosen.take()
}

/// What is held with a key, if nobody would miss the two while typing.
fn usable(key: gdk::Key, modifiers: gdk::ModifierType) -> Option<gdk::ModifierType> {
    use gdk::ModifierType as M;
    let held = modifiers & (M::CONTROL_MASK | M::ALT_MASK | M::SHIFT_MASK | M::SUPER_MASK);
    let key = key.to_lower();
    virtual_key(key)?;
    let types = key.to_unicode().is_some();
    (!types || held.intersects(M::CONTROL_MASK | M::ALT_MASK | M::SUPER_MASK)).then_some(held)
}

/// Windows' number for a key (its "virtual key code").
fn virtual_key(key: gdk::Key) -> Option<u32> {
    use gdk::Key;
    use glib::translate::IntoGlib as _;
    let number = key.into_glib();
    let from = |first: Key| number - first.into_glib();
    Some(match key {
        key if (Key::a..=Key::z).contains(&key) => u32::from(b'A') + from(Key::a),
        key if (Key::_0..=Key::_9).contains(&key) => u32::from(b'0') + from(Key::_0),
        key if (Key::F1..=Key::F24).contains(&key) => 0x70 + from(Key::F1),
        key if (Key::KP_0..=Key::KP_9).contains(&key) => 0x60 + from(Key::KP_0),
        Key::KP_Multiply => 0x6a,
        Key::KP_Add => 0x6b,
        Key::KP_Subtract => 0x6d,
        Key::KP_Decimal => 0x6e,
        Key::KP_Divide => 0x6f,
        Key::Pause => 0x13,
        Key::Page_Up => 0x21,
        Key::Page_Down => 0x22,
        Key::End => 0x23,
        Key::Home => 0x24,
        Key::Insert => 0x2d,
        Key::Delete => 0x2e,
        Key::Scroll_Lock => 0x91,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_come_back_as_saved() {
        let keys = [("mute", "<Control><Alt>m"), ("deafen", "Ctrl+Alt+Ü; #2")];
        let keys = keys.map(|(name, keys)| (name.to_owned(), keys.to_owned())).into();
        let settings = Settings { on: true, keys };
        assert_eq!(Settings::parse(&settings.text()), settings);
        assert_eq!(Settings::parse("nonsense"), Settings::default());
        assert!(!Settings::parse("").on, "nothing is taken from other programs unasked");
    }

    #[test]
    fn keys_for_typing_need_ctrl_or_alt() {
        use gdk::ModifierType as M;
        assert_eq!(usable(gdk::Key::M, M::CONTROL_MASK | M::ALT_MASK), Some(M::CONTROL_MASK | M::ALT_MASK));
        assert_eq!(usable(gdk::Key::m, M::SHIFT_MASK), None);
        assert_eq!(usable(gdk::Key::m, M::empty()), None);
        assert_eq!(usable(gdk::Key::F9, M::empty()), Some(M::empty()));
        assert_eq!(usable(gdk::Key::Control_L, M::CONTROL_MASK), None, "there's more to come");
        // Num Lock is on for most.
        assert_eq!(usable(gdk::Key::Pause, M::LOCK_MASK), Some(M::empty()));
    }

    #[test]
    fn windows_knows_the_keys_by_number() {
        for (key, number) in [
            (gdk::Key::a, 0x41),
            (gdk::Key::z, 0x5a),
            (gdk::Key::_0, 0x30),
            (gdk::Key::F1, 0x70),
            (gdk::Key::F24, 0x87),
            (gdk::Key::KP_9, 0x69),
        ] {
            assert_eq!(virtual_key(key), Some(number), "{key:?}");
        }
    }
}
