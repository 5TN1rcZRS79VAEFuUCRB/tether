//! What everybody can set about how Tether looks on this computer.

use adw::prelude::*;
use gtk::glib;

const GROUP: &str = "Look";
const TEXT: &str = "text";
const LINE: &str = "line";
const MOVEMENT: &str = "movement";

/// How big the words are, next to how big they'd be otherwise.
const SIZES: [(&str, &str, f64); 3] = [("small", "Small", 0.9), ("normal", "Normal", 1.0), ("large", "Large", 1.15)];

fn path() -> std::path::PathBuf {
    glib::user_data_dir().join("tether").join("look.ini")
}

fn saved() -> glib::KeyFile {
    let file = glib::KeyFile::new();
    // None yet: then it's all as usual.
    let _ = file.load_from_file(path(), glib::KeyFileFlags::NONE);
    file
}

fn save(change: impl Fn(&glib::KeyFile)) {
    let file = saved();
    change(&file);
    if let Err(error) = file.save_to_file(path()) {
        tracing::warn!("saving how things should look: {error}");
    }
}

/// As it was set the last time.
pub(super) fn load() {
    let file = saved();
    super::LINES.set(file.boolean(GROUP, LINE).unwrap_or(true));
    super::MOVES.set(file.boolean(GROUP, MOVEMENT).unwrap_or(true));
}

/// How much bigger or smaller than usual someone wants the words.
pub(super) fn text() -> f64 {
    let name = saved().string(GROUP, TEXT).unwrap_or_default();
    SIZES.iter().find(|size| size.0 == name).map_or(1.0, |size| size.2)
}

/// Everything that's there is drawn anew.
fn draw_all() {
    fn draw(widget: &gtk::Widget) {
        widget.queue_draw();
        let mut child = widget.first_child();
        while let Some(widget) = child {
            draw(&widget);
            child = widget.next_sibling();
        }
    }
    for window in gtk::Window::list_toplevels() {
        draw(&window);
    }
}

/// The page about it in Settings.
pub fn page() -> adw::PreferencesPage {
    let text = adw::ActionRow::builder().title("Text Size").build();
    let sizes = adw::ToggleGroup::builder().valign(gtk::Align::Center).homogeneous(true).build();
    for (name, label, _) in SIZES {
        sizes.add(adw::Toggle::builder().name(name).label(label).build());
    }
    let now = text_name();
    sizes.set_active_name(Some(now));
    sizes.connect_active_name_notify(|sizes| {
        let Some(name) = sizes.active_name() else { return };
        save(|file| file.set_string(GROUP, TEXT, &name));
        super::resize_text();
    });
    text.add_suffix(&sizes);

    let line = adw::SwitchRow::builder()
        .title("The Line Through Chats")
        .subtitle("It joins the pictures of whoever wrote")
        .active(super::LINES.get())
        .build();
    line.connect_active_notify(|row| {
        let on = row.is_active();
        super::LINES.set(on);
        save(|file| file.set_boolean(GROUP, LINE, on));
        draw_all();
    });
    let movement = adw::SwitchRow::builder()
        .title("Movement")
        .subtitle("The line swings when somebody talks or pulls at it")
        .active(super::MOVES.get())
        .build();
    movement.connect_active_notify(|row| {
        let on = row.is_active();
        super::MOVES.set(on);
        save(|file| file.set_boolean(GROUP, MOVEMENT, on));
        draw_all();
    });

    let group = adw::PreferencesGroup::new();
    group.add(&text);
    group.add(&line);
    group.add(&movement);
    let page = adw::PreferencesPage::new();
    page.add(&group);
    page
}

fn text_name() -> &'static str {
    let now = text();
    SIZES.iter().find(|size| size.2 == now).map_or("normal", |size| size.0)
}
