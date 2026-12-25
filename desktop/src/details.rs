//! A conversation's details: who's in it, what was shared there, and
//! everything to do with it that isn't a message.

use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

use adw::prelude::*;
use gtk::{
    gdk, gio,
    glib::{self, clone},
};
use tether_core::{Conversation, ConversationKind, ConversationState, Person, SharedKind};

use crate::{
    actions::{MUTE_FOR, muted_note},
    conversation::ConversationView,
    dialogs, people, pictures, rt, shared,
    ui::Ui,
    zoom::px,
};

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Details,
    Shared,
    Safety,
}

pub struct Details {
    ui: Rc<Ui>,
    view: Weak<ConversationView>,
    id: String,
    dialog: adw::Dialog,
    pages: adw::NavigationView,
    toasts: adw::ToastOverlay,
    /// What's on the first page.
    place: adw::Bin,
    /// What that was drawn from.
    drawn: RefCell<Option<(Conversation, Option<gdk::Texture>)>>,
}

impl Details {
    pub fn show(ui: &Rc<Ui>, view: &Rc<ConversationView>, page: Page) -> Rc<Self> {
        let place = adw::Bin::new();
        let scroller = gtk::ScrolledWindow::builder()
            .child(&place)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .build();
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::builder().show_title(false).build());
        toolbar.set_content(Some(&scroller));
        let first = adw::NavigationPage::builder().title("Details").tag("details").child(&toolbar).build();
        let pages = adw::NavigationView::new();
        pages.add(&first);
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&pages));
        let dialog = adw::Dialog::builder()
            .title("Details")
            .content_width(px(440))
            .content_height(px(680))
            .child(&toasts)
            .build();
        if let Some(actions) = view.actions() {
            dialog.insert_action_group("conv", Some(&actions));
        }
        let details = Rc::new(Self {
            ui: ui.clone(),
            view: Rc::downgrade(view),
            id: view.id.clone(),
            dialog: dialog.clone(),
            pages,
            toasts,
            place,
            drawn: RefCell::default(),
        });
        details.refresh();
        // Straight there: going back leads out rather than to the details.
        match page {
            Page::Details => {}
            Page::Shared => details.pages.replace(&[details.shared_page()]),
            Page::Safety => details.pages.replace(&[details.safety_page()]),
        }
        // What changed while another dialog was over this one.
        let watching = ui.window.connect_visible_dialog_notify(clone!(
            #[weak]
            details,
            move |_| details.refresh()
        ));
        // Until it's closed.
        let keep = RefCell::new(Some((details.clone(), watching)));
        dialog.connect_closed(move |_| {
            if let Some((details, watching)) = keep.take() {
                details.ui.window.disconnect(watching);
            }
        });
        dialog.present(Some(&ui.window));
        details
    }

    pub fn close(&self) {
        self.dialog.close();
    }

    fn close_and(&self, then: impl FnOnce(Rc<ConversationView>) + 'static) {
        self.dialog.close();
        if let Some(view) = self.view.upgrade() {
            then(view);
        }
    }

    fn shared_page(&self) -> adw::NavigationPage {
        let (dialog, view) = (self.dialog.downgrade(), self.view.clone());
        let reveal: shared::Reveal = Rc::new(move |id: &str| {
            if let Some(dialog) = dialog.upgrade() {
                dialog.close();
            }
            if let Some(view) = view.upgrade() {
                view.show_message(id);
            }
        });
        shared::page(&self.ui, &self.id, reveal)
    }

    /// Draw it again if something changed.
    pub fn refresh(self: &Rc<Self>) {
        // Not under another dialog, which gives the keyboard back to what
        // had it here: that has to be there still.
        if self.drawn.borrow().is_some() && self.ui.window.visible_dialog().is_some_and(|top| top != self.dialog) {
            return;
        }
        let Ok(conversation) = self.ui.client.conversation(&self.id) else { return };
        let picture = self.ui.picture_of(&conversation);
        // Not for what isn't shown here.
        let shown = Conversation {
            unread: 0,
            marked_unread: false,
            last_activity: 0,
            last_message: None,
            last_sender: None,
            last_unsent: false,
            pinned: false,
            ..conversation.clone()
        };
        let wanted = Some((shown, picture.clone()));
        if *self.drawn.borrow() == wanted {
            return;
        }
        *self.drawn.borrow_mut() = wanted;
        let focused = self.place.root().and_then(|root| root.focus()).and_then(|focus| place_in(&focus, &self.place));
        self.place.set_child(Some(&self.content(&conversation, picture.as_ref())));
        // The keyboard stays where it was: with nowhere to go, Escape
        // wouldn't close this any more either.
        let Some(focused) = focused else { return };
        let details = Rc::downgrade(self);
        glib::idle_add_local_once(move || {
            let Some(details) = details.upgrade() else { return };
            let mut widget = details.place.clone().upcast::<gtk::Widget>();
            for index in focused {
                let Some(child) = dialogs::children(&widget).nth(index).or_else(|| widget.last_child()) else { break };
                widget = child;
            }
            dialogs::focus_quietly(&details.dialog, || {
                if !widget.grab_focus() {
                    details.place.child_focus(gtk::DirectionType::TabForward);
                }
            });
        });
    }

    fn say(&self, text: &str) {
        self.toasts.add_toast(dialogs::toast(text));
    }

    fn content(self: &Rc<Self>, conversation: &Conversation, picture: Option<&gdk::Texture>) -> gtk::Widget {
        let ui = &self.ui;
        let group = conversation.kind == ConversationKind::Group;
        let active = conversation.state == ConversationState::Active;
        let person = conversation.members.first().filter(|_| !group);
        let column = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(px(20))
            .margin_bottom(px(24))
            .margin_start(px(18))
            .margin_end(px(18))
            .build();

        let face = pictures::avatar(96, &conversation.title, picture);
        let head = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(px(4)).build();
        if group && active {
            // A click on it picks another.
            let badge = gtk::Image::builder()
                .icon_name("camera-photo-symbolic")
                .halign(gtk::Align::End)
                .valign(gtk::Align::End)
                .css_classes(["picture-badge"])
                .build();
            let over = gtk::Overlay::builder().child(&face).build();
            over.add_overlay(&badge);
            let change = gtk::Button::builder()
                .child(&over)
                .tooltip_text(if picture.is_some() { "Change Picture…" } else { "Choose Picture…" })
                .action_name("conv.picture")
                .halign(gtk::Align::Center)
                .css_classes(["flat", "circular", "picture-button"])
                .build();
            head.append(&change);
        } else {
            face.set_halign(gtk::Align::Center);
            head.append(&face);
        }
        let name = gtk::Label::builder()
            .label(&conversation.title)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .justify(gtk::Justification::Center)
            .margin_top(px(8))
            .css_classes(["details-name"])
            .build();
        head.append(&name);
        let under = match person {
            _ if conversation.state == ConversationState::Left => Some("You're no longer in it".to_owned()),
            _ if group => Some(people::count(conversation.members.len() + 1)),
            Some(person) if person.blocked => Some("Blocked".to_owned()),
            Some(person) if person.verified => Some("Safety number verified".to_owned()),
            _ => None,
        };
        let muted = conversation.muted.then(|| muted_note(conversation));
        for (text, class) in [(under, "dim-label"), (muted, "dim-label")] {
            if let Some(text) = text {
                head.append(&gtk::Label::builder().label(&text).wrap(true).css_classes([class]).build());
            }
        }
        column.append(&head);

        let buttons = gtk::Box::builder().spacing(px(8)).homogeneous(true).halign(gtk::Align::Center).build();
        if active {
            for (text, icon, video) in [("Call", "call-start-symbolic", false), ("Video", "camera-web-symbolic", true)]
            {
                let button = quick(text, icon);
                button.connect_clicked(clone!(
                    #[weak(rename_to = details)]
                    self,
                    move |_| details.close_and(move |view| view.start_call(video))
                ));
                buttons.append(&button);
            }
            if conversation.muted {
                let button = quick("Unmute", "notifications-symbolic");
                button.set_action_name(Some("conv.mute"));
                button.set_action_target_value(Some(&0i64.to_variant()));
                buttons.append(&button);
            } else {
                let times = gio::Menu::new();
                for (label, minutes) in MUTE_FOR {
                    times.append(Some(label), Some(&format!("conv.mute(int64 {minutes})")));
                }
                let button = gtk::MenuButton::builder()
                    .child(&quick_content("Mute", "notifications-disabled-symbolic"))
                    .tooltip_text("No notifications, except for calls")
                    .menu_model(&times)
                    .css_classes(["quick"])
                    .build();
                dialogs::hush_while_open(&button);
                buttons.append(&button);
            }
        }
        let search = quick("Search", "edit-find-symbolic");
        search.connect_clicked(clone!(
            #[weak(rename_to = details)]
            self,
            move |_| details.close_and(|view| view.open_find())
        ));
        buttons.append(&search);
        column.append(&buttons);

        let things = adw::PreferencesGroup::new();
        let all = link_row("Photos, Files and Links", "folder-pictures-symbolic");
        all.connect_activated(clone!(
            #[weak(rename_to = details)]
            self,
            move |_| details.pages.push(&details.shared_page())
        ));
        things.add(&all);
        let photos = ui.client.shared(&self.id, SharedKind::Media, None, 12).unwrap_or_default();
        if !photos.is_empty() {
            let strip = gtk::Box::builder().spacing(px(6)).margin_top(px(10)).margin_bottom(px(10)).build();
            strip.set_margin_start(px(12));
            strip.set_margin_end(px(12));
            for message in &photos {
                strip.append(&shared::tile(ui, message, 76, None));
            }
            let scroller = gtk::ScrolledWindow::builder()
                .child(&strip)
                .vscrollbar_policy(gtk::PolicyType::Never)
                .hscrollbar_policy(gtk::PolicyType::External)
                .build();
            sideways(&scroller);
            let row = adw::PreferencesRow::builder().child(&scroller).activatable(false).focusable(false).build();
            things.add(&row);
        }
        let safety = link_row(if group { "Safety Numbers" } else { "Safety Number" }, "security-high-symbolic");
        safety.connect_activated(clone!(
            #[weak(rename_to = details)]
            self,
            move |_| details.pages.push(&details.safety_page())
        ));
        things.add(&safety);
        column.append(&things);

        if group {
            column.append(&self.people(conversation, active));
        }
        let more = adw::PreferencesGroup::new();
        if group && active {
            more.add(&action_row("Rename Group…", "document-edit-symbolic", "conv.rename", false));
            if picture.is_some() {
                more.add(&action_row("Remove Picture", "user-trash-symbolic", "conv.remove-picture", false));
            }
            more.add(&action_row("Leave Group…", "system-log-out-symbolic", "conv.leave", true));
            column.append(&more);
        } else if group && conversation.state == ConversationState::Left {
            more.add(&action_row("Delete Chat…", "user-trash-symbolic", "conv.forget", true));
            column.append(&more);
        } else if let Some(person) = person {
            let block = if person.blocked { "Unblock" } else { "Block" };
            let block = action_row(
                &format!("{block} {}{}", person.username, if person.blocked { "" } else { "…" }),
                "action-unavailable-symbolic",
                if person.blocked { "conv.unblock" } else { "conv.block" },
                !person.blocked,
            );
            more.add(&block);
            more.add(&action_row(
                &format!("Report {}…", person.username),
                "dialog-warning-symbolic",
                "conv.report",
                true,
            ));
            column.append(&more);
        }
        column.upcast()
    }

    fn people(self: &Rc<Self>, conversation: &Conversation, active: bool) -> adw::PreferencesGroup {
        let ui = &self.ui;
        let people = adw::PreferencesGroup::builder().title("People").build();
        if active {
            let add = gtk::Button::builder()
                .icon_name("contact-new-symbolic")
                .tooltip_text("Add People…")
                .action_name("conv.add-people")
                .css_classes(["flat"])
                .build();
            people.set_header_suffix(Some(&add));
        }
        let me = ui.client.account();
        let row = crate::people::row("You", None);
        row.set_subtitle(&glib::markup_escape_text(&me.username));
        // Their own picture and colour, rather than the one "You" would have.
        if let Some(face) = find_avatar(row.upcast_ref()) {
            face.set_text(Some(&me.username));
            face.set_custom_image(ui.picture(&me.user_id).as_ref());
        }
        people.add(&row);
        for person in &conversation.members {
            let row = crate::people::row(&person.username, ui.picture(&person.user_id).as_ref());
            if person.blocked {
                row.set_subtitle("Blocked");
            } else if person.verified {
                row.set_subtitle("Safety number verified");
            }
            if !person.blocked {
                row.set_activatable(true);
                row.set_tooltip_text(Some(&format!("Message {}", person.username)));
                let username = person.username.clone();
                row.connect_activated(clone!(
                    #[weak(rename_to = details)]
                    self,
                    move |_| details.message(&username)
                ));
            }
            row.add_suffix(&self.person_menu(person, active));
            people.add(&row);
        }
        people
    }

    fn message(&self, username: &str) {
        self.dialog.close();
        glib::spawn_future_local(self.ui.clone().start_dm(username.to_owned()));
    }

    fn person_menu(self: &Rc<Self>, person: &Person, active: bool) -> gtk::MenuButton {
        let menu = gio::Menu::new();
        if person.blocked {
            menu.append(Some("Unblock"), Some("person.unblock"));
        } else {
            menu.append(Some("Message"), Some("person.message"));
        }
        let against = gio::Menu::new();
        if active {
            against.append(Some("Remove from Group…"), Some("person.remove"));
        }
        if !person.blocked {
            against.append(Some("Block…"), Some("person.block"));
        }
        against.append(Some("Report…"), Some("person.report"));
        menu.append_section(None, &against);
        let button = gtk::MenuButton::builder()
            .icon_name("view-more-symbolic")
            .tooltip_text("More")
            .valign(gtk::Align::Center)
            .menu_model(&menu)
            .css_classes(["flat"])
            .build();
        dialogs::hush_while_open(&button);
        let actions = gio::SimpleActionGroup::new();
        let add = |name: &str, run: fn(Rc<Self>, Person)| {
            let action = gio::SimpleAction::new(name, None);
            let person = person.clone();
            action.connect_activate(clone!(
                #[weak(rename_to = details)]
                self,
                move |_, _| run(details, person.clone())
            ));
            actions.add_action(&action);
        };
        add("message", |details, person| details.message(&person.username));
        add("remove", |details, person| drop(glib::spawn_future_local(details.remove(person))));
        add("block", |details, person| drop(glib::spawn_future_local(details.block(person))));
        add("unblock", |details, person| drop(glib::spawn_future_local(details.unblock(person))));
        add("report", |details, person| drop(glib::spawn_future_local(details.report(person))));
        button.insert_action_group("person", Some(&actions));
        button
    }

    /// Block someone in a group: it stays, but what they write in it isn't shown.
    async fn block(self: Rc<Self>, person: Person) {
        let sure = dialogs::confirm(
            &self.dialog,
            &format!("Block {}?", person.username),
            "They can't message or call you, and you won't see what they write in groups. They aren't told. You can \
             unblock them in Settings, under Blocked People.",
            "Block",
        )
        .await;
        if !sure {
            return;
        }
        let (client, user_id) = (self.ui.client.clone(), person.user_id);
        match rt::run(async move { client.block(&user_id).await }).await {
            Ok(()) => self.refresh(),
            Err(error) => self.say(&error.to_string()),
        }
    }

    async fn unblock(self: Rc<Self>, person: Person) {
        let (client, user_id) = (self.ui.client.clone(), person.user_id);
        match rt::run(async move { client.unblock(&user_id).await }).await {
            Ok(()) => self.refresh(),
            Err(error) => self.say(&error.to_string()),
        }
    }

    async fn report(self: Rc<Self>, person: Person) {
        match report(&self.ui, &self.dialog, &person).await {
            None => {}
            Some(Ok(_)) => {
                self.say("Report sent.");
                self.refresh();
            }
            Some(Err(error)) => self.say(&error),
        }
    }

    async fn remove(self: Rc<Self>, person: Person) {
        let sure = dialogs::confirm(
            &self.dialog,
            &format!("Remove {}?", person.username),
            "They won't get this group's messages any more. You can add them back later.",
            "Remove",
        )
        .await;
        if !sure {
            return;
        }
        let (client, id, user_id) = (self.ui.client.clone(), self.id.clone(), person.user_id);
        match rt::run(async move { client.remove_member(&id, &user_id).await }).await {
            Ok(()) => self.refresh(),
            Err(error) => self.say(&error.to_string()),
        }
    }

    fn safety_page(&self) -> adw::NavigationPage {
        let several = self.ui.client.conversation(&self.id).is_ok_and(|chat| chat.kind == ConversationKind::Group);
        let title = if several { "Safety Numbers" } else { "Safety Number" };
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&safety_numbers(&self.ui, &self.id)));
        adw::NavigationPage::builder().title(title).tag("safety").child(&toolbar).build()
    }
}

/// The way to a widget from one it's in: which child of each.
fn place_in(widget: &gtk::Widget, within: &impl IsA<gtk::Widget>) -> Option<Vec<usize>> {
    let mut way = Vec::new();
    let mut widget = widget.clone();
    while widget != *within.upcast_ref::<gtk::Widget>() {
        let parent = widget.parent()?;
        way.push(dialogs::children(&parent).position(|child| child == widget)?);
        widget = parent;
    }
    way.reverse();
    Some(way)
}

/// One of the things most done with a conversation, side by side at the top.
fn quick(text: &str, icon: &str) -> gtk::Button {
    gtk::Button::builder().child(&quick_content(text, icon)).css_classes(["quick"]).build()
}

fn quick_content(text: &str, icon: &str) -> gtk::Box {
    let content =
        gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(px(6)).width_request(px(64)).build();
    content.append(&gtk::Image::from_icon_name(icon));
    content.append(&gtk::Label::builder().label(text).css_classes(["caption-heading"]).build());
    content
}

/// A row that leads to another page.
fn link_row(title: &str, icon: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder().title(title).activatable(true).build();
    row.add_prefix(&gtk::Image::from_icon_name(icon));
    row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    row
}

/// A row that does one of the conversation's actions.
fn action_row(title: &str, icon: &str, action: &str, danger: bool) -> adw::ActionRow {
    let row =
        adw::ActionRow::builder().title(glib::markup_escape_text(title)).activatable(true).action_name(action).build();
    row.add_prefix(&gtk::Image::from_icon_name(icon));
    if danger {
        row.add_css_class("danger");
    }
    row
}

fn find_avatar(widget: &gtk::Widget) -> Option<adw::Avatar> {
    if let Some(avatar) = widget.downcast_ref::<adw::Avatar>() {
        return Some(avatar.clone());
    }
    let mut child = widget.first_child();
    while let Some(current) = child {
        if let Some(found) = find_avatar(&current) {
            return Some(found);
        }
        child = current.next_sibling();
    }
    None
}

/// The mouse wheel moves a strip that only goes sideways.
fn sideways(scroller: &gtk::ScrolledWindow) {
    let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
    wheel.set_propagation_phase(gtk::PropagationPhase::Capture);
    wheel.connect_scroll(clone!(
        #[weak]
        scroller,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |wheel, _, down| {
            if wheel.unit() != gdk::ScrollUnit::Wheel {
                return glib::Propagation::Proceed;
            }
            let along = scroller.hadjustment();
            let end = along.upper() - along.page_size();
            // At its end the page around it scrolls.
            if (down > 0.0 && along.value() >= end) || (down < 0.0 && along.value() <= 0.0) {
                return glib::Propagation::Proceed;
            }
            along.set_value((along.value() + down * 80.0).clamp(0.0, end.max(0.0)));
            glib::Propagation::Stop
        }
    ));
    scroller.add_controller(wheel);
}

fn safety_numbers(ui: &Rc<Ui>, conversation_id: &str) -> gtk::Widget {
    let page = adw::PreferencesPage::new();
    page.set_description(
        "Compare these numbers with each person, face to face or on a call. If they match, nobody is reading along: \
         turn on Verified. You'll be warned if they ever change.",
    );
    let members = ui.client.conversation(conversation_id).map(|chat| chat.members).unwrap_or_default();
    for person in members {
        let number = ui.client.safety_number(&person.user_id).unwrap_or_else(|_| "Unknown".into());
        let group = adw::PreferencesGroup::builder().title(glib::markup_escape_text(&person.username)).build();
        let digits = gtk::Label::builder()
            .label(in_lines(&number))
            // Still selected with the mouse, but not all at once as the page opens.
            .selectable(true)
            .can_focus(false)
            .justify(gtk::Justification::Center)
            .css_classes(["safety-number", "numeric"])
            .margin_top(px(14))
            .margin_bottom(px(14))
            .build();
        group.add(&adw::PreferencesRow::builder().child(&digits).activatable(false).focusable(false).build());
        let verified = adw::SwitchRow::builder().title("Verified").active(person.verified).build();
        verified.connect_active_notify(clone!(
            #[weak]
            ui,
            move |row| {
                if let Err(error) = ui.client.set_verified(&person.user_id, row.is_active()) {
                    ui.toast(&error.to_string());
                }
            }
        ));
        group.add(&verified);
        page.add(&group);
    }
    page.upcast()
}

/// Groups of digits, four to a line: easier to read out to someone.
fn in_lines(number: &str) -> String {
    let groups: Vec<&str> = number.split_whitespace().collect();
    groups.chunks(4).map(|line| line.join("  ")).collect::<Vec<_>>().join("\n")
}

/// What a report can be for.
const REASONS: [&str; 6] = [
    "Spam or a scam",
    "Harassment or threats",
    "Sexual content I didn't want",
    "Harming a child",
    "Something else illegal",
    "Other",
];

/// Tell the people who run the server about someone; `true` if they were
/// blocked too. Nothing if it was called off.
pub async fn report(ui: &Rc<Ui>, parent: &impl IsA<gtk::Widget>, person: &Person) -> Option<Result<bool, String>> {
    let reasons = adw::PreferencesGroup::new();
    let mut first: Option<gtk::CheckButton> = None;
    let mut buttons = Vec::new();
    for reason in REASONS {
        let button = gtk::CheckButton::builder().valign(gtk::Align::Center).build();
        button.set_group(first.as_ref());
        if first.is_none() {
            button.set_active(true);
            first = Some(button.clone());
        }
        let row = adw::ActionRow::builder().title(reason).activatable_widget(&button).build();
        row.add_prefix(&button);
        reasons.add(&row);
        buttons.push((reason, button));
    }
    let also = adw::PreferencesGroup::new();
    let note = adw::EntryRow::builder().title("Details (optional)").build();
    also.add(&note);
    let block = adw::SwitchRow::builder()
        .title(format!("Block {}", glib::markup_escape_text(&person.username)))
        .active(!person.blocked)
        .visible(!person.blocked)
        .build();
    also.add(&block);
    let content = gtk::Box::new(gtk::Orientation::Vertical, px(18));
    content.append(&reasons);
    content.append(&also);
    let dialog = adw::AlertDialog::new(
        Some(&format!("Report {}", person.username)),
        Some(&format!(
            "This goes to the people who run this Tether server, with your username. They can't read your \
             conversations, only what you send here. {} isn't told.",
            person.username
        )),
    );
    dialog.set_extra_child(Some(&content));
    dialog.add_responses(&[("cancel", "Cancel"), ("send", "Send")]);
    dialog.set_response_appearance("send", adw::ResponseAppearance::Destructive);
    dialog.set_close_response("cancel");
    if dialog.choose_future(Some(parent)).await != "send" {
        return None;
    }
    let reason = buttons.iter().find(|(_, button)| button.is_active()).map_or(REASONS[5], |(reason, _)| *reason);
    let note = note.text().trim().to_owned();
    let reason = if note.is_empty() { reason.to_owned() } else { format!("{reason}: {note}") };
    let (client, user_id, block) = (ui.client.clone(), person.user_id.clone(), block.is_active());
    let result = rt::run(async move {
        // Blocked first: that can be repeated, and a report shouldn't be sent twice.
        if block {
            client.block(&user_id).await?;
        }
        client.report(&user_id, &reason, Vec::new()).await
    })
    .await;
    Some(result.map(|()| block).map_err(|error| format!("Couldn't send the report: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safety_numbers_come_in_lines() {
        assert_eq!(in_lines("1 2 3 4 5 6"), "1  2  3  4\n5  6");
    }
}
