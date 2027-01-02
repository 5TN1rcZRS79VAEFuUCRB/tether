//! First run: create an account, link this device to one, or restore one
//! with its recovery key.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use adw::prelude::*;
use gtk::glib::{self, clone};
use tether_core::{Client, ClientConfig, FoundServer};

use crate::{default_server, people, platform, rt, zoom::px};

type Done = Rc<dyn Fn(Client)>;

/// The server the account is on, or is going to be on: Tether's own, unless
/// another one was chosen.
#[derive(Clone, Default)]
struct Server(Rc<RefCell<Option<FoundServer>>>);

impl Server {
    fn url(&self) -> String {
        self.0.borrow().as_ref().map_or_else(default_server, |server| server.url.clone())
    }

    fn invite_only(&self) -> bool {
        self.0.borrow().as_ref().is_some_and(|server| server.invite_only)
    }
}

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

/// What most people leave as it is, folded away.
fn options(device: &adw::EntryRow) -> adw::PreferencesGroup {
    let more = adw::ExpanderRow::builder().title("More Options").subtitle("Device name").build();
    more.add_row(device);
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
        .spacing(px(24))
        .margin_top(px(24))
        .margin_bottom(px(24))
        .margin_start(px(12))
        .margin_end(px(12))
        .build()
}

fn pill(label: &str, suggested: bool) -> gtk::Button {
    let button = gtk::Button::builder().label(label).halign(gtk::Align::Center).build();
    button.add_css_class("pill");
    button.set_width_request(px(220));
    if suggested {
        button.add_css_class("suggested-action");
    }
    button
}

/// The button can be pressed once what's typed could be right. What comes back
/// looks at it again.
fn only_with(
    button: &gtk::Button,
    rows: &[&adw::EntryRow],
    fits: impl Fn(&[glib::GString]) -> bool + 'static,
) -> Rc<dyn Fn()> {
    let all: Vec<_> = rows.iter().map(|row| (*row).downgrade()).collect();
    let check = Rc::new(clone!(
        #[weak]
        button,
        move || {
            let texts: Vec<_> = all.iter().filter_map(|row| Some(row.upgrade()?.text())).collect();
            button.set_sensitive(texts.len() == all.len() && fits(&texts));
        }
    ));
    for row in rows {
        let check = check.clone();
        row.connect_changed(move |_| check());
    }
    check();
    check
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
    let buttons = gtk::Box::new(gtk::Orientation::Vertical, px(12));
    let create = pill("Create an Account", true);
    let link = pill("I Already Have One", false);
    let restore = gtk::Button::builder().label("Restore with Recovery Key").halign(gtk::Align::Center).build();
    restore.add_css_class("flat");
    let server = Server::default();
    let (another, show_server) = server_button(&server);
    buttons.append(&create);
    buttons.append(&link);
    // Few people are here for these.
    let others = gtk::Box::new(gtk::Orientation::Vertical, px(2));
    others.append(&restore);
    others.append(&another);
    buttons.append(&others);
    welcome.set_child(Some(&buttons));
    let welcome_toolbar = adw::ToolbarView::new();
    welcome_toolbar.add_top_bar(&adw::HeaderBar::builder().show_title(false).build());
    welcome_toolbar.set_content(Some(&welcome));
    navigation.add(&adw::NavigationPage::builder().title("Tether").child(&welcome_toolbar).build());

    let create_page = create_page(config.clone(), server.clone(), done.clone());
    let restore_page = restore_page(config.clone(), server.clone(), done.clone());
    let link_page = link_page(config, server.clone(), done);
    another.connect_clicked(clone!(
        #[weak]
        navigation,
        move |_| navigation.push(&server_page(&navigation, &server, show_server.clone()))
    ));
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

/// Leads to the page below, and says which server it is once one was chosen.
fn server_button(server: &Server) -> (gtk::Button, Rc<dyn Fn()>) {
    let usual = gtk::Label::new(Some("Use Another Server"));
    let other = gtk::Box::new(gtk::Orientation::Horizontal, px(6));
    let name = gtk::Label::builder().ellipsize(gtk::pango::EllipsizeMode::Middle).css_classes(["heading"]).build();
    other.append(&gtk::Label::new(Some("Server:")));
    other.append(&name);
    other.append(&gtk::Image::from_icon_name("document-edit-symbolic"));
    let button = gtk::Button::builder().child(&usual).halign(gtk::Align::Center).css_classes(["flat"]).build();
    let show = clone!(
        #[strong(rename_to = server)]
        server.0,
        #[weak]
        button,
        move || match &*server.borrow() {
            Some(server) => {
                name.set_label(&server.name);
                button.set_child(Some(&other));
            }
            None => button.set_child(Some(&usual)),
        }
    );
    (button, Rc::new(show))
}

/// Who may sign up on a server: a sign, what it's called, and what that means.
fn kind_of(server: &FoundServer) -> (&'static str, &'static str, &'static str) {
    if server.invite_only {
        let means = "To make an account there, you need an invite code from whoever runs it.";
        ("channel-secure-symbolic", "This is a private server", means)
    } else {
        ("globe-symbolic", "This is a public server", "Anyone can make an account there.")
    }
}

/// Not everybody is on Tether's own server: here they type the address of
/// theirs.
fn server_page(navigation: &adw::NavigationView, server: &Server, chosen: Rc<dyn Fn()>) -> adw::NavigationPage {
    let before = server.0.borrow().clone();
    let address = entry_row("The Server's Address", before.as_ref().map_or("", |server| &server.name));
    address.set_input_purpose(gtk::InputPurpose::Url);
    let looking = adw::Spinner::builder().valign(gtk::Align::Center).visible(false).build();
    address.add_suffix(&looking);
    let content = column();
    let typed = group("", &[&address]);
    typed.set_description(Some(
        "Most people are on Tether's own server. If you or somebody you know runs another one, type its address. \
         You can only talk to people who are on the same server.",
    ));
    content.append(&typed);
    let kind = gtk::Image::new();
    let says = gtk::Label::builder().wrap(true).xalign(0.0).build();
    let first = gtk::Box::builder().spacing(px(8)).build();
    first.append(&kind);
    first.append(&says);
    let who = gtk::Label::builder().wrap(true).xalign(0.0).css_classes(["dim-label"]).build();
    let about = gtk::Box::new(gtk::Orientation::Vertical, px(6));
    about.append(&first);
    about.append(&who);
    let shown = gtk::Revealer::builder().child(&about).build();
    content.append(&shown);
    let buttons = gtk::Box::new(gtk::Orientation::Vertical, px(12));
    let this = pill("Use This Server", true);
    let usual = pill("Use Tether's Own Server", false);
    usual.set_visible(before.is_some());
    buttons.append(&this);
    buttons.append(&usual);
    content.append(&buttons);

    let choose = Rc::new(clone!(
        #[strong(rename_to = server)]
        server.0,
        #[weak]
        navigation,
        move |found: Option<FoundServer>| {
            server.replace(found.filter(|found| found.url != default_server()));
            chosen();
            navigation.pop();
        }
    ));
    let found: Rc<RefCell<Option<FoundServer>>> = Rc::default();
    // Whoever typed it is done, and waits.
    let going = Rc::new(Cell::new(false));
    let turn = Rc::new(Cell::new(0));
    let look = clone!(
        #[strong]
        found,
        #[strong]
        going,
        #[strong]
        choose,
        #[weak]
        looking,
        #[weak]
        kind,
        #[weak]
        says,
        #[weak]
        who,
        #[weak]
        first,
        #[weak]
        shown,
        #[weak]
        this,
        move |typed: String| {
            let now = turn.get() + 1;
            turn.set(now);
            found.take();
            going.set(false);
            this.set_sensitive(false);
            shown.set_reveal_child(false);
            let complete = tether_core::server_url(&typed).is_some();
            looking.set_visible(complete);
            if !complete {
                return;
            }
            glib::spawn_future_local(clone!(
                #[strong]
                turn,
                #[strong]
                found,
                #[strong]
                going,
                #[strong]
                choose,
                async move {
                    // They may still be typing.
                    glib::timeout_future(Duration::from_millis(500)).await;
                    if turn.get() != now {
                        return;
                    }
                    let result = rt::run(async move { tether_core::find_server(&typed).await }).await;
                    if turn.get() != now {
                        return;
                    }
                    looking.set_visible(false);
                    let good = result.is_ok();
                    first.set_css_classes(&[if good { "accent" } else { "error" }]);
                    kind.set_visible(good);
                    who.set_visible(good);
                    shown.set_reveal_child(true);
                    this.set_sensitive(good);
                    match result {
                        Ok(server) => {
                            let (sign, name, means) = kind_of(&server);
                            kind.set_icon_name(Some(sign));
                            says.set_label(name);
                            who.set_label(means);
                            found.replace(Some(server.clone()));
                            if going.get() {
                                choose(Some(server));
                            }
                        }
                        Err(problem) => says.set_label(&problem.to_string()),
                    }
                }
            ));
        }
    );
    look(address.text().to_string());
    address.connect_changed(move |address| look(address.text().to_string()));
    address.connect_map(|address| {
        address.grab_focus();
    });
    address.connect_entry_activated(clone!(
        #[strong]
        found,
        #[strong]
        choose,
        move |_| {
            let found = found.borrow().clone();
            going.set(found.is_none());
            if found.is_some() {
                choose(found);
            }
        }
    ));
    this.connect_clicked(clone!(
        #[strong]
        choose,
        move |_| choose(found.borrow().clone())
    ));
    usual.connect_clicked(move |_| choose(None));
    page("Server", &content)
}

fn create_page(config: ClientConfig, server: Server, done: Done) -> adw::NavigationPage {
    let username = entry_row("Username", "");
    let code = entry_row("Invite Code", "");
    let device = entry_row("Device Name", &glib::host_name());
    let content = column();
    let account = group("", &[&username]);
    account.set_description(Some(&format!("People find you by it. {}", people::USERNAMES)));
    let invited = group("", &[&code]);
    invited.set_margin_top(px(24));
    // Only for servers that want one.
    let asked = gtk::Revealer::builder().child(&invited).build();
    let who = gtk::Box::new(gtk::Orientation::Vertical, 0);
    who.append(&account);
    who.append(&asked);
    content.append(&who);
    content.append(&options(&device));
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
    let check = only_with(
        &button,
        &[&username, &code],
        clone!(
            #[weak]
            asked,
            #[upgrade_or]
            false,
            move |texts| people::username(&texts[0]).is_some()
                && !(asked.reveals_child() && texts[1].trim().is_empty())
        ),
    );
    let ask = Rc::new(clone!(
        #[strong]
        server,
        #[strong]
        check,
        #[weak]
        asked,
        #[weak]
        invited,
        move |wanted: bool| {
            if wanted {
                let (url, note) = (server.url(), "It works once.");
                let name = tether_core::server_name(&url);
                invited
                    .set_description(Some(&glib::markup_escape_text(&format!("Your invite code for {name}. {note}"))));
            }
            asked.set_reveal_child(wanted);
            check();
        }
    ));
    // Enter does it too, and the box is ready to type in.
    let enter = clone!(
        #[weak]
        button,
        move || {
            if button.is_sensitive() {
                button.emit_clicked();
            }
        }
    );
    username.connect_entry_activated(clone!(
        #[strong]
        enter,
        #[weak]
        asked,
        #[weak]
        code,
        move |_| {
            if asked.reveals_child() && code.text().trim().is_empty() {
                code.grab_focus();
            } else {
                enter();
            }
        }
    ));
    code.connect_entry_activated(move |_| enter());
    username.connect_map(|username| {
        username.grab_focus();
    });
    let page = page("Create an Account", &content);
    page.connect_showing(clone!(
        #[strong]
        server,
        #[strong]
        ask,
        #[weak]
        error,
        move |_| {
            error.set_visible(false);
            ask(server.invite_only());
        }
    ));
    button.connect_clicked(clone!(
        #[weak]
        username,
        #[weak]
        code,
        #[weak]
        asked,
        #[weak]
        device,
        #[weak]
        error,
        move |button| {
            let mut config = config.clone();
            config.server_url = server.url();
            let (name, device_name) = (username.text().to_string(), device.text().to_string());
            let invite = asked.reveals_child().then(|| code.text().to_string());
            let (done, ask, check) = (done.clone(), ask.clone(), check.clone());
            button.set_sensitive(false);
            button.set_label("Creating…");
            error.set_visible(false);
            glib::spawn_future_local(clone!(
                #[weak]
                button,
                #[weak]
                code,
                #[weak]
                error,
                async move {
                    let result = rt::run(async move {
                        Client::register(config, &name, &device_name, platform(), invite.as_deref()).await
                    })
                    .await;
                    match result {
                        Ok(client) => done(client),
                        Err(problem) => {
                            error.set_label(&problem.to_string());
                            error.set_visible(true);
                            button.set_label("Agree and Create Account");
                            if problem.code() == Some("invite_needed") {
                                ask(true);
                                code.grab_focus();
                            }
                            check();
                        }
                    }
                }
            ));
        }
    ));
    page
}

fn restore_page(config: ClientConfig, server: Server, done: Done) -> adw::NavigationPage {
    let username = entry_row("Username", "");
    let key = adw::PasswordEntryRow::builder().title("Recovery Key").build();
    let device = entry_row("Device Name", &glib::host_name());
    let content = column();
    let explain = gtk::Label::builder()
        .label(
            "For when you've lost every device with Tether on it. Your chats come back, and you can write in each \
             of them once someone in it comes online. Devices still signed in to your account are signed out.",
        )
        .wrap(true)
        .build();
    content.append(&explain);
    let account = adw::PreferencesGroup::new();
    account.add(&username);
    account.add(&key);
    content.append(&account);
    content.append(&options(&device));
    let error = error_label();
    content.append(&error);
    let button = pill("Restore Account", true);
    content.append(&button);
    only_with(&button, &[&username, key.upcast_ref()], |texts| {
        people::username(&texts[0]).is_some() && !texts[1].trim().is_empty()
    });
    username.connect_map(|username| {
        username.grab_focus();
    });
    username.connect_entry_activated(clone!(
        #[weak]
        key,
        move |_| {
            key.grab_focus();
        }
    ));
    key.connect_entry_activated(clone!(
        #[weak]
        button,
        move |_| {
            if button.is_sensitive() {
                button.emit_clicked();
            }
        }
    ));
    button.connect_clicked(clone!(
        #[weak]
        username,
        #[weak]
        key,
        #[weak]
        device,
        #[weak]
        error,
        move |button| {
            let mut config = config.clone();
            config.server_url = server.url();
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
    page("Restore Your Account", &content)
}

fn link_page(config: ClientConfig, server: Server, done: Done) -> adw::NavigationPage {
    let device = entry_row("Device Name", &glib::host_name());
    let content = column();
    let explain = gtk::Label::builder()
        .label("Use the account you have on another device. You get a code here, to type in there.")
        .wrap(true)
        .build();
    // The form hides while the code shows, so the code is never below the fold.
    let form = gtk::Box::new(gtk::Orientation::Vertical, px(24));
    form.append(&explain);
    form.append(&options(&device));
    let button = pill("Get a Code", true);
    // Not the options above it.
    button.connect_map(|button| {
        button.grab_focus();
    });
    form.append(&button);
    content.append(&form);
    let error = error_label();
    content.append(&error);

    let code_group = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(px(18)).visible(false).build();
    let how = gtk::Label::builder()
        .label(
            "On a device that's already signed in, choose Link a Device and enter this code. It works for 10 minutes.",
        )
        .wrap(true)
        .justify(gtk::Justification::Center)
        .build();
    let code = gtk::Label::builder().selectable(true).css_classes(["link-code", "title-1"]).build();
    let copy = pill("Copy Code", false);
    let waiting = gtk::Box::builder().spacing(px(8)).halign(gtk::Align::Center).margin_top(px(12)).build();
    waiting.append(&adw::Spinner::new());
    let wait = gtk::Label::new(Some("Waiting for your other device…"));
    wait.add_css_class("dim-label");
    waiting.append(&wait);
    code_group.append(&how);
    code_group.append(&code);
    code_group.append(&copy);
    code_group.append(&waiting);
    content.append(&code_group);
    copy.connect_clicked(clone!(
        #[weak]
        code,
        move |button| {
            button.clipboard().set_text(&code.text());
            button.set_label("Copied");
        }
    ));

    button.connect_clicked(clone!(
        #[weak]
        device,
        #[weak]
        error,
        #[weak]
        code,
        #[weak]
        code_group,
        #[weak]
        form,
        #[weak]
        copy,
        move |button| {
            let mut config = config.clone();
            config.server_url = server.url();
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
                #[weak]
                copy,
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
                    copy.set_label("Copy Code");
                    code_group.set_visible(true);
                    form.set_visible(false);
                    // Not the code: a selectable label that's focused shows up selected.
                    copy.grab_focus();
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
    page("Link This Computer", &content)
}
