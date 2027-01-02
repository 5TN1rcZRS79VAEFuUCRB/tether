//! What was shared in a conversation: its photos and videos, its files and
//! its links, the newest first.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use adw::prelude::*;
use gtk::{
    gio,
    glib::{self, clone},
};
use tether_core::{Attachment, Message, MessageBody, SharedKind, SharedLink};

use crate::{clock, dialogs, files, forward, look, ui::Ui, viewer, zoom::px};

/// How many come at a time.
const PAGE: u32 = 60;
/// How big the squares are.
const TILE: i32 = 108;
/// So round are its corners.
const ROUND: i32 = 10;

/// Shows a message in its conversation.
pub type Reveal = Rc<dyn Fn(&str)>;

/// Three pages in one, for a dialog. `reveal` shows a message where it is.
pub fn page(ui: &Rc<Ui>, conversation_id: &str, reveal: Reveal) -> adw::NavigationPage {
    let stack = adw::ViewStack::builder().enable_transitions(true).transition_duration(120).build();
    let add = |name: &str, title: &str, icon: &str, child: gtk::Widget| {
        stack.add_titled_with_icon(&child, Some(name), title, icon);
    };
    add("photos", "Photos", "image-x-generic-symbolic", photos(ui, conversation_id, &reveal));
    add("files", "Files", "text-x-generic-symbolic", list(ui, conversation_id, &reveal, Kind::Files));
    add("links", "Links", "insert-link-symbolic", list(ui, conversation_id, &reveal, Kind::Links));
    let switcher = adw::ViewSwitcher::builder().stack(&stack).policy(adw::ViewSwitcherPolicy::Wide).build();
    let bar = gtk::Box::builder().halign(gtk::Align::Center).margin_bottom(px(6)).build();
    bar.append(&switcher);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.add_top_bar(&bar);
    toolbar.set_content(Some(&stack));
    adw::NavigationPage::builder().title("Photos, Files and Links").tag("shared").child(&toolbar).build()
}

fn nothing(icon: &str, text: &str) -> gtk::Widget {
    let page = adw::StatusPage::builder().icon_name(icon).description(text).build();
    page.add_css_class("compact");
    page.upcast()
}

/// "December", or "December 2025".
fn month(milliseconds: i64) -> String {
    let (Ok(at), Ok(now)) = (glib::DateTime::from_unix_local(milliseconds / 1000), glib::DateTime::now_local()) else {
        return String::new();
    };
    at.format(if at.year() == now.year() { "%B" } else { "%B %Y" }).map(Into::into).unwrap_or_default()
}

/// Runs `more` whenever the end comes near, and once at the start.
fn endless(scroller: &gtk::ScrolledWindow, more: impl Fn() + 'static) {
    let more = Rc::new(more);
    let adjustment = scroller.vadjustment();
    let near = clone!(
        #[strong]
        more,
        move |adjustment: &gtk::Adjustment| {
            // Nothing laid out yet, or out of sight.
            if adjustment.page_size() > 0.0 && adjustment.value() + adjustment.page_size() * 2.0 >= adjustment.upper() {
                more();
            }
        }
    );
    // Not from inside the layout that caused it.
    let queued = Rc::new(Cell::new(false));
    let later = move |adjustment: &gtk::Adjustment| {
        if queued.replace(true) {
            return;
        }
        let (queued, near, adjustment) = (queued.clone(), near.clone(), adjustment.clone());
        glib::idle_add_local_once(move || {
            queued.set(false);
            near(&adjustment);
        });
    };
    let also = later.clone();
    adjustment.connect_value_changed(later);
    adjustment.connect_changed(also);
    more();
}

fn photos(ui: &Rc<Ui>, conversation_id: &str, reveal: &Reveal) -> gtk::Widget {
    let column = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .margin_start(px(12))
        .margin_end(px(12))
        .margin_bottom(px(18))
        .build();
    let scroller =
        gtk::ScrolledWindow::builder().child(&column).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();
    let stack = gtk::Stack::new();
    stack.add_named(&scroller, Some("some"));
    stack.add_named(
        &nothing("image-x-generic-symbolic", "Photos and videos sent in this chat show up here."),
        Some("none"),
    );
    // All shown so far, for going from one to the next.
    let shown: Rc<RefCell<Vec<Message>>> = Rc::default();
    let last: Rc<RefCell<Option<(String, gtk::FlowBox)>>> = Rc::default();
    let done = Cell::new(false);
    let id = conversation_id.to_owned();
    endless(
        &scroller,
        clone!(
            #[weak]
            ui,
            #[weak]
            stack,
            #[strong]
            reveal,
            move || {
                if done.get() {
                    return;
                }
                let before = shown.borrow().last().map(|message| message.received_at);
                let next = ui.client.shared(&id, SharedKind::Media, before, PAGE).unwrap_or_default();
                done.set((next.len() as u32) < PAGE);
                for message in next {
                    let month = month(message.sent_at);
                    if last.borrow().as_ref().is_none_or(|(title, _)| *title != month) {
                        let heading = gtk::Label::builder().label(&month).xalign(0.0).margin_top(px(12)).build();
                        heading.set_margin_bottom(px(6));
                        heading.set_margin_start(px(4));
                        heading.add_css_class("heading");
                        column.append(&heading);
                        let grid = gtk::FlowBox::builder()
                            .selection_mode(gtk::SelectionMode::None)
                            .homogeneous(true)
                            .valign(gtk::Align::Start)
                            .vexpand(false)
                            .min_children_per_line(3)
                            .max_children_per_line(12)
                            .column_spacing(px(4) as u32)
                            .row_spacing(px(4) as u32)
                            .build();
                        column.append(&grid);
                        *last.borrow_mut() = Some((month, grid));
                    }
                    if let Some((_, grid)) = last.borrow().as_ref() {
                        let holder =
                            gtk::FlowBoxChild::builder().child(&tile(&ui, &message, TILE, Some(&reveal))).build();
                        // The button inside is what's pressed.
                        holder.set_focusable(false);
                        grid.append(&holder);
                    }
                    shown.borrow_mut().push(message);
                }
                stack.set_visible_child_name(if shown.borrow().is_empty() { "none" } else { "some" });
            }
        ),
    );
    stack.upcast()
}

/// A photo or video as a small square; a click shows it large. With
/// `reveal`, a right click has more to do with it.
pub fn tile(ui: &Rc<Ui>, message: &Message, side: i32, reveal: Option<&Reveal>) -> gtk::Widget {
    let MessageBody::Attachment(attachment) = &message.body else { return gtk::Box::default().upcast() };
    let picture = gtk::Picture::builder()
        .content_fit(gtk::ContentFit::Cover)
        .can_shrink(true)
        .hexpand(true)
        .vexpand(true)
        .build();
    let video = files::is_video(attachment);
    // It only lies over that: a tall one doesn't make the tile any higher.
    let over = gtk::Overlay::new();
    over.add_overlay(&picture);
    if video || !files::viewable(attachment) {
        let mark = gtk::Image::builder()
            .icon_name(if video { "media-playback-start-symbolic" } else { "image-x-generic-symbolic" })
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .css_classes(["osd", "tile-mark"])
            .build();
        over.add_overlay(&mark);
    }
    let what = if video { "Video" } else { "Photo" };
    let who = if message.outgoing { "you" } else { &message.sender_username };
    let button = gtk::Button::builder()
        .child(&over)
        .tooltip_text(format!("{what} from {who}, {}", clock::brief(message.sent_at)))
        .width_request(px(side))
        .height_request(px(side))
        .overflow(gtk::Overflow::Hidden)
        .css_classes(["flat", "tile"])
        .build();
    button.connect_clicked(clone!(
        #[weak]
        ui,
        #[strong]
        message,
        #[strong]
        attachment,
        move |button| {
            if files::viewable(&attachment) {
                viewer::show(&ui, &message, button);
            } else {
                glib::spawn_future_local(files::open(ui, attachment.clone()));
            }
        }
    ));
    let sight = viewer::Sight { attachment: attachment.clone(), message: Some(message.clone()) };
    viewer::remember(&picture, &sight.what(), px(ROUND));
    viewer::brought_by(
        &picture,
        clone!(
            #[weak]
            button,
            move || {
                let list = button.ancestor(gtk::Viewport::static_type()).and_downcast::<gtk::Viewport>();
                if let Some(list) = list {
                    list.scroll_to(&button, None);
                }
            }
        ),
    );
    if let Some(reveal) = reveal {
        add_menu(ui, button.upcast_ref(), message, Some(attachment), None, reveal);
    }
    let attachment = attachment.clone();
    glib::spawn_future_local(clone!(
        #[weak]
        ui,
        #[weak]
        picture,
        async move {
            let there = picture.downgrade();
            let wanted = || there.upgrade().is_some_and(|picture| picture.root().is_some());
            if let Some(texture) = files::thumbnail(&ui, &attachment, wanted).await {
                look::arrive(&picture, &texture, |_| ());
            }
        }
    ));
    button.upcast()
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Files,
    Links,
}

fn list(ui: &Rc<Ui>, conversation_id: &str, reveal: &Reveal, kind: Kind) -> gtk::Widget {
    let rows = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).valign(gtk::Align::Start).build();
    rows.add_css_class("boxed-list");
    rows.set_margin_start(px(12));
    rows.set_margin_end(px(12));
    rows.set_margin_top(px(6));
    rows.set_margin_bottom(px(18));
    let scroller =
        gtk::ScrolledWindow::builder().child(&rows).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();
    let stack = gtk::Stack::new();
    stack.add_named(&scroller, Some("some"));
    let empty = match kind {
        Kind::Files => nothing("text-x-generic-symbolic", "Files sent in this chat show up here."),
        Kind::Links => nothing("insert-link-symbolic", "Links sent in this chat show up here."),
    };
    stack.add_named(&empty, Some("none"));
    let before: Cell<Option<i64>> = Cell::new(None);
    let done = Cell::new(false);
    let id = conversation_id.to_owned();
    endless(
        &scroller,
        clone!(
            #[weak]
            ui,
            #[weak]
            rows,
            #[weak]
            stack,
            #[strong]
            reveal,
            move || {
                if done.get() {
                    return;
                }
                let count = match kind {
                    Kind::Files => {
                        let next = ui.client.shared(&id, SharedKind::Files, before.get(), PAGE).unwrap_or_default();
                        for message in &next {
                            before.set(Some(message.received_at));
                            rows.append(&file_row(&ui, message, &reveal));
                        }
                        next.len()
                    }
                    Kind::Links => {
                        let next = ui.client.shared_links(&id, before.get(), PAGE).unwrap_or_default();
                        for link in &next {
                            before.set(Some(link.message.received_at));
                            rows.append(&link_row(&ui, link, &reveal));
                        }
                        next.len()
                    }
                };
                done.set((count as u32) < PAGE);
                stack.set_visible_child_name(if rows.first_child().is_none() { "none" } else { "some" });
            }
        ),
    );
    stack.upcast()
}

/// "carol, Dec 3".
fn from(message: &Message) -> String {
    let who = if message.outgoing { "You" } else { &message.sender_username };
    format!("{who}, {}", clock::brief(message.sent_at))
}

fn file_row(ui: &Rc<Ui>, message: &Message, reveal: &Reveal) -> gtk::Widget {
    let MessageBody::Attachment(attachment) = &message.body else { return gtk::Box::default().upcast() };
    let row = adw::ActionRow::builder()
        .title(glib::markup_escape_text(&attachment.name))
        .title_lines(1)
        .subtitle(format!("{} · {}", glib::format_size(attachment.size), glib::markup_escape_text(&from(message))))
        .activatable(true)
        .tooltip_text(if files::can_open(attachment) { "Open" } else { "Save" })
        .build();
    let icon = gtk::Image::from_icon_name(files::icon_of(attachment));
    icon.add_css_class("file-icon");
    icon.set_valign(gtk::Align::Center);
    row.add_prefix(&icon);
    row.add_suffix(&more_button(ui, message, Some(attachment), None, reveal));
    row.connect_activated(clone!(
        #[weak]
        ui,
        #[strong]
        attachment,
        move |_| drop(glib::spawn_future_local(files::open(ui, attachment.clone())))
    ));
    row.upcast()
}

fn link_row(ui: &Rc<Ui>, link: &SharedLink, reveal: &Reveal) -> gtk::Widget {
    let address = link.url.split_once("://").map_or(link.url.as_str(), |(_, rest)| rest);
    let address = address.trim_start_matches("www.").trim_end_matches('/');
    let from = from(&link.message);
    let (title, under) = match &link.title {
        Some(title) => (title.as_str(), format!("{address} · {from}")),
        None => (address, from),
    };
    let row = adw::ActionRow::builder()
        .title(glib::markup_escape_text(title))
        .title_lines(2)
        .subtitle(glib::markup_escape_text(&under))
        .subtitle_lines(2)
        .activatable(true)
        .tooltip_text(&link.url)
        .build();
    row.add_suffix(&more_button(ui, &link.message, None, Some(&link.url), reveal));
    let url = link.url.clone();
    row.connect_activated(clone!(
        #[weak]
        ui,
        move |_| gtk::UriLauncher::new(&url).launch(Some(&ui.window), gio::Cancellable::NONE, |_| {})
    ));
    row.upcast()
}

fn menu_of(attachment: Option<&Attachment>, link: Option<&str>) -> gio::Menu {
    let menu = gio::Menu::new();
    menu.append(Some("Show in Chat"), Some("shared.reveal"));
    if link.is_some() {
        menu.append(Some("Copy Link"), Some("shared.copy"));
    }
    menu.append(Some("Forward…"), Some("shared.forward"));
    if attachment.is_some() {
        menu.append(Some("Save…"), Some("shared.save"));
    }
    menu
}

fn actions(
    ui: &Rc<Ui>,
    widget: &gtk::Widget,
    message: &Message,
    attachment: Option<&Attachment>,
    link: Option<&str>,
    reveal: &Reveal,
) {
    let group = gio::SimpleActionGroup::new();
    let add = |name: &str, run: Box<dyn Fn(Rc<Ui>)>| {
        let action = gio::SimpleAction::new(name, None);
        action.connect_activate(clone!(
            #[weak]
            ui,
            move |_, _| run(ui)
        ));
        group.add_action(&action);
    };
    let (id, show) = (message.id.clone(), reveal.clone());
    add("reveal", Box::new(move |_| show(&id)));
    let (chat, id) = (message.conversation_id.clone(), message.id.clone());
    add("forward", Box::new(move |ui| forward::show(&ui, &chat, vec![id.clone()])));
    if let Some(link) = link {
        let link = link.to_owned();
        add("copy", Box::new(move |ui| ui.window.clipboard().set_text(&link)));
    }
    if let Some(attachment) = attachment {
        let attachment = attachment.clone();
        add(
            "save",
            Box::new(move |ui| {
                let window = ui.window.clone().upcast();
                glib::spawn_future_local(files::save(ui, window, attachment.clone()));
            }),
        );
    }
    widget.insert_action_group("shared", Some(&group));
}

fn more_button(
    ui: &Rc<Ui>,
    message: &Message,
    attachment: Option<&Attachment>,
    link: Option<&str>,
    reveal: &Reveal,
) -> gtk::MenuButton {
    let button = gtk::MenuButton::builder()
        .icon_name("view-more-symbolic")
        .tooltip_text("More")
        .valign(gtk::Align::Center)
        .menu_model(&menu_of(attachment, link))
        .css_classes(["flat"])
        .build();
    dialogs::hush_while_open(&button);
    actions(ui, button.upcast_ref(), message, attachment, link, reveal);
    button
}

/// The same on a right click, or a long press.
fn add_menu(
    ui: &Rc<Ui>,
    widget: &gtk::Widget,
    message: &Message,
    attachment: Option<&Attachment>,
    link: Option<&str>,
    reveal: &Reveal,
) {
    let (attachment, link) = (attachment.cloned(), link.map(str::to_owned));
    let menu = menu_of(attachment.as_ref(), link.as_deref());
    dialogs::add_context_menu(
        widget,
        clone!(
            #[weak]
            ui,
            #[strong]
            message,
            #[strong]
            reveal,
            #[upgrade_or]
            None,
            move |popover| {
                actions(&ui, popover, &message, attachment.as_ref(), link.as_deref(), &reveal);
                Some(menu.clone())
            }
        ),
    );
}
