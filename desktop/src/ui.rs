//! The main window: conversations on the left, the open one on the right.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

use adw::prelude::*;
use gtk::{
    gdk, gio,
    glib::{self, clone},
};
use tether_core::{Client, ClientConfig, Conversation, ConversationKind, ConversationState, Event, Person};

use crate::{
    autostart,
    call::{self, CallPage, Calls},
    clock,
    conversation::{ConversationView, Draft},
    default_server, dialogs, keystore, microphone,
    notify::{self, Notifications, Press},
    onboarding, pictures, rt, tray,
};

/// Says that the account here was deleted, until its files are gone too.
const DELETED: &str = "account-deleted";

/// Open the window, or with `background` (started at login) get ready
/// without showing it, unless there's no account yet to sign in to.
pub fn activate(application: &adw::Application, profile: Option<String>, background: bool) {
    if let Some(window) = application.active_window() {
        window.present();
        return;
    }
    let window = adw::ApplicationWindow::builder()
        .application(application)
        .title("Tether")
        .default_width(980)
        .default_height(700)
        .build();
    let spinner = adw::Spinner::builder().width_request(32).height_request(32).build();
    window.set_content(Some(&spinner));
    if !background {
        window.present();
    }

    glib::spawn_future_local(clone!(
        #[weak]
        window,
        #[weak]
        application,
        async move {
            let key = match rt::run(keystore::db_key(profile.clone())).await {
                Ok(key) => key,
                Err(error) => {
                    return show_error(&window, "Couldn't open your keyring", &format!("{error:#}"));
                }
            };
            let config = ClientConfig {
                // Another one can be chosen when signing up, too.
                server_url: default_server(),
                data_dir: keystore::data_dir(profile.as_deref()),
                db_key: key,
            };
            // Deleted before Tether started over. The files were in use then.
            let deleted = config.data_dir.join(DELETED);
            if deleted.exists()
                && let Err(error) = Client::erase(&config).and_then(|()| std::fs::remove_file(&deleted))
            {
                return show_error(&window, "Couldn't erase your deleted account", &error.to_string());
            }
            if Client::exists(&config) {
                match rt::run(Client::open(config)).await {
                    Ok(client) => {
                        Ui::start(&application, &window, client);
                    }
                    Err(error) => show_error(&window, "Couldn't open Tether", &error.to_string()),
                }
            } else {
                window.present();
                onboarding::show(
                    &window,
                    config,
                    clone!(
                        #[weak]
                        window,
                        #[weak]
                        application,
                        move |client| {
                            Ui::start(&application, &window, client);
                        }
                    ),
                );
            }
        }
    ));
}

fn show_error(window: &adw::ApplicationWindow, title: &str, detail: &str) {
    window.present();
    let page = adw::StatusPage::builder()
        .icon_name("dialog-error-symbolic")
        .title(title)
        .description(glib::markup_escape_text(detail).as_str())
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&page));
    window.set_content(Some(&toolbar));
}

pub struct Ui {
    pub client: Client,
    pub application: adw::Application,
    pub window: adw::ApplicationWindow,
    split: adw::NavigationSplitView,
    list: gtk::ListBox,
    list_stack: gtk::Stack,
    search: gtk::SearchEntry,
    /// "No chats match", and starting one with whoever was typed.
    not_found: adw::StatusPage,
    /// The list as drawn: only what changed is drawn again.
    rows: RefCell<Vec<(Listed, gtk::ListBoxRow)>>,
    /// Unfinished messages, by conversation, until Tether quits.
    pub drafts: RefCell<HashMap<String, Draft>>,
    content: adw::NavigationPage,
    /// What the content side shows: a conversation, the call, or nothing.
    content_slot: adw::Bin,
    /// "Back to Call", while a call runs out of sight.
    call_bar: gtk::Revealer,
    call: RefCell<Option<CallPage>>,
    showing_call: Cell<bool>,
    toasts: adw::ToastOverlay,
    clock_banner: adw::Banner,
    update_banner: adw::Banner,
    /// Where the update banner's button leads.
    update_url: RefCell<String>,
    current: RefCell<Option<Rc<ConversationView>>>,
    refresh_queued: Cell<bool>,
    /// Decrypted attachments, by blob id.
    pub files: RefCell<HashMap<String, glib::Bytes>>,
    /// Pictures and videos' first frames as conversations show them.
    pub thumbnails: pictures::Thumbnails,
    pub calls: Rc<Calls>,
    /// Profile pictures, by user id.
    pub pictures: pictures::Pictures,
    /// The tray icon, while there's a tray to show it in.
    tray: RefCell<Option<tray::Tray>>,
    #[cfg(windows)]
    taskbar: Rc<crate::taskbar::Taskbar>,
    pub notifications: Notifications,
    /// When someone last moved or typed in the window (or came to it).
    touched: Rc<Cell<Instant>>,
}

/// How long after the last touch a message in the open conversation counts
/// as seen. A window left in front with nobody there mustn't mark things
/// read: that tells the sender "seen", and keeps the phone quiet.
const PRESENT: Duration = Duration::from_secs(120);
/// Older than this when it arrives, a message piled up while Tether was away.
const PILED_UP_MS: i64 = 60_000;

/// A conversation as the list shows it.
#[derive(Clone, PartialEq)]
struct Listed {
    conversation: Conversation,
    picture: Option<gdk::Texture>,
    time: String,
    draft: Option<String>,
    typing: bool,
}

/// What the content side shows with no conversation open.
fn empty_page() -> adw::ToolbarView {
    let hints = gtk::Box::builder().spacing(24).halign(gtk::Align::Center).build();
    for (keys, what) in [("Ctrl+N", "New chat"), ("Ctrl+K", "Search")] {
        let hint = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        hint.append(&dialogs::keys(keys));
        let what = gtk::Label::new(Some(what));
        what.add_css_class("dim-label");
        hint.append(&what);
        hints.append(&hint);
    }
    let start = gtk::Button::builder()
        .label("New Chat")
        .action_name("app.new-dm")
        .halign(gtk::Align::Center)
        .css_classes(["pill", "suggested-action"])
        .build();
    let below = gtk::Box::new(gtk::Orientation::Vertical, 24);
    below.append(&start);
    below.append(&hints);
    let page = adw::StatusPage::builder()
        .icon_name("tether-logo")
        .title("Pick up where you left off")
        .description("Choose a chat from the list, or start a new one.")
        .child(&below)
        .build();
    page.add_css_class("empty-page");
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::builder().show_title(false).build());
    toolbar.set_content(Some(&page));
    toolbar
}

impl Ui {
    pub fn start(application: &adw::Application, window: &adw::ApplicationWindow, client: Client) -> Rc<Self> {
        let list = gtk::ListBox::new();
        list.add_css_class("navigation-sidebar");
        let list_scroller =
            gtk::ScrolledWindow::builder().child(&list).hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();
        let no_conversations = adw::StatusPage::builder()
            .icon_name("chat-message-new-symbolic")
            .title("No Chats Yet")
            .description("Say hello to someone by their username.")
            .child(
                &gtk::Button::builder()
                    .label("New Chat")
                    .action_name("app.new-dm")
                    .halign(gtk::Align::Center)
                    .css_classes(["pill"])
                    .build(),
            )
            .build();
        no_conversations.add_css_class("compact");
        let not_found = adw::StatusPage::builder().icon_name("edit-find-symbolic").title("No Chats Found").build();
        not_found.add_css_class("compact");
        let list_stack = gtk::Stack::new();
        list_stack.add_named(&list_scroller, Some("list"));
        list_stack.add_named(&no_conversations, Some("empty"));
        list_stack.add_named(&not_found, Some("not-found"));
        list_stack.set_vexpand(true);
        let search = gtk::SearchEntry::builder()
            .placeholder_text("Search")
            .search_delay(0)
            .margin_start(12)
            .margin_end(12)
            .margin_top(2)
            .margin_bottom(8)
            .build();

        let new_menu = gio::Menu::new();
        new_menu.append(Some("New Chat…"), Some("app.new-dm"));
        new_menu.append(Some("New Group…"), Some("app.new-group"));
        let new_button = gtk::MenuButton::builder()
            .icon_name("list-add-symbolic")
            .tooltip_text("New Chat or Group")
            .menu_model(&new_menu)
            .build();
        let main_menu = gio::Menu::new();
        main_menu.append(Some("Link Another Device…"), Some("app.link-device"));
        main_menu.append(Some("Your Account"), Some("app.account"));
        main_menu.append(Some("Notifications"), Some("app.notifications"));
        main_menu.append(Some("Microphone Settings"), Some("app.microphone"));
        main_menu.append(Some("Keyboard Shortcuts"), Some("app.shortcuts"));
        main_menu.append(Some("About Tether"), Some("app.about"));
        let running = gio::Menu::new();
        running.append(Some("Start When You Log In"), Some("app.autostart"));
        running.append(Some("Quit"), Some("app.quit"));
        main_menu.append_section(None, &running);
        let menu_button = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .tooltip_text("Main Menu")
            .menu_model(&main_menu)
            .primary(true)
            .build();
        let sidebar_header = adw::HeaderBar::new();
        sidebar_header.pack_start(&new_button);
        sidebar_header.pack_end(&menu_button);
        let sidebar_toolbar = adw::ToolbarView::new();
        sidebar_toolbar.add_top_bar(&sidebar_header);
        // Shown while this computer's clock is too far off for encryption.
        let clock_banner = adw::Banner::new("");
        sidebar_toolbar.add_top_bar(&clock_banner);
        let update_banner = adw::Banner::builder().button_label("Download").build();
        sidebar_toolbar.add_top_bar(&update_banner);
        let sidebar_content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        sidebar_content.append(&search);
        sidebar_content.append(&list_stack);
        sidebar_toolbar.set_content(Some(&sidebar_content));
        let sidebar = adw::NavigationPage::builder().title("Tether").child(&sidebar_toolbar).build();

        let content_slot = adw::Bin::builder().child(&empty_page()).vexpand(true).build();
        let call_bar = gtk::Revealer::new();
        let content_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content_box.append(&call_bar);
        content_box.append(&content_slot);
        let content = adw::NavigationPage::builder().title("Tether").child(&content_box).build();

        let split = adw::NavigationSplitView::builder()
            .sidebar(&sidebar)
            .content(&content)
            .min_sidebar_width(280.0)
            .max_sidebar_width(380.0)
            .sidebar_width_fraction(0.3)
            .build();
        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&split));
        window.set_content(Some(&toasts));
        let narrow =
            adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 640sp").expect("valid condition"));
        narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
        window.add_breakpoint(narrow);

        let (notifications, happened) = Notifications::start();
        let ui = Rc::new(Self {
            client: client.clone(),
            application: application.clone(),
            window: window.clone(),
            split,
            list,
            list_stack,
            search,
            not_found,
            rows: RefCell::default(),
            drafts: RefCell::default(),
            content,
            content_slot,
            call_bar,
            call: RefCell::default(),
            showing_call: Cell::new(false),
            toasts,
            clock_banner,
            update_banner,
            update_url: RefCell::default(),
            current: RefCell::default(),
            refresh_queued: Cell::new(false),
            files: RefCell::default(),
            thumbnails: Default::default(),
            calls: Calls::new(),
            tray: RefCell::default(),
            #[cfg(windows)]
            taskbar: crate::taskbar::Taskbar::new(window),
            notifications,
            touched: Rc::new(Cell::new(Instant::now())),
            pictures: pictures::Pictures::default(),
        });
        ui.list.connect_row_selected(clone!(
            #[weak]
            ui,
            move |_, row| {
                // Selecting a row opens it; redrawing the list re-selects the open one.
                if let Some(row) = row {
                    let id = row.widget_name().to_string();
                    if ui.current_id().as_deref() != Some(id.as_str()) {
                        ui.open(&id);
                    }
                }
            }
        ));
        ui.list.connect_row_activated(clone!(
            #[weak]
            ui,
            move |_, row| {
                // Clicking the open conversation again shows it: back from the
                // call to its chat, or from the list on a narrow window.
                if ui.current_id().as_deref() == Some(row.widget_name().as_str()) {
                    if ui.showing_call.get() {
                        ui.show_chat();
                    }
                    ui.split.set_show_content(true);
                }
                // Clicked (or Enter): ready to write. Arrow keys stay in the list.
                if let Some(view) = ui.current.borrow().as_ref() {
                    view.focus_composer();
                }
            }
        ));
        ui.content.connect_hidden(clone!(
            #[weak]
            ui,
            move |_| {
                // Back to the list on a narrow window.
                if ui.split.is_collapsed() {
                    ui.leave_current();
                    ui.queue_refresh();
                }
            }
        ));
        window.connect_is_active_notify(clone!(
            #[weak]
            ui,
            move |window| {
                if window.is_active()
                    && let Some(id) = ui.current_id()
                {
                    ui.read(&id);
                    ui.queue_refresh();
                }
            }
        ));
        ui.add_search();
        ui.calls.attach(&ui);
        ui.add_actions();
        ui.run_in_background();
        ui.listen(client);
        glib::spawn_future_local(clone!(
            #[weak]
            ui,
            async move {
                while let Ok(happened) = happened.recv().await {
                    Notifications::happened(&ui, happened);
                }
            }
        ));
        ui.refresh_list();
        ui.watch_clock();
        ui.watch_use();
        ui.watch_updates();
        // Handlers only hold weak references; the window keeps the UI alive until it closes.
        let keep = RefCell::new(Some(ui.clone()));
        window.connect_destroy(move |_| {
            if let Some(ui) = keep.borrow_mut().take() {
                ui.notifications.close_all();
            }
        });
        // Quitting leaves the window as it is.
        application.connect_shutdown(clone!(
            #[weak]
            ui,
            move |_| ui.notifications.close_all()
        ));
        ui
    }

    /// Closing the window leaves Tether running, so messages and calls still
    /// arrive; the tray icon (or opening Tether again) brings it back, and
    /// Quit ends it.
    fn run_in_background(self: &Rc<Self>) {
        // On Linux, opening Tether again finds the running one, tray or not.
        // On Windows only the tray can bring it back.
        self.window.set_hide_on_close(cfg!(target_os = "linux"));
        let (requests, received) = async_channel::unbounded();
        glib::spawn_future_local(clone!(
            #[weak(rename_to = ui)]
            self,
            async move {
                match tray::start(requests).await {
                    Ok(tray) => {
                        ui.window.set_hide_on_close(true);
                        tray.set_unread(ui.client.unread_total().unwrap_or(0));
                        *ui.tray.borrow_mut() = Some(tray);
                    }
                    Err(error) => tracing::info!("no tray icon: {error:#}"),
                }
            }
        ));
        let ui = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            while let Ok(request) = received.recv().await {
                let Some(ui) = ui.upgrade() else { break };
                match request {
                    tray::Request::Show => ui.window.present(),
                    tray::Request::Quit => ui.application.quit(),
                }
            }
        });
        self.window.connect_close_request(clone!(
            #[weak(rename_to = ui)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |window| {
                if window.hides_on_close() {
                    ui.say_still_running();
                }
                glib::Propagation::Proceed
            }
        ));
    }

    /// The first time the window closes, say where Tether went.
    fn say_still_running(&self) {
        let marker = glib::user_data_dir().join("tether").join("told-about-background");
        if marker.exists() {
            return;
        }
        let _ = std::fs::write(&marker, b"");
        self.notifications.say(
            "background",
            "Tether is still running",
            "Messages and calls still reach you. To quit, choose Quit in the menu or on the tray icon.",
        );
    }

    fn listen(self: &Rc<Self>, client: Client) {
        let (sender, receiver) = async_channel::unbounded();
        let mut events = client.events();
        rt::runtime().spawn(async move {
            loop {
                match events.recv().await {
                    Ok(event) => {
                        if sender.send(event).await.is_err() {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        let _ = sender.send(Event::ConversationsChanged).await;
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });
        let stream = {
            let _context = rt::runtime().enter();
            client.spawn_stream()
        };
        self.window.connect_destroy(move |_| stream.abort());
        glib::spawn_future_local(clone!(
            #[weak(rename_to = ui)]
            self,
            async move {
                while let Ok(event) = receiver.recv().await {
                    ui.handle(event);
                }
            }
        ));
    }

    fn handle(self: &Rc<Self>, event: Event) {
        match event {
            Event::Message { message, .. } => {
                let id = &message.conversation_id;
                if let Some(view) = self.current.borrow().as_ref().filter(|view| view.id == *id) {
                    view.reload();
                }
                if self.on_screen(id) {
                    self.read(id);
                }
                self.queue_refresh();
            }
            Event::Announced { announcement } => {
                // What piled up while Tether wasn't running (or this computer
                // slept) shows as unread; the phone told of it at the time.
                let fresh = clock::now_ms() - announcement.at < PILED_UP_MS;
                if fresh && !self.on_screen(&announcement.conversation_id) {
                    self.notifications.announce(self, announcement);
                }
            }
            Event::AnnouncementChanged { announcement } => self.notifications.change(self, &announcement),
            Event::AnnouncementGone { conversation_id, id } => self.notifications.withdraw(self, &conversation_id, &id),
            Event::MessageChanged { conversation_id, .. } => {
                if let Some(view) = self.current.borrow().as_ref().filter(|view| view.id == conversation_id) {
                    view.reload();
                }
                self.queue_refresh();
            }
            Event::ConversationsChanged => {
                self.notifications.read_elsewhere(self);
                // Also when history from another device filled in messages.
                if let Some(view) = self.current.borrow().as_ref() {
                    view.refresh_header();
                    view.reload();
                }
                self.queue_refresh();
            }
            Event::Ring { conversation_id, call_id, from_user_id, video } => {
                self.calls.ring(&conversation_id, &call_id, &from_user_id, video);
            }
            Event::CallEnded { conversation_id, call_id, declined } => {
                self.calls.ended(&conversation_id, &call_id, declined)
            }
            Event::CallHandled { call_id } => self.calls.handled(&call_id),
            Event::EpochChanged { conversation_id, .. } => self.calls.epoch_changed(&conversation_id),
            Event::Typing { conversation_id } => {
                if let Some(view) = self.current.borrow().as_ref().filter(|view| view.id == conversation_id) {
                    view.refresh_typing();
                }
                self.queue_refresh();
            }
            Event::Seen { conversation_id } => {
                if let Some(view) = self.current.borrow().as_ref().filter(|view| view.id == conversation_id) {
                    view.reload();
                }
            }
            Event::PictureChanged { id } => {
                self.pictures.forget(&id);
                if let Some(view) = self.current.borrow().as_ref() {
                    view.reload();
                    // A group's menu offers Remove Picture only while it has one.
                    view.refresh_header();
                }
                self.queue_refresh();
            }
        }
    }

    /// The conversation opened: get its pictures and videos here before
    /// someone scrolls to them.
    pub fn fetch_media(&self, id: &str) {
        let (client, id) = (self.client.clone(), id.to_owned());
        rt::runtime().spawn(async move {
            if let Err(error) = client.fetch_media(&id).await {
                tracing::info!("couldn't fetch media ahead: {error}");
            }
        });
    }

    /// Someone's at the window now.
    fn present(&self) -> bool {
        self.window.is_active() && self.touched.get().elapsed() < PRESENT
    }

    /// Someone's looking at this conversation, and no call covers it.
    fn on_screen(&self, id: &str) -> bool {
        self.present() && !self.showing_call.get() && self.current.borrow().as_ref().is_some_and(|view| view.id == id)
    }

    /// The conversation is on screen: nothing in it is unread any more, and
    /// the others may hear so.
    pub fn read(self: &Rc<Self>, id: &str) {
        let _ = self.client.mark_read(id);
        self.notifications.read(self, id);
        let (client, id) = (self.client.clone(), id.to_owned());
        rt::runtime().spawn(async move {
            if let Err(error) = client.send_read_receipt(&id).await {
                tracing::info!("couldn't send a read receipt: {error}");
            }
        });
    }

    /// Someone clicked a notification, or a button on it. `token` lets the
    /// window come to the front.
    pub fn pressed(self: &Rc<Self>, press: Press, token: Option<&str>) {
        let come_up = || {
            if let Some(token) = token {
                self.window.set_startup_id(token);
            }
            self.window.present();
        };
        match press {
            Press::Show => come_up(),
            Press::Open(id) => {
                come_up();
                self.open(&id);
            }
            Press::Read(id) => {
                self.read(&id);
                self.queue_refresh();
            }
            Press::Reply { conversation, text } => {
                if !text.trim().is_empty() {
                    let (client, id) = (self.client.clone(), conversation.clone());
                    glib::spawn_future_local(clone!(
                        #[weak(rename_to = ui)]
                        self,
                        async move {
                            // Without a connection it's kept, and goes out later.
                            if let Err(error) = rt::run(async move { client.send_text(&id, &text).await }).await {
                                ui.toast(&format!("Couldn't send your reply: {error}"));
                            }
                        }
                    ));
                }
                self.read(&conversation);
                self.queue_refresh();
            }
            Press::Call { conversation, video } => {
                come_up();
                self.open(&conversation);
                self.calls.start(&conversation, video);
            }
            Press::Answer { conversation, call } => {
                come_up();
                self.calls.join(&conversation, &call);
            }
            Press::Decline { conversation, call } => self.calls.decline(&conversation, &call),
        }
    }

    pub fn current_id(&self) -> Option<String> {
        self.current.borrow().as_ref().map(|view| view.id.clone())
    }

    /// Warn while the clock is wrong: soon after starting, then every
    /// half minute, judged by the server's newest answer.
    /// Tell the server while someone is at this window, a minute after they
    /// leave it (a quick switch to another app), or in a call, so their other
    /// devices don't notify them too.
    fn watch_use(self: &Rc<Self>) {
        // Reading without touching anything still counts; this is for a
        // window left in front with nobody there (a locked screen takes it
        // out of focus anyway). Two minutes was too short: reading along
        // without typing let phones ring for messages seen right here.
        const IDLE: Duration = Duration::from_secs(600);
        const AFTER: Duration = Duration::from_secs(60);
        let touched = self.touched.clone();
        // The computer is going to sleep: nobody's here, whatever the clock says.
        let sleeping = Rc::new(Cell::new(false));
        let check = clone!(
            #[weak(rename_to = ui)]
            self,
            #[strong]
            touched,
            #[strong]
            sleeping,
            move || {
                // Leaving the window counts as touching it (see below).
                let limit = if ui.window.is_active() { IDLE } else { AFTER };
                let here = touched.get().elapsed() < limit && !sleeping.get();
                ui.client.set_in_use(here || ui.calls.in_call());
            }
        );
        #[cfg(target_os = "linux")]
        self.watch_sleep(sleeping, check.clone());
        let input = gtk::EventControllerLegacy::new();
        input.set_propagation_phase(gtk::PropagationPhase::Capture);
        input.connect_event(clone!(
            #[strong]
            touched,
            #[strong]
            check,
            #[weak(rename_to = ui)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, _| {
                let away = touched.replace(Instant::now()).elapsed();
                if away >= IDLE {
                    check();
                }
                // Back at the window: what came meanwhile is seen now.
                if away >= PRESENT
                    && !ui.showing_call.get()
                    && let Some(id) = ui.current_id()
                {
                    ui.read(&id);
                    ui.queue_refresh();
                }
                glib::Propagation::Proceed
            }
        ));
        self.window.add_controller(input);
        self.window.connect_is_active_notify(clone!(
            #[strong]
            check,
            move |_| {
                touched.set(Instant::now());
                check();
            }
        ));
        check();
        glib::timeout_add_seconds_local(
            5,
            clone!(
                #[weak(rename_to = ui)]
                self,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    let _ = ui;
                    check();
                    glib::ControlFlow::Continue
                }
            ),
        );
    }

    /// Before the computer sleeps, say nobody's here: the server would
    /// otherwise keep the phones quiet until it noticed the connection had
    /// gone (up to a minute and a half).
    #[cfg(target_os = "linux")]
    fn watch_sleep(&self, sleeping: Rc<Cell<bool>>, check: impl Fn() + 'static) {
        let Ok(bus) = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE) else { return };
        let watch = bus.subscribe_to_signal(
            Some("org.freedesktop.login1"),
            Some("org.freedesktop.login1.Manager"),
            Some("PrepareForSleep"),
            Some("/org/freedesktop/login1"),
            None,
            gio::DBusSignalFlags::NONE,
            move |signal| {
                let Some((going,)) = signal.parameters.get::<(bool,)>() else { return };
                tracing::info!(going, "sleep");
                sleeping.set(going);
                check();
            },
        );
        // For as long as Tether runs (dropping it would stop the watching).
        std::mem::forget(watch);
    }

    fn watch_clock(self: &Rc<Self>) {
        glib::timeout_add_seconds_local_once(
            5,
            clone!(
                #[weak(rename_to = ui)]
                self,
                move || ui.show_clock_problem()
            ),
        );
        glib::timeout_add_seconds_local(
            30,
            clone!(
                #[weak(rename_to = ui)]
                self,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    if ui.clock_banner.is_revealed() {
                        // Nothing else may ask the server for a while; ask
                        // now so a fixed clock clears the warning.
                        let client = ui.client.clone();
                        glib::spawn_future_local(clone!(
                            #[weak]
                            ui,
                            async move {
                                let _ = rt::runtime().spawn(async move { client.recheck_clock().await }).await;
                                ui.show_clock_problem();
                            }
                        ));
                    } else {
                        ui.show_clock_problem();
                    }
                    glib::ControlFlow::Continue
                }
            ),
        );
    }

    /// Tell about a newer release: soon after starting, then every 6 hours.
    fn watch_updates(self: &Rc<Self>) {
        self.update_banner.connect_button_clicked(clone!(
            #[weak(rename_to = ui)]
            self,
            move |banner| {
                banner.set_revealed(false);
                gtk::UriLauncher::new(&ui.update_url.borrow()).launch(
                    Some(&ui.window),
                    None::<&gio::Cancellable>,
                    |_| {},
                );
            }
        ));
        let check = clone!(
            #[weak(rename_to = ui)]
            self,
            move || ui.check_for_update()
        );
        glib::timeout_add_seconds_local_once(10, check.clone());
        glib::timeout_add_seconds_local(6 * 3600, move || {
            check();
            glib::ControlFlow::Continue
        });
    }

    fn check_for_update(self: &Rc<Self>) {
        let client = self.client.clone();
        glib::spawn_future_local(clone!(
            #[weak(rename_to = ui)]
            self,
            async move {
                let found =
                    rt::runtime().spawn(async move { client.newer_release(env!("CARGO_PKG_VERSION")).await }).await;
                let Ok(Ok(Some(release))) = found else { return };
                // Windows gets the installer itself; elsewhere, the release page.
                let url =
                    if cfg!(windows) { release.windows_url.unwrap_or(release.page_url) } else { release.page_url };
                *ui.update_url.borrow_mut() = url;
                ui.update_banner.set_title(&format!("Tether {} is out.", release.version));
                ui.update_banner.set_revealed(true);
            }
        ));
    }

    fn show_clock_problem(&self) {
        let problem = self.client.clock_problem();
        if let Some(problem) = &problem {
            self.clock_banner.set_title(problem);
        }
        self.clock_banner.set_revealed(problem.is_some());
    }

    pub fn toast(&self, text: &str) {
        // In the log too: toasts are often the only sign something went wrong.
        tracing::info!(text, "toast");
        self.toasts.add_toast(adw::Toast::new(text));
    }

    /// Redraw the conversation list once things settle.
    pub fn queue_refresh(self: &Rc<Self>) {
        if self.refresh_queued.replace(true) {
            return;
        }
        glib::idle_add_local_once(clone!(
            #[weak(rename_to = ui)]
            self,
            move || {
                ui.refresh_queued.set(false);
                ui.refresh_list();
            }
        ));
    }

    /// The open conversation goes off screen; what's written there is kept.
    fn leave_current(&self) {
        let view = self.current.borrow_mut().take();
        if let Some(view) = view {
            view.stash();
        }
    }

    /// Typing above the list narrows it down; Enter opens the first.
    fn add_search(self: &Rc<Self>) {
        self.search.connect_search_changed(clone!(
            #[weak(rename_to = ui)]
            self,
            move |_| ui.filter_list()
        ));
        self.search.connect_activate(clone!(
            #[weak(rename_to = ui)]
            self,
            move |_| {
                // Whoever's name it starts, before groups they're only in.
                let wanted = ui.search.text().trim().trim_start_matches('@').to_lowercase();
                let first = {
                    let rows = ui.rows.borrow();
                    let visible = rows.iter().filter(|(_, row)| row.is_visible()).map(|(shown, _)| &shown.conversation);
                    let rank = |conversation: &&Conversation| {
                        let title = conversation.title.to_lowercase();
                        (!title.starts_with(&wanted), !title.contains(&wanted))
                    };
                    visible.min_by_key(rank).map(|conversation| conversation.id.clone())
                };
                match first {
                    Some(id) => {
                        ui.search.set_text("");
                        ui.open(&id);
                    }
                    None => ui.start_with_searched(),
                }
            }
        ));
        self.search.connect_stop_search(clone!(
            #[weak(rename_to = ui)]
            self,
            move |search| {
                search.set_text("");
                if let Some(view) = ui.current.borrow().as_ref() {
                    view.focus_composer();
                }
            }
        ));
        // Down from the search goes to what it found.
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(clone!(
            #[weak(rename_to = ui)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, _| {
                if key != gdk::Key::Down {
                    return glib::Propagation::Proceed;
                }
                if let Some((_, row)) = ui.rows.borrow().iter().find(|(_, row)| row.is_visible()) {
                    row.grab_focus();
                }
                glib::Propagation::Stop
            }
        ));
        self.search.add_controller(keys);
        let start = gtk::Button::builder().halign(gtk::Align::Center).css_classes(["pill"]).build();
        start.connect_clicked(clone!(
            #[weak(rename_to = ui)]
            self,
            move |_| ui.start_with_searched()
        ));
        self.not_found.set_child(Some(&start));
    }

    /// What's searched for, if it could be someone's username.
    fn searched_username(&self) -> Option<String> {
        let name = self.search.text().trim().trim_start_matches('@').to_lowercase();
        let fits = (3..=32).contains(&name.len())
            && name.starts_with(|c: char| c.is_ascii_lowercase())
            && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.'));
        fits.then_some(name)
    }

    fn start_with_searched(self: &Rc<Self>) {
        if let Some(username) = self.searched_username() {
            self.search.set_text("");
            glib::spawn_future_local(self.clone().start_dm(username));
        }
    }

    /// Show the conversations that match the search, by name or who's in them.
    fn filter_list(&self) {
        let wanted = self.search.text().trim().trim_start_matches('@').to_lowercase();
        let rows = self.rows.borrow();
        let mut found = false;
        for (shown, row) in rows.iter() {
            let conversation = &shown.conversation;
            let matches = conversation.title.to_lowercase().contains(&wanted)
                || conversation.members.iter().any(|person| person.username.to_lowercase().contains(&wanted));
            row.set_visible(matches);
            found |= matches;
        }
        let page = match (rows.is_empty(), found) {
            (true, _) if wanted.is_empty() => "empty",
            (_, true) => "list",
            _ => "not-found",
        };
        if page == "not-found" {
            let name = self.searched_username();
            if let Some(start) = self.not_found.child().and_downcast::<gtk::Button>() {
                start.set_visible(name.is_some());
                start.set_label(&format!("Message @{}", name.unwrap_or_default()));
            }
        }
        self.list_stack.set_visible_child_name(page);
    }

    /// Open the conversation above or below the open one.
    fn step(self: &Rc<Self>, by: isize) {
        let next = {
            let rows = self.rows.borrow();
            let rows: Vec<_> = rows.iter().filter(|(_, row)| row.is_visible()).collect();
            let current = self.current_id();
            let at = rows.iter().position(|(shown, _)| Some(&shown.conversation.id) == current.as_ref());
            let next = match at {
                Some(at) => at.checked_add_signed(by),
                None => Some(0),
            };
            next.and_then(|at| rows.get(at)).map(|(shown, _)| shown.conversation.id.clone())
        };
        if let Some(id) = next {
            self.open(&id);
        }
    }

    /// What a conversation's picture is: a group's own, or the other person's.
    pub fn picture_of(&self, conversation: &Conversation) -> Option<gdk::Texture> {
        match conversation.kind {
            ConversationKind::Group => self.picture(&conversation.id),
            _ => conversation.members.first().and_then(|person| self.picture(&person.user_id)),
        }
    }

    /// Everyone you have a conversation with, by name.
    pub fn people(&self) -> Vec<Person> {
        let mut people: Vec<Person> = Vec::new();
        for conversation in self.client.conversations().unwrap_or_default() {
            if conversation.state != ConversationState::Active {
                continue;
            }
            for person in conversation.members {
                if !person.blocked && !people.iter().any(|known| known.user_id == person.user_id) {
                    people.push(person);
                }
            }
        }
        people.sort_by(|a, b| a.username.cmp(&b.username));
        people
    }

    /// The number of unread messages, on Tether's icons.
    fn count_unread(&self) {
        let Some(unread) = self.notifications.count(&self.client) else { return };
        if let Some(tray) = self.tray.borrow().as_ref() {
            tray.set_unread(unread);
        }
        #[cfg(windows)]
        self.taskbar.set_unread(unread);
    }

    fn refresh_list(&self) {
        self.count_unread();
        let conversations = match self.client.conversations() {
            Ok(conversations) => conversations,
            Err(error) => return self.toast(&error.to_string()),
        };
        let current = self.current_id();
        let drafts = self.drafts.borrow();
        let wanted: Vec<Listed> = conversations
            .into_iter()
            .map(|conversation| Listed {
                picture: self.picture_of(&conversation),
                time: clock::brief(conversation.last_activity),
                draft: drafts.get(&conversation.id).map(|draft| draft.text.trim().replace('\n', " ")),
                typing: !self.client.typing(&conversation.id).is_empty(),
                conversation,
            })
            .collect();
        drop(drafts);
        if !self.rows.borrow().iter().map(|(shown, _)| shown).eq(wanted.iter()) {
            // Rebuilding takes the keyboard focus out of the list.
            let focused = gtk::prelude::GtkWindowExt::focus(&self.window)
                .filter(|focus| focus.is_ancestor(&self.list))
                .and_then(|focus| match focus.downcast::<gtk::ListBoxRow>() {
                    Ok(row) => Some(row),
                    Err(inside) => inside.ancestor(gtk::ListBoxRow::static_type()).and_downcast(),
                })
                .map(|row| row.widget_name());
            let mut old: HashMap<String, (Listed, gtk::ListBoxRow)> =
                self.rows.take().into_iter().map(|row| (row.0.conversation.id.clone(), row)).collect();
            self.list.remove_all();
            let mut rows = Vec::with_capacity(wanted.len());
            for shown in wanted {
                let row = match old.remove(&shown.conversation.id) {
                    Some((before, row)) if before == shown => row,
                    _ => conversation_row(&shown),
                };
                self.list.append(&row);
                rows.push((shown, row));
            }
            let refocus = rows.iter().find(|(_, row)| Some(row.widget_name()) == focused).map(|(_, row)| row.clone());
            *self.rows.borrow_mut() = rows;
            if let Some(row) = refocus {
                row.grab_focus();
            }
        }
        let row = self
            .rows
            .borrow()
            .iter()
            .find(|(shown, _)| Some(&shown.conversation.id) == current.as_ref())
            .map(|(_, row)| row.clone());
        self.list.select_row(row.as_ref());
        self.filter_list();
    }

    pub fn open(self: &Rc<Self>, id: &str) {
        // First, so what's written there is kept, also for this same one.
        self.leave_current();
        let view = match ConversationView::new(self, id) {
            Ok(view) => view,
            Err(error) => return self.toast(&error.to_string()),
        };
        self.show_page(view.root(), &view.title());
        *self.current.borrow_mut() = Some(view.clone());
        self.split.set_show_content(true);
        self.read(id);
        self.fetch_media(id);
        view.focus_composer();
        self.queue_refresh();
    }

    /// Show the empty page (after leaving a conversation, for example).
    pub fn close_conversation(self: &Rc<Self>) {
        self.current.borrow_mut().take();
        self.show_page(&empty_page(), "Tether");
        self.split.set_show_content(false);
        self.queue_refresh();
    }

    /// Put a conversation (or the empty page) on the content side.
    fn show_page(&self, page: &impl IsA<gtk::Widget>, title: &str) {
        self.content_slot.set_child(Some(page));
        self.content.set_title(title);
        self.showing_call.set(false);
        self.update_call_bar();
    }

    /// A call started or ended.
    pub fn set_call(&self, call: Option<CallPage>) {
        let started = call.is_some();
        if let Some(call) = &call {
            self.call_bar.set_child(Some(&call.bar));
        }
        *self.call.borrow_mut() = call;
        if started {
            self.show_call();
        } else if self.showing_call.get() {
            self.show_chat();
        } else {
            self.update_call_bar();
        }
    }

    /// Show the running call.
    pub fn show_call(&self) {
        let Some(CallPage { root: page, title, .. }) = self.call.borrow().clone() else { return };
        self.content_slot.set_child(Some(&page));
        self.content.set_title(&format!("Call · {title}"));
        self.showing_call.set(true);
        self.split.set_show_content(true);
        self.update_call_bar();
    }

    /// Back to the conversation (or the empty page), the call going on.
    pub fn show_chat(&self) {
        let current = self.current.borrow().clone();
        match current {
            Some(view) => {
                self.show_page(view.root(), &view.title());
                view.focus_composer();
            }
            None => self.show_page(&empty_page(), "Tether"),
        }
    }

    fn update_call_bar(&self) {
        self.call_bar.set_reveal_child(self.call.borrow().is_some() && !self.showing_call.get());
    }

    fn add_actions(self: &Rc<Self>) {
        let app = &self.application;
        let action = |name: &str, run: Box<dyn Fn(Rc<Ui>)>| {
            let action = gio::SimpleAction::new(name, None);
            action.connect_activate(clone!(
                #[weak(rename_to = ui)]
                self,
                move |_, _| run(ui)
            ));
            app.add_action(&action);
        };
        action(
            "new-dm",
            Box::new(|ui| {
                glib::spawn_future_local(async move { ui.new_dm().await });
            }),
        );
        action(
            "new-group",
            Box::new(|ui| {
                glib::spawn_future_local(async move { ui.new_group().await });
            }),
        );
        action(
            "link-device",
            Box::new(|ui| {
                glib::spawn_future_local(async move { ui.link_device().await });
            }),
        );
        action("account", Box::new(|ui| ui.show_account()));
        action(
            "microphone",
            Box::new(|ui| {
                let calls = ui.calls.clone();
                microphone::show(&ui.window, move |change| calls.microphone_changed(change));
            }),
        );
        action("notifications", Box::new(|ui| notify::show_settings(&ui)));
        action("about", Box::new(|ui| dialogs::about(&ui.window)));
        action("quit", Box::new(|ui| ui.application.quit()));
        action("shortcuts", Box::new(|ui| dialogs::shortcuts(&ui.window)));
        action(
            "search",
            Box::new(|ui| {
                // On a narrow window the list may be out of sight.
                ui.split.set_show_content(false);
                ui.search.grab_focus();
            }),
        );
        action("next-chat", Box::new(|ui| ui.step(1)));
        action("previous-chat", Box::new(|ui| ui.step(-1)));
        action("close-window", Box::new(|ui| ui.window.close()));
        action("call-mute", Box::new(|ui| ui.calls.press(call::Press::Mute)));
        action("call-deafen", Box::new(|ui| ui.calls.press(call::Press::Deafen)));
        action("call-camera", Box::new(|ui| ui.calls.press(call::Press::Camera)));
        action("call-share", Box::new(|ui| ui.calls.press(call::Press::Share)));
        action("call-leave", Box::new(|ui| ui.calls.press(call::Press::Leave)));
        action("call-full-screen", Box::new(|ui| ui.calls.press(call::Press::FullScreen)));
        for (action, keys) in [
            ("app.call-mute", ["<Primary>m"].as_slice()),
            ("app.call-deafen", &["<Primary><Shift>m"]),
            ("app.call-camera", &["<Primary>e"]),
            ("app.call-share", &["<Primary><Shift>e"]),
            ("app.call-leave", &["<Primary><Shift>h"]),
            ("app.call-full-screen", &["F11"]),
            ("app.quit", &["<Primary>q"]),
            ("app.new-dm", &["<Primary>n"]),
            ("app.new-group", &["<Primary><Shift>n"]),
            ("app.search", &["<Primary>k", "<Primary>f"]),
            ("app.next-chat", &["<Alt>Down", "<Primary>Tab"]),
            ("app.previous-chat", &["<Alt>Up", "<Primary><Shift>Tab"]),
            ("app.account", &["<Primary>comma"]),
            ("app.shortcuts", &["<Primary>question", "<Primary>slash"]),
            ("app.close-window", &["<Primary>w"]),
        ] {
            app.set_accels_for_action(action, keys);
        }

        let autostart = gio::SimpleAction::new_stateful("autostart", None, &autostart::enabled().to_variant());
        autostart.connect_activate(clone!(
            #[weak(rename_to = ui)]
            self,
            move |action, _| {
                let on = !action.state().and_then(|state| state.get::<bool>()).unwrap_or(false);
                match autostart::set(on) {
                    Ok(()) => action.set_state(&on.to_variant()),
                    Err(error) => ui.toast(&format!("Couldn't change that: {error:#}")),
                }
            }
        ));
        app.add_action(&autostart);
    }

    async fn new_dm(self: Rc<Self>) {
        let Some(username) =
            dialogs::ask_text(&self.window, "New Chat", "Who do you want to talk to?", "Username", "", "Start").await
        else {
            return;
        };
        self.start_dm(username).await;
    }

    /// Open the chat with someone, starting it if there isn't one yet.
    pub async fn start_dm(self: Rc<Self>, username: String) {
        let username = username.trim_start_matches('@').to_lowercase();
        let client = self.client.clone();
        match rt::run(async move { client.start_dm(&username).await }).await {
            Ok(id) => self.open(&id),
            Err(error) => self.toast(&error.to_string()),
        }
    }

    async fn new_group(self: Rc<Self>) {
        let Some((name, usernames)) = dialogs::ask_group(&self, self.people()).await else {
            return;
        };
        let client = self.client.clone();
        match rt::run(async move { client.create_group(&name, &usernames).await }).await {
            Ok(id) => self.open(&id),
            Err(error) => self.toast(&error.to_string()),
        }
    }

    async fn link_device(self: Rc<Self>) {
        let Some(code) = dialogs::ask_text(
            &self.window,
            "Link Another Device",
            "On the new device, choose Link This Device, then type the 12-digit code it shows. Only do this for your own devices: they can read all your new messages.",
            "1234-5678-9012",
            "",
            "Link",
        )
        .await
        else {
            return;
        };
        let client = self.client.clone();
        match rt::run(async move { client.approve_link(&code).await }).await {
            Ok(()) => self.toast("Approved. The new device finishes setting up on its own."),
            Err(error) => self.toast(&error.to_string()),
        }
    }

    /// Someone's profile picture (yours too), once this device has it.
    pub fn picture(&self, user_id: &str) -> Option<gdk::Texture> {
        self.pictures.get(&self.client, user_id)
    }

    /// Your name and picture (which you can change here), and this device.
    fn show_account(self: &Rc<Self>) {
        let account = self.client.account();
        let me = account.user_id.clone();
        let avatar = pictures::avatar(128, &account.username, self.picture(&me).as_ref());
        avatar.set_halign(gtk::Align::Center);
        let name = gtk::Label::new(Some(&format!("@{}", account.username)));
        name.add_css_class("title-2");
        name.set_selectable(true);
        let rename = gtk::Button::with_label("Change Username…");
        rename.add_css_class("flat");
        rename.set_halign(gtk::Align::Center);
        let choose = gtk::Button::with_label("Choose Picture…");
        choose.add_css_class("pill");
        choose.add_css_class("suggested-action");
        let remove = gtk::Button::with_label("Remove Picture");
        remove.add_css_class("pill");
        remove.set_visible(avatar.custom_image().is_some());
        let buttons = gtk::Box::new(gtk::Orientation::Vertical, 8);
        buttons.set_halign(gtk::Align::Center);
        buttons.append(&choose);
        buttons.append(&remove);
        let note =
            gtk::Label::new(Some("Only the people you talk to can see your picture: it's end-to-end encrypted."));
        note.set_wrap(true);
        note.set_justify(gtk::Justification::Center);
        note.add_css_class("dim-label");
        note.add_css_class("caption");
        let details =
            gtk::Label::new(Some(&format!("This device: {}\nServer: {}", account.device_id, account.server_url)));
        details.set_selectable(true);
        details.set_wrap(true);
        details.set_justify(gtk::Justification::Center);
        details.add_css_class("dim-label");
        details.add_css_class("caption");
        let column = gtk::Box::new(gtk::Orientation::Vertical, 14);
        column.set_margin_top(12);
        column.set_margin_bottom(24);
        column.set_margin_start(24);
        column.set_margin_end(24);
        column.append(&avatar);
        column.append(&name);
        column.append(&rename);
        column.append(&buttons);
        column.append(&note);
        let recovery = self.recovery_section(&column);
        column.append(&recovery);
        let delete = gtk::Button::builder().label("Delete Account…").halign(gtk::Align::Center).build();
        delete.add_css_class("flat");
        delete.add_css_class("error");
        column.append(&delete);
        column.append(&details);
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        let scroller = gtk::ScrolledWindow::builder()
            .child(&column)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .build();
        toolbar.set_content(Some(&scroller));
        let dialog = adw::Dialog::builder().title("Your Account").content_width(380).child(&toolbar).build();
        rename.connect_clicked(clone!(
            #[weak(rename_to = ui)]
            self,
            #[weak]
            dialog,
            #[weak]
            name,
            move |_| {
                glib::spawn_future_local(async move {
                    let current = ui.client.username();
                    let Some(wanted) = dialogs::ask_text(
                        &dialog,
                        "Change Username",
                        "Everyone you talk to will see the new one. Your old username stays reserved for you for 30 days, and you can change it once a week.",
                        "New username",
                        &current,
                        "Change",
                    )
                    .await
                    else {
                        return;
                    };
                    let client = ui.client.clone();
                    match rt::run(async move { client.change_username(&wanted).await }).await {
                        Ok(()) => {
                            name.set_label(&format!("@{}", ui.client.username()));
                            ui.toast("Username changed.");
                        }
                        Err(error) => ui.toast(&error.to_string()),
                    }
                });
            }
        ));

        delete.connect_clicked(clone!(
            #[weak(rename_to = ui)]
            self,
            #[weak]
            dialog,
            move |delete| {
                glib::spawn_future_local(clone!(
                    #[weak]
                    delete,
                    async move {
                        let username = ui.client.username();
                        if !dialogs::confirm_deletion(&dialog, &username).await {
                            return;
                        }
                        delete.set_sensitive(false);
                        if let Err(error) = ui.delete_account(username).await {
                            delete.set_sensitive(true);
                            ui.toast(&format!("Couldn't delete your account: {error}"));
                        }
                    }
                ));
            }
        ));

        // Set (Some) or remove (None) the picture, then show the result.
        let apply = Rc::new(clone!(
            #[weak(rename_to = ui)]
            self,
            #[weak]
            avatar,
            #[weak]
            remove,
            #[weak]
            choose,
            move |image: Option<glib::Bytes>| {
                let me = me.clone();
                glib::spawn_future_local(async move {
                    choose.set_sensitive(false);
                    remove.set_sensitive(false);
                    let client = ui.client.clone();
                    let bytes = image.map(|image| image.to_vec());
                    let result = rt::run(async move { client.set_picture(bytes.as_deref(), "image/png").await }).await;
                    choose.set_sensitive(true);
                    remove.set_sensitive(true);
                    match result {
                        Ok(()) => {
                            ui.pictures.forget(&me);
                            let picture = ui.picture(&me);
                            avatar.set_custom_image(picture.as_ref());
                            remove.set_visible(picture.is_some());
                            if let Some(view) = ui.current.borrow().as_ref() {
                                view.reload();
                            }
                            ui.queue_refresh();
                        }
                        Err(error) => ui.toast(&format!("Couldn't change your picture: {error}")),
                    }
                });
            }
        ));
        choose.connect_clicked(clone!(
            #[weak(rename_to = ui)]
            self,
            #[strong]
            apply,
            move |_| {
                let apply = apply.clone();
                glib::spawn_future_local(clone!(
                    #[weak]
                    ui,
                    async move {
                        match pictures::choose(&ui.window).await {
                            Some(Ok(image)) => apply(Some(image)),
                            Some(Err(problem)) => ui.toast(&problem),
                            None => {}
                        }
                    }
                ));
            }
        ));
        remove.connect_clicked(move |_| apply(None));
        // Not the name: a selectable label that starts focused shows up selected.
        dialog.set_focus(Some(&choose));
        dialog.present(Some(&self.window));
    }

    /// Delete the account from the server, then start over: what's on this
    /// computer goes once nothing uses it any more.
    async fn delete_account(&self, username: String) -> anyhow::Result<()> {
        let client = self.client.clone();
        rt::run(async move { client.delete_account(&username).await }).await?;
        let profile = std::env::var("TETHER_PROFILE").ok().filter(|profile| !profile.is_empty());
        std::fs::write(keystore::data_dir(profile.as_deref()).join(DELETED), "")?;
        crate::start_over();
        self.application.quit();
        Ok(())
    }

    /// The account dialog's recovery key part: set one up, replace it, or
    /// turn it off. `parent` is for its questions.
    fn recovery_section(self: &Rc<Self>, parent: &gtk::Box) -> gtk::Box {
        let heading = gtk::Label::builder().label("Recovery Key").halign(gtk::Align::Center).build();
        heading.add_css_class("heading");
        let status = gtk::Label::builder().label("Checking…").wrap(true).justify(gtk::Justification::Center).build();
        status.add_css_class("dim-label");
        status.add_css_class("caption");
        let set_up = gtk::Button::builder().label("Set Up Recovery Key…").halign(gtk::Align::Center).build();
        set_up.add_css_class("pill");
        set_up.set_sensitive(false);
        let turn_off = gtk::Button::builder().label("Turn Off").halign(gtk::Align::Center).visible(false).build();
        turn_off.add_css_class("flat");
        let section = gtk::Box::new(gtk::Orientation::Vertical, 8);
        section.set_margin_top(8);
        section.append(&heading);
        section.append(&status);
        section.append(&set_up);
        section.append(&turn_off);

        let enabled = Rc::new(Cell::new(false));
        let show = Rc::new(clone!(
            #[weak]
            status,
            #[weak]
            set_up,
            #[weak]
            turn_off,
            #[strong]
            enabled,
            move |on: bool| {
                enabled.set(on);
                status.set_label(if on {
                    "On. With your username and recovery key you can restore your account and conversations \
                     on a new device if you lose all of yours."
                } else {
                    "Off. If you lose every device with Tether on it, your account and conversations are gone. \
                     A recovery key lets you restore them on a new device."
                });
                set_up.set_label(if on { "Make a New Recovery Key…" } else { "Set Up Recovery Key…" });
                if on {
                    set_up.remove_css_class("suggested-action");
                } else {
                    set_up.add_css_class("suggested-action");
                }
                set_up.set_sensitive(true);
                turn_off.set_visible(on);
                turn_off.set_sensitive(true);
            }
        ));
        glib::spawn_future_local(clone!(
            #[weak(rename_to = ui)]
            self,
            #[weak]
            status,
            #[strong]
            show,
            async move {
                let client = ui.client.clone();
                match rt::run(async move { client.recovery_enabled().await }).await {
                    Ok(on) => show(on),
                    Err(error) => status.set_label(&format!("Couldn't check: {error}")),
                }
            }
        ));
        set_up.connect_clicked(clone!(
            #[weak(rename_to = ui)]
            self,
            #[weak]
            parent,
            #[strong]
            show,
            #[strong]
            enabled,
            move |button| {
                let show = show.clone();
                let replacing = enabled.get();
                glib::spawn_future_local(clone!(
                    #[weak]
                    ui,
                    #[weak]
                    parent,
                    #[weak]
                    button,
                    async move {
                        if replacing
                            && !dialogs::confirm(
                                &parent,
                                "Make a New Recovery Key?",
                                "Your current recovery key stops working.",
                                "Make New Key",
                            )
                            .await
                        {
                            return;
                        }
                        button.set_sensitive(false);
                        let client = ui.client.clone();
                        match rt::run(async move { client.set_up_recovery().await }).await {
                            Ok(key) => {
                                show(true);
                                dialogs::show_recovery_key(&parent, &key).await;
                            }
                            Err(error) => {
                                button.set_sensitive(true);
                                ui.toast(&format!("Couldn't set up a recovery key: {error}"));
                            }
                        }
                    }
                ));
            }
        ));
        turn_off.connect_clicked(clone!(
            #[weak(rename_to = ui)]
            self,
            #[weak]
            parent,
            #[strong]
            show,
            move |button| {
                let show = show.clone();
                glib::spawn_future_local(clone!(
                    #[weak]
                    ui,
                    #[weak]
                    parent,
                    #[weak]
                    button,
                    async move {
                        if !dialogs::confirm(
                            &parent,
                            "Turn Off the Recovery Key?",
                            "If you then lose every device with Tether on it, your account and conversations \
                             can't be restored.",
                            "Turn Off",
                        )
                        .await
                        {
                            return;
                        }
                        button.set_sensitive(false);
                        let client = ui.client.clone();
                        match rt::run(async move { client.turn_off_recovery().await }).await {
                            Ok(()) => show(false),
                            Err(error) => {
                                button.set_sensitive(true);
                                ui.toast(&format!("Couldn't turn it off: {error}"));
                            }
                        }
                    }
                ));
            }
        ));
        section
    }
}

fn conversation_row(shown: &Listed) -> gtk::ListBoxRow {
    let Listed { conversation, picture, time, draft, typing } = shown;
    let one_line = || {
        gtk::Label::builder()
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .single_line_mode(true)
            .build()
    };
    let title = one_line();
    title.set_label(&conversation.title);
    title.add_css_class("chat-title");
    let when = gtk::Label::builder().label(time).build();
    when.add_css_class("chat-time");
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    top.append(&title);
    top.append(&when);

    let subtitle = one_line();
    subtitle.add_css_class("chat-preview");
    let last = conversation.last_message.as_deref().unwrap_or("");
    match (conversation.state, draft) {
        (ConversationState::Request, _) => {
            subtitle.set_label("Wants to message you");
            subtitle.add_css_class("accent");
        }
        (ConversationState::Left, _) => subtitle.set_label("You're no longer in this conversation"),
        _ if *typing => {
            subtitle.set_label("typing…");
            subtitle.add_css_class("accent");
        }
        (_, Some(draft)) => {
            subtitle.add_css_class("draft");
            let text = if draft.is_empty() { "attachment" } else { draft };
            subtitle
                .set_markup(&format!("<span foreground=\"#e5534b\">Draft:</span> {}", glib::markup_escape_text(text)));
        }
        _ => match &conversation.last_sender {
            Some(sender) if !last.is_empty() => subtitle.set_label(&format!("{sender}: {last}")),
            _ if last.is_empty() => subtitle.set_label("No messages yet"),
            _ => subtitle.set_label(last),
        },
    }
    let bottom = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    bottom.append(&subtitle);
    if conversation.muted {
        let muted = gtk::Image::from_icon_name("notifications-disabled-symbolic");
        muted.set_tooltip_text(Some("Muted"));
        muted.set_pixel_size(14);
        muted.add_css_class("dim-label");
        bottom.append(&muted);
    }
    if conversation.unread > 0 {
        let count = if conversation.unread > 99 { "99+".into() } else { conversation.unread.to_string() };
        let badge = gtk::Label::new(Some(&count));
        badge.add_css_class("unread-badge");
        if conversation.muted {
            badge.add_css_class("quiet");
        }
        badge.set_valign(gtk::Align::Center);
        bottom.append(&badge);
    }
    let text = gtk::Box::new(gtk::Orientation::Vertical, 3);
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    text.append(&top);
    text.append(&bottom);
    let row_box = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row_box.append(&pictures::avatar(44, &conversation.title, picture.as_ref()));
    row_box.append(&text);
    let row = gtk::ListBoxRow::builder().child(&row_box).build();
    row.add_css_class("chat-row");
    if conversation.unread > 0 {
        row.add_css_class("unread");
    }
    row.set_widget_name(&conversation.id);
    row
}
