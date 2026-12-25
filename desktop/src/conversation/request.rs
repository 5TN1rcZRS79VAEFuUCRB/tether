//! What stands where the composer would when there's no writing (yet): a
//! message request to accept or not, or that you're no longer in it.

use super::*;

/// The bottom of the conversation, unless it's the composer.
pub(super) fn panel(ui: &Rc<Ui>, conversation: &Conversation) -> Option<gtk::Widget> {
    match conversation.state {
        ConversationState::Active => None,
        ConversationState::Request => Some(request(ui, conversation)),
        ConversationState::Left => Some(left(conversation)),
    }
}

fn left(conversation: &Conversation) -> gtk::Widget {
    let line = gtk::Box::builder().spacing(px(12)).halign(gtk::Align::Center).css_classes(["left-note"]).build();
    let what = if conversation.kind == ConversationKind::Group { "group" } else { "chat" };
    let note = gtk::Label::builder()
        .label(format!("You're no longer in this {what}."))
        .wrap(true)
        .css_classes(["dim-label"])
        .build();
    line.append(&note);
    if conversation.kind == ConversationKind::Group {
        let delete = gtk::Button::builder().label("Delete Chat…").action_name("conv.forget").build();
        delete.add_css_class("flat");
        line.append(&delete);
    }
    line.upcast()
}

fn request(ui: &Rc<Ui>, conversation: &Conversation) -> gtk::Widget {
    let group = conversation.kind == ConversationKind::Group;
    let names: Vec<&str> = conversation.members.iter().map(|member| member.username.as_str()).collect();
    let label = |text: &str, class: &str| {
        gtk::Label::builder()
            .label(text)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .justify(gtk::Justification::Center)
            .css_classes([class])
            .build()
    };
    let column =
        gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(px(6)).css_classes(["request"]).build();
    let face = pictures::avatar(56, &conversation.title, ui.picture_of(conversation).as_ref());
    face.set_halign(gtk::Align::Center);
    face.set_margin_bottom(px(4));
    column.append(&face);
    let (title, text) = if group {
        (
            format!("You were added to {}", conversation.title),
            format!("With {}. You can write here once you accept.", names.join(", ")),
        )
    } else {
        (
            format!("{} wants to message you", conversation.title),
            "You can write to each other once you accept. If you block them, they aren't told.".to_owned(),
        )
    };
    column.append(&label(&title, "title-4"));
    column.append(&label(&text, "dim-label"));
    let buttons =
        gtk::Box::builder().spacing(px(12)).homogeneous(true).halign(gtk::Align::Center).margin_top(px(10)).build();
    let button = |text: &str, classes: &[&str]| {
        let button = gtk::Button::builder().label(text).width_request(px(130)).build();
        button.add_css_class("pill");
        for class in classes {
            button.add_css_class(class);
        }
        buttons.append(&button);
        button
    };
    let no = button(if group { "Leave" } else { "Block" }, &["destructive-action"]);
    let yes = button("Accept", &["suggested-action"]);
    let id = conversation.id.clone();
    yes.connect_clicked(clone!(
        #[weak]
        ui,
        #[strong]
        id,
        move |_| match ui.client.accept_request(&id) {
            Ok(()) => {
                ui.read(&id);
                if let Some(view) = ui.view(&id) {
                    view.refresh_header();
                    view.reload();
                    view.focus_composer();
                }
            }
            Err(error) => ui.toast(&error.to_string()),
        }
    ));
    let person = conversation.members.first().filter(|_| !group).cloned();
    no.connect_clicked(clone!(
        #[weak]
        ui,
        #[weak]
        buttons,
        move |_| {
            buttons.set_sensitive(false);
            let (id, person) = (id.clone(), person.clone());
            glib::spawn_future_local(async move {
                let done = match person {
                    Some(person) => actions::block_person(&ui, &id, person).await,
                    None => decline(&ui, &id).await,
                };
                buttons.set_sensitive(!done);
            });
        }
    ));
    column.append(&buttons);
    if !group {
        let report = gtk::Button::builder().label("Report…").action_name("conv.report").build();
        report.add_css_class("flat");
        report.set_halign(gtk::Align::Center);
        column.append(&report);
    }
    column.upcast()
}

/// Out of a group you didn't ask to be in, and off the list.
async fn decline(ui: &Rc<Ui>, id: &str) -> bool {
    let (client, group) = (ui.client.clone(), id.to_owned());
    let result = rt::run(async move {
        client.leave(&group).await?;
        client.forget(&group)
    });
    match result.await {
        Ok(()) => {
            ui.close_if_open(id);
            true
        }
        Err(error) => {
            ui.toast(&error.to_string());
            false
        }
    }
}
