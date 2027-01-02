//! Sending messages on to other conversations.

use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;
use gtk::glib::{self, clone};
use tether_core::{Conversation, ConversationState};

use crate::{dialogs, look, people, rt, ui::Ui, zoom::px};

/// Choose where to send these messages on to, and do.
pub fn show(ui: &Rc<Ui>, from: &str, messages: Vec<String>) {
    let chats: Vec<Conversation> = ui
        .client
        .conversations()
        .unwrap_or_default()
        .into_iter()
        .filter(|conversation| conversation.state == ConversationState::Active)
        .collect();
    let search = gtk::SearchEntry::builder().placeholder_text("Search").search_delay(0).build();
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
    list.add_css_class("navigation-sidebar");
    list.add_css_class("picker");
    let nothing = adw::StatusPage::builder().icon_name("edit-find-symbolic").title("No Chats Found").build();
    nothing.add_css_class("compact");
    list.set_placeholder(Some(&nothing));
    let send = gtk::Button::builder().label("Send").sensitive(false).build();
    send.add_css_class("suggested-action");
    send.add_css_class("pill");
    let chosen: Rc<RefCell<Vec<Conversation>>> = Rc::default();
    let count = clone!(
        #[weak]
        send,
        #[strong]
        chosen,
        move || {
            let chosen = chosen.borrow();
            send.set_sensitive(!chosen.is_empty());
            send.set_label(&match chosen.as_slice() {
                [] => "Send".to_owned(),
                [only] => format!("Send to {}", shorter(&only.title)),
                several => format!("Send to {} Chats", several.len()),
            });
        }
    );
    let mut ticks = Vec::new();
    for chat in chats {
        let tick = gtk::CheckButton::builder().valign(gtk::Align::Center).can_focus(false).build();
        tick.add_css_class("selection-mode");
        let row = people::row(&chat.title, ui.picture_of(&chat).as_ref());
        row.add_suffix(&tick);
        row.set_activatable_widget(Some(&tick));
        row.set_widget_name(&names(&chat));
        ticks.push((chat.id.clone(), tick.clone()));
        tick.connect_toggled(clone!(
            #[strong]
            chosen,
            #[strong]
            count,
            move |tick| {
                chosen.borrow_mut().retain(|other| other.id != chat.id);
                if tick.is_active() {
                    chosen.borrow_mut().push(chat.clone());
                }
                count();
            }
        ));
        list.append(&row);
    }
    list.set_filter_func(clone!(
        #[weak]
        search,
        #[upgrade_or]
        true,
        move |row| row.widget_name().contains(&search.text().trim().to_lowercase())
    ));
    search.connect_search_changed(clone!(
        #[weak]
        list,
        move |_| {
            look::turn(&list);
            list.invalidate_filter();
        }
    ));
    // Enter ticks the first one found, and sends when nothing's typed.
    search.connect_activate(clone!(
        #[weak]
        list,
        #[weak]
        send,
        move |search| {
            if search.text().trim().is_empty() {
                if send.is_sensitive() {
                    send.emit_clicked();
                }
                return;
            }
            let first = (0..)
                .map_while(|at| list.row_at_index(at))
                .find(|row| row.is_child_visible())
                .and_then(|row| row.downcast::<adw::ActionRow>().ok());
            if let Some(row) = first {
                adw::prelude::ActionRowExt::activate(&row);
                search.set_text("");
            }
        }
    ));
    let scroller =
        gtk::ScrolledWindow::builder().child(&list).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();
    let top = gtk::Box::builder().margin_start(px(12)).margin_end(px(12)).margin_bottom(px(6)).build();
    search.set_hexpand(true);
    top.append(&search);
    let bottom =
        gtk::Box::builder().margin_start(px(18)).margin_end(px(18)).margin_top(px(12)).margin_bottom(px(18)).build();
    send.set_hexpand(true);
    bottom.append(&send);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.add_top_bar(&top);
    toolbar.set_content(Some(&look::Melts::new(&scroller)));
    toolbar.add_bottom_bar(&bottom);
    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&toolbar));
    let dialog = adw::Dialog::builder()
        .title("Forward to…")
        .content_width(px(400))
        .content_height(px(560))
        .child(&toasts)
        .focus_widget(&search)
        .build();
    people::escape(&search, &dialog);
    let from = from.to_owned();
    send.connect_clicked(clone!(
        #[weak]
        ui,
        #[weak]
        dialog,
        #[weak]
        list,
        #[weak]
        toasts,
        move |send| {
            send.set_sensitive(false);
            send.set_label("Sending…");
            list.set_sensitive(false);
            let (from, messages, chosen, count, ticks) =
                (from.clone(), messages.clone(), chosen.borrow().clone(), count.clone(), ticks.clone());
            glib::spawn_future_local(async move {
                let mut failed = Vec::new();
                let mut worked = Vec::new();
                for chat in &chosen {
                    let (client, from, messages, to) =
                        (ui.client.clone(), from.clone(), messages.clone(), chat.id.clone());
                    match rt::run(async move { client.forward(&from, &messages, &to).await }).await {
                        Ok(()) => worked.push(chat.id.clone()),
                        Err(error) => {
                            tracing::info!("forwarding: {error}");
                            failed.push(chat.title.clone());
                        }
                    }
                }
                if failed.is_empty() {
                    dialog.close();
                    return ui.toast(&match chosen.as_slice() {
                        [only] => format!("Sent to {}.", only.title),
                        several => format!("Sent to {} chats.", several.len()),
                    });
                }
                // Trying again mustn't send it twice.
                for (_, tick) in ticks.iter().filter(|(id, _)| worked.contains(id)) {
                    tick.set_active(false);
                }
                list.set_sensitive(true);
                count();
                toasts.add_toast(dialogs::toast(&format!("Couldn't send it to {}.", failed.join(", "))));
            });
        }
    ));
    dialog.present(Some(&ui.window));
}

/// Its name and everyone in it, to search in.
pub fn names(chat: &Conversation) -> String {
    let mut names = chat.title.to_lowercase();
    for person in &chat.members {
        names += "\n";
        names += &person.username.to_lowercase();
    }
    names
}

fn shorter(title: &str) -> String {
    if title.chars().count() <= 24 {
        return title.to_owned();
    }
    title.chars().take(23).chain(['…']).collect()
}
