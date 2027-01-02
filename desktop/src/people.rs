//! Choosing people: who to start a chat or a group with, and who to add to
//! one. The ones you know are listed; anyone else goes by their username.

use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::Rc,
};

use adw::prelude::*;
use gtk::{
    gdk,
    glib::{self, clone},
};
use tether_core::Person;

use crate::{dialogs, look, pictures, rt, ui::Ui, zoom::px};

/// Someone (or a chat) in a list, with their picture.
pub fn row(name: &str, picture: Option<&gdk::Texture>) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(glib::markup_escape_text(name)).title_lines(1).build();
    row.add_prefix(&pictures::avatar(36, name, picture));
    row
}

/// How many there are, in words.
pub fn count(people: usize) -> String {
    if people == 1 { "1 person".into() } else { format!("{people} people") }
}

/// What's typed, if it could be someone's username.
pub fn username(typed: &str) -> Option<String> {
    let name = typed.trim().trim_start_matches('@').to_lowercase();
    let fits = (3..=32).contains(&name.len())
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.'));
    fits.then_some(name)
}

/// What a username has to look like.
pub const USERNAMES: &str = "3 to 32 letters, numbers, dots or underscores, starting with a letter.";

/// Esc in a dialog's search box: clears it, or closes the dialog when there's
/// nothing to clear. The box keeps the key to itself otherwise.
pub fn escape(search: &gtk::SearchEntry, dialog: &adw::Dialog) {
    search.connect_stop_search(clone!(
        #[weak]
        dialog,
        move |search| {
            if search.text().is_empty() {
                dialog.close();
            } else {
                search.set_text("");
            }
        }
    ));
}

type Picked = Box<dyn Fn(&Rc<Picker>, &str)>;

/// A search box over the people you know, and whoever is typed there.
struct Picker {
    root: gtk::Box,
    search: gtk::SearchEntry,
    list: gtk::ListBox,
    /// Each person's row and username.
    rows: RefCell<Vec<(String, adw::ActionRow)>>,
    /// "Message @someone", for a username that isn't among them.
    typed: adw::ActionRow,
    typed_verb: &'static str,
    /// The ones ticked, when several can be.
    ticked: RefCell<Vec<String>>,
    several: bool,
    /// A click on someone, or a change in who's ticked.
    picked: Picked,
}

impl Picker {
    fn new(ui: &Rc<Ui>, known: &[Person], typed_verb: &'static str, several: bool, picked: Picked) -> Rc<Self> {
        let search = gtk::SearchEntry::builder()
            .placeholder_text(if known.is_empty() { "Username" } else { "Name or username" })
            .search_delay(0)
            .margin_start(px(12))
            .margin_end(px(12))
            .margin_bottom(px(6))
            .build();
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
        list.add_css_class("navigation-sidebar");
        list.add_css_class("picker");
        let nothing = gtk::Label::builder().wrap(true).justify(gtk::Justification::Center).margin_top(px(24)).build();
        nothing.add_css_class("dim-label");
        nothing.set_margin_start(px(24));
        nothing.set_margin_end(px(24));
        list.set_placeholder(Some(&nothing));
        let typed = adw::ActionRow::builder().activatable(true).build();
        typed.add_prefix(
            &gtk::Image::builder()
                .icon_name("contact-new-symbolic")
                .width_request(px(36))
                .height_request(px(36))
                .valign(gtk::Align::Center)
                .css_classes(["round-icon"])
                .build(),
        );
        list.append(&typed);
        let scroller =
            gtk::ScrolledWindow::builder().child(&list).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&search);
        root.append(&scroller);
        let picker = Rc::new(Self {
            root,
            search,
            list,
            rows: RefCell::default(),
            typed,
            typed_verb,
            ticked: RefCell::default(),
            several,
            picked,
        });
        for person in known {
            picker.add(&person.username, ui.picture(&person.user_id).as_ref(), false);
        }
        picker.search.connect_search_changed(clone!(
            #[weak]
            picker,
            #[weak]
            nothing,
            move |_| picker.filter(&nothing)
        ));
        picker.filter(&nothing);
        picker.typed.connect_activated(clone!(
            #[weak]
            picker,
            move |_| picker.pick_typed()
        ));
        // Enter: the first of them.
        picker.search.connect_activate(clone!(
            #[weak]
            picker,
            move |search| {
                if search.text().trim().is_empty() {
                    return;
                }
                let exact = username(&search.text());
                let rows = picker.rows.borrow();
                let first = rows
                    .iter()
                    .find(|(name, _)| Some(name) == exact.as_ref())
                    .or_else(|| rows.iter().find(|(_, row)| row.is_visible()))
                    .map(|(_, row)| row.clone());
                drop(rows);
                match first {
                    Some(row) => adw::prelude::ActionRowExt::activate(&row),
                    None => picker.pick_typed(),
                }
                if picker.several {
                    search.set_text("");
                }
            }
        ));
        picker
    }

    fn add(self: &Rc<Self>, name: &str, picture: Option<&gdk::Texture>, ticked: bool) {
        let row = row(name, picture);
        if self.several {
            let tick = gtk::CheckButton::builder().valign(gtk::Align::Center).can_focus(false).build();
            tick.add_css_class("selection-mode");
            row.add_suffix(&tick);
            row.set_activatable_widget(Some(&tick));
            let name = name.to_owned();
            tick.connect_toggled(clone!(
                #[weak(rename_to = picker)]
                self,
                move |tick| {
                    picker.ticked.borrow_mut().retain(|other| *other != name);
                    if tick.is_active() {
                        picker.ticked.borrow_mut().push(name.clone());
                    }
                    (picker.picked)(&picker, &name);
                }
            ));
            tick.set_active(ticked);
        } else {
            row.set_activatable(true);
            let name = name.to_owned();
            row.connect_activated(clone!(
                #[weak(rename_to = picker)]
                self,
                move |_| (picker.picked)(&picker, &name)
            ));
        }
        // Someone just typed goes on top, where they're seen.
        self.list.insert(&row, if ticked { 1 } else { -1 });
        self.rows.borrow_mut().push((name.to_owned(), row));
    }

    fn pick_typed(self: &Rc<Self>) {
        let Some(name) = username(&self.search.text()) else { return };
        if self.several {
            self.add(&name, None, true);
            self.search.set_text("");
            self.search.grab_focus();
        } else {
            (self.picked)(self, &name);
        }
    }

    fn filter(&self, nothing: &gtk::Label) {
        look::turn(&self.list);
        let text = self.search.text().trim().trim_start_matches('@').to_lowercase();
        let rows = self.rows.borrow();
        for (name, row) in rows.iter() {
            row.set_visible(name.contains(&text));
        }
        let typed = username(&text).filter(|typed| !rows.iter().any(|(name, _)| name == typed));
        self.typed.set_visible(typed.is_some());
        if let Some(typed) = typed {
            self.typed.set_title(&format!("{} @{typed}", self.typed_verb));
        }
        nothing.set_label(&match (text.is_empty(), rows.is_empty()) {
            (true, _) => "Type someone's username. They'll see your message as a request first.".to_owned(),
            _ if text.len() < 3 => "Usernames have at least 3 letters.".to_owned(),
            _ => format!("“{text}” can't be a username. They're {}", lower_first(USERNAMES)),
        });
    }
}

fn lower_first(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map(|first| first.to_lowercase().chain(letters).collect()).unwrap_or_default()
}

/// A dialog around a picker, which says what went wrong itself.
fn dialog_around(
    title: &str,
    picker: &Rc<Picker>,
    above: Option<&gtk::Widget>,
    below: Option<&gtk::Widget>,
) -> (adw::Dialog, adw::ToastOverlay) {
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    if let Some(above) = above {
        toolbar.add_top_bar(above);
    }
    toolbar.set_content(Some(&look::Melts::new(&picker.root)));
    if let Some(below) = below {
        toolbar.add_bottom_bar(below);
    }
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&toolbar));
    let dialog =
        adw::Dialog::builder().title(title).content_width(px(400)).content_height(px(560)).child(&toasts).build();
    escape(&picker.search, &dialog);
    (dialog, toasts)
}

/// "Create Group" and the like, under the list.
fn wide_button(label: &str) -> (gtk::Box, gtk::Button) {
    let button = gtk::Button::builder().label(label).hexpand(true).sensitive(false).build();
    button.add_css_class("suggested-action");
    button.add_css_class("pill");
    let around =
        gtk::Box::builder().margin_start(px(18)).margin_end(px(18)).margin_top(px(12)).margin_bottom(px(18)).build();
    around.append(&button);
    (around, button)
}

/// Who to talk to.
pub fn new_chat(ui: &Rc<Ui>) {
    let busy = Rc::new(Cell::new(false));
    let shown: Rc<RefCell<Option<(adw::Dialog, adw::ToastOverlay)>>> = Rc::default();
    let picked = clone!(
        #[weak]
        ui,
        #[strong]
        shown,
        move |picker: &Rc<Picker>, name: &str| {
            if busy.replace(true) {
                return;
            }
            let Some((dialog, toasts)) = shown.borrow().clone() else { return };
            picker.root.set_sensitive(false);
            let (picker, name, busy) = (picker.clone(), name.to_owned(), busy.clone());
            glib::spawn_future_local(async move {
                let result = ui.dm_with(&name).await;
                busy.set(false);
                match result {
                    Ok(id) => {
                        dialog.close();
                        ui.open(&id);
                    }
                    Err(error) => {
                        picker.root.set_sensitive(true);
                        picker.search.grab_focus();
                        toasts.add_toast(dialogs::toast(&error.to_string()));
                    }
                }
            });
        }
    );
    let picker = Picker::new(ui, &ui.people(), "Message", false, Box::new(picked));
    let group = adw::ButtonRow::builder().title("New Group").start_icon_name("system-users-symbolic").build();
    let invite = adw::ButtonRow::builder().title("Invite a Friend").start_icon_name("edit-copy-symbolic").build();
    invite.set_tooltip_text(Some("Copies an invitation with your username, to paste to someone who isn't on Tether"));
    let above = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    above.append(&group);
    above.append(&invite);
    above.set_margin_start(px(12));
    above.set_margin_end(px(12));
    above.set_margin_top(px(6));
    above.set_margin_bottom(px(12));
    let (dialog, toasts) = dialog_around("New Chat", &picker, Some(above.upcast_ref()), None);
    group.connect_activated(clone!(
        #[weak]
        ui,
        #[weak]
        dialog,
        move |_| {
            dialog.close();
            new_group(&ui);
        }
    ));
    invite.connect_activated(clone!(
        #[weak]
        ui,
        #[weak]
        toasts,
        move |invite| {
            invite.clipboard().set_text(&ui.client.invitation(&crate::default_server()));
            toasts.add_toast(dialogs::toast("Invitation copied. Paste it to someone."));
        }
    ));
    dialog.set_focus(Some(&picker.search));
    *shown.borrow_mut() = Some((dialog.clone(), toasts));
    // Until it's closed: they hold on to each other.
    dialog.connect_closed(move |_| {
        shown.take();
        let _ = &picker;
    });
    dialog.present(Some(&ui.window));
}

/// A group's name, and who's in it.
pub fn new_group(ui: &Rc<Ui>) {
    let name = adw::EntryRow::builder().title("Group Name").build();
    let above = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    above.append(&name);
    above.set_margin_start(px(12));
    above.set_margin_end(px(12));
    above.set_margin_top(px(6));
    above.set_margin_bottom(px(12));
    let (below, create) = wide_button("Create Group");
    let ready = Rc::new(clone!(
        #[weak]
        create,
        #[weak]
        name,
        move |people: usize| {
            create.set_sensitive(!name.text().trim().is_empty());
            create.set_label(&match people {
                0 => "Create Group".to_owned(),
                1 => "Create Group with 1 Person".to_owned(),
                several => format!("Create Group with {several} People"),
            });
        }
    ));
    let changed = ready.clone();
    let picker =
        Picker::new(ui, &ui.people(), "Add", true, Box::new(move |picker, _| changed(picker.ticked.borrow().len())));
    name.connect_changed(clone!(
        #[strong]
        picker,
        move |_| ready(picker.ticked.borrow().len())
    ));
    name.connect_entry_activated(clone!(
        #[strong]
        picker,
        move |_| {
            picker.search.grab_focus();
        }
    ));
    let (dialog, toasts) = dialog_around("New Group", &picker, Some(above.upcast_ref()), Some(below.upcast_ref()));
    create.connect_clicked(clone!(
        #[weak]
        ui,
        #[weak]
        dialog,
        #[strong]
        picker,
        #[weak]
        name,
        move |create| {
            let (title, people) = (name.text().trim().to_owned(), picker.ticked.borrow().clone());
            create.set_sensitive(false);
            let (client, create) = (ui.client.clone(), create.clone());
            glib::spawn_future_local(clone!(
                #[weak]
                toasts,
                async move {
                    match rt::run(async move { client.create_group(&title, &people).await }).await {
                        Ok(id) => {
                            dialog.close();
                            ui.open(&id);
                        }
                        Err(error) => {
                            create.set_sensitive(true);
                            toasts.add_toast(dialogs::toast(&error.to_string()));
                        }
                    }
                }
            ));
        }
    ));
    dialog.set_focus(Some(&name));
    dialog.present(Some(&ui.window));
}

/// Who to add to that group. `done` once they are.
pub fn add_to(ui: &Rc<Ui>, conversation_id: &str, done: impl Fn() + 'static) {
    let there: HashSet<String> = ui
        .client
        .conversation(conversation_id)
        .map(|conversation| conversation.members.into_iter().map(|member| member.user_id).collect())
        .unwrap_or_default();
    let known: Vec<Person> = ui.people().into_iter().filter(|person| !there.contains(&person.user_id)).collect();
    let (below, add) = wide_button("Add");
    let picker = Picker::new(
        ui,
        &known,
        "Add",
        true,
        Box::new(clone!(
            #[weak]
            add,
            move |picker, _| {
                let count = picker.ticked.borrow().len();
                add.set_sensitive(count > 0);
                add.set_label(&match count {
                    0 => "Add".to_owned(),
                    1 => "Add 1 Person".to_owned(),
                    several => format!("Add {several} People"),
                });
            }
        )),
    );
    let (dialog, toasts) = dialog_around("Add People", &picker, None, Some(below.upcast_ref()));
    dialog.set_focus(Some(&picker.search));
    let (id, done) = (conversation_id.to_owned(), Rc::new(done));
    add.connect_clicked(clone!(
        #[weak]
        ui,
        #[weak]
        dialog,
        #[strong]
        picker,
        move |add| {
            let people = picker.ticked.borrow().clone();
            add.set_sensitive(false);
            let (client, id, add, done) = (ui.client.clone(), id.clone(), add.clone(), done.clone());
            glib::spawn_future_local(clone!(
                #[weak]
                toasts,
                async move {
                    match rt::run(async move { client.add_members(&id, &people).await }).await {
                        Ok(()) => {
                            dialog.close();
                            done();
                        }
                        Err(error) => {
                            add.set_sensitive(true);
                            toasts.add_toast(dialogs::toast(&error.to_string()));
                        }
                    }
                }
            ));
        }
    ));
    dialog.present(Some(&ui.window));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_people() {
        assert_eq!([count(1), count(2)], ["1 person", "2 people"]);
    }

    #[test]
    fn usernames_are_told_from_other_words() {
        assert_eq!(username(" @Bob.the_1 "), Some("bob.the_1".into()));
        for not in ["", "bo", "1bob", "bob smith", "bob-smith", "böb"] {
            assert_eq!(username(not), None, "{not}");
        }
    }
}
