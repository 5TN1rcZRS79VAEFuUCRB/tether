//! First run: create an account, link this device to one, or restore one
//! with its recovery key.

use std::rc::Rc;

use adw::prelude::*;
use gtk::glib::{self, clone};
use tether_core::{Client, ClientConfig};

use crate::{default_server, platform, rt};

type Done = Rc<dyn Fn(Client)>;

fn entry_row(title: &str, text: &str) -> adw::EntryRow {
    let row = adw::EntryRow::builder().title(title).build();
    row.set_text(text);
    row
}

fn group(title: &str, rows: &[&adw::EntryRow]) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title(title).build();
    for row in rows {
        group.add(*row);
    }
    group
}

/// Things most people leave as they are, folded away.
fn options(device: &adw::EntryRow, server: &adw::EntryRow) -> adw::PreferencesGroup {
    let more = adw::ExpanderRow::builder().title("More Options").subtitle("Device name and server").build();
    more.add_row(device);
    more.add_row(server);
    let group = adw::PreferencesGroup::new();
    group.add(&more);
    group
}

fn page(title: &str, content: &impl IsA<gtk::Widget>) -> adw::NavigationPage {
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    let clamp = adw::Clamp::builder().maximum_size(480).child(content).build();
    let scroller = gtk::ScrolledWindow::builder().child(&clamp).vexpand(true).build();
    toolbar.set_content(Some(&scroller));
    adw::NavigationPage::builder().title(title).child(&toolbar).build()
}

fn column() -> gtk::Box {
    gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(24)
        .margin_top(24)
        .margin_bottom(24)
        .margin_start(12)
        .margin_end(12)
        .build()
}

fn pill(label: &str, suggested: bool) -> gtk::Button {
    let button = gtk::Button::builder().label(label).halign(gtk::Align::Center).build();
    button.add_css_class("pill");
    if suggested {
        button.add_css_class("suggested-action");
    }
    button
}

fn error_label() -> gtk::Label {
    let label = gtk::Label::builder().wrap(true).visible(false).build();
    label.add_css_class("error");
    label
}

pub fn show(window: &adw::ApplicationWindow, config: ClientConfig, done: impl Fn(Client) + 'static) {
    let done: Done = Rc::new(done);
    let navigation = adw::NavigationView::new();

    let welcome = adw::StatusPage::builder()
        .icon_name("tether-logo")
        .title("Welcome to Tether")
        .description("Private messages and calls, encrypted end to end.")
        .build();
    let buttons = gtk::Box::new(gtk::Orientation::Vertical, 12);
    let create = pill("Create Account", true);
    let link = pill("Link This Device", false);
    let restore = gtk::Button::builder().label("Restore with Recovery Key").halign(gtk::Align::Center).build();
    restore.add_css_class("flat");
    buttons.append(&create);
    buttons.append(&link);
    buttons.append(&restore);
    welcome.set_child(Some(&buttons));
    let welcome_toolbar = adw::ToolbarView::new();
    welcome_toolbar.add_top_bar(&adw::HeaderBar::builder().show_title(false).build());
    welcome_toolbar.set_content(Some(&welcome));
    navigation.add(&adw::NavigationPage::builder().title("Tether").child(&welcome_toolbar).build());

    let create_page = create_page(config.clone(), done.clone());
    let restore_page = restore_page(config.clone(), done.clone());
    let link_page = link_page(config, done);
    restore.connect_clicked(clone!(
        #[weak]
        navigation,
        move |_| navigation.push(&restore_page)
    ));
    create.connect_clicked(clone!(
        #[weak]
        navigation,
        move |_| navigation.push(&create_page)
    ));
    link.connect_clicked(clone!(
        #[weak]
        navigation,
        move |_| navigation.push(&link_page)
    ));
    window.set_content(Some(&navigation));
}

fn create_page(config: ClientConfig, done: Done) -> adw::NavigationPage {
    let username = entry_row("Username", "");
    let device = entry_row("Device name", &glib::host_name());
    let server = entry_row("Server", &default_server());
    let content = column();
    let account = group("Your account", &[&username]);
    account.set_description(Some(
        "3 to 32 lowercase letters, digits, _ or ., starting with a letter. People find you by it.",
    ));
    content.append(&account);
    content.append(&options(&device, &server));
    let error = error_label();
    content.append(&error);
    let terms = gtk::Label::builder()
        .label(
            "By creating an account, you agree to the <a href=\"https://github.com/5TN1rcZRS79VAEFuUCRB/tether/blob/main/TERMS.md\">Terms of Use</a>. \
             There's no tolerance for abuse or objectionable content, and you can block and report anyone.",
        )
        .use_markup(true)
        .wrap(true)
        .xalign(0.0)
        .css_classes(["dim-label", "caption"])
        .build();
    content.append(&terms);
    let button = pill("Agree and Create Account", true);
    content.append(&button);
    // Enter does it too, and the box is ready to type in.
    username.connect_entry_activated(clone!(
        #[weak]
        button,
        move |_| button.emit_clicked()
    ));
    username.connect_map(|username| {
        username.grab_focus();
    });
    button.connect_clicked(clone!(
        #[weak]
        username,
        #[weak]
        device,
        #[weak]
        server,
        #[weak]
        error,
        move |button| {
            let mut config = config.clone();
            config.server_url = server.text().trim().to_owned();
            let (name, device_name) = (username.text().to_string(), device.text().to_string());
            let done = done.clone();
            button.set_sensitive(false);
            button.set_label("Creating…");
            error.set_visible(false);
            glib::spawn_future_local(clone!(
                #[weak]
                button,
                #[weak]
                error,
                async move {
                    let result =
                        rt::run(async move { Client::register(config, &name, &device_name, platform()).await }).await;
                    match result {
                        Ok(client) => done(client),
                        Err(problem) => {
                            error.set_label(&problem.to_string());
                            error.set_visible(true);
                            button.set_sensitive(true);
                            button.set_label("Agree and Create Account");
                        }
                    }
                }
            ));
        }
    ));
    page("Create Account", &content)
}

fn restore_page(config: ClientConfig, done: Done) -> adw::NavigationPage {
    let username = entry_row("Username", "");
    let key = adw::PasswordEntryRow::builder().title("Recovery key").build();
    let device = entry_row("Device name", &glib::host_name());
    let server = entry_row("Server", &default_server());
    let content = column();
    let explain = gtk::Label::builder()
        .label(
            "Use this if you've lost every device with Tether on it. Your conversations come back, and the \
             people in them add this device back as they come online. Any other device still signed in to \
             your account is signed out.",
        )
        .wrap(true)
        .build();
    content.append(&explain);
    let account = adw::PreferencesGroup::builder().title("Your account").build();
    account.add(&username);
    account.add(&key);
    content.append(&account);
    content.append(&options(&device, &server));
    let error = error_label();
    content.append(&error);
    let button = pill("Restore Account", true);
    content.append(&button);
    key.connect_entry_activated(clone!(
        #[weak]
        button,
        move |_| button.emit_clicked()
    ));
    button.connect_clicked(clone!(
        #[weak]
        username,
        #[weak]
        key,
        #[weak]
        device,
        #[weak]
        server,
        #[weak]
        error,
        move |button| {
            let mut config = config.clone();
            config.server_url = server.text().trim().to_owned();
            let (name, recovery_key, device_name) =
                (username.text().to_string(), key.text().to_string(), device.text().to_string());
            let done = done.clone();
            button.set_sensitive(false);
            button.set_label("Restoring…");
            error.set_visible(false);
            glib::spawn_future_local(clone!(
                #[weak]
                button,
                #[weak]
                error,
                async move {
                    let result = rt::run(async move {
                        Client::recover(config, &name, &recovery_key, &device_name, platform()).await
                    })
                    .await;
                    match result {
                        Ok(client) => done(client),
                        Err(problem) => {
                            error.set_label(&problem.to_string());
                            error.set_visible(true);
                            button.set_sensitive(true);
                            button.set_label("Restore Account");
                        }
                    }
                }
            ));
        }
    ));
    page("Restore Account", &content)
}

fn link_page(config: ClientConfig, done: Done) -> adw::NavigationPage {
    let device = entry_row("Device name", &glib::host_name());
    let server = entry_row("Server", &default_server());
    let content = column();
    let explain = gtk::Label::builder()
        .label("Use this if you already have Tether on another device. You'll get a code to approve there.")
        .wrap(true)
        .build();
    // The form hides while the code shows, so the code is never below the fold.
    let form = gtk::Box::new(gtk::Orientation::Vertical, 24);
    form.append(&explain);
    form.append(&options(&device, &server));
    let button = pill("Get Link Code", true);
    form.append(&button);
    content.append(&form);
    let error = error_label();
    content.append(&error);

    let code_group = adw::PreferencesGroup::builder()
        .title("Link code")
        .description("On your other device, open the menu, choose Link Another Device, and type this code. It works for 10 minutes.")
        .visible(false)
        .build();
    let code =
        gtk::Label::builder().selectable(true).wrap(true).wrap_mode(gtk::pango::WrapMode::Char).xalign(0.0).build();
    code.add_css_class("link-code");
    code.add_css_class("title-1");
    let copy = gtk::Button::builder().label("Copy Code").halign(gtk::Align::Start).build();
    let waiting = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    waiting.append(&adw::Spinner::new());
    waiting.append(&gtk::Label::new(Some("Waiting for approval…")));
    let code_box = gtk::Box::new(gtk::Orientation::Vertical, 12);
    code_box.append(&code);
    code_box.append(&copy);
    code_box.append(&waiting);
    code_group.add(&code_box);
    content.append(&code_group);
    copy.connect_clicked(clone!(
        #[weak]
        code,
        move |button| button.clipboard().set_text(&code.text())
    ));

    button.connect_clicked(clone!(
        #[weak]
        device,
        #[weak]
        server,
        #[weak]
        error,
        #[weak]
        code,
        #[weak]
        code_group,
        #[weak]
        form,
        move |button| {
            let mut config = config.clone();
            config.server_url = server.text().trim().to_owned();
            let device_name = device.text().to_string();
            let done = done.clone();
            button.set_sensitive(false);
            error.set_visible(false);
            glib::spawn_future_local(clone!(
                #[weak]
                button,
                #[weak]
                error,
                #[weak]
                code,
                #[weak]
                code_group,
                #[weak]
                form,
                async move {
                    let begun =
                        rt::run(async move { Client::begin_link(config, &device_name, platform()).await }).await;
                    let pending = match begun {
                        Ok(pending) => pending,
                        Err(problem) => {
                            error.set_label(&problem.to_string());
                            error.set_visible(true);
                            button.set_sensitive(true);
                            return;
                        }
                    };
                    code.set_label(&pending.code());
                    code_group.set_visible(true);
                    form.set_visible(false);
                    match rt::run(pending.wait()).await {
                        Ok(client) => done(client),
                        Err(problem) => {
                            code_group.set_visible(false);
                            error.set_label(&format!("Linking didn't finish: {problem}"));
                            error.set_visible(true);
                            form.set_visible(true);
                            button.set_sensitive(true);
                        }
                    }
                }
            ));
        }
    ));
    page("Link This Device", &content)
}
