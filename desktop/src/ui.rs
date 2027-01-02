//! The main window: conversations on the left, the open one on the right.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
    time::{Duration, Instant},
};

use adw::prelude::*;
use gtk::{
    gdk, gio,
    glib::{self, clone},
};
use tether_core::{
    Client, ClientConfig, Conversation, ConversationKind, ConversationState, Event, Hit, InACall, Message, Person,
};

use crate::{
    actions,
    call::{self, CallPage, CallWindow, Calls},
    clock,
    conversation::{ConversationView, Draft},
    default_server, dialogs,
    emojis::Emojis,
    files,
    home::Home,
    keystore,
    look::{self, Flight, Hue, Pages, Turn, Whereabouts},
    memory,
    notify::{self, Notifications, Press},
    onboarding, people, pictures, rt, settings, tray,
    update::{self, Updates},
    viewer::Viewer,
    zoom::px,
};

/// Says that the account here was deleted or signed out, until its files are
/// gone too.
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
        // All there is in a call fits in that.
        .width_request(px(360))
        .height_request(px(290))
        .build();
    keep_focus_in_dialogs(&window);
    remember_size(&window, profile.as_deref());
    notice_what_is_under_the_pointer(&window);
    look::glide_in(&window);
    begin(application, &window, profile, background);
    if !background {
        window.present();
    }
}

/// Open the account that's on this computer, or ask who's there.
fn begin(application: &adw::Application, window: &adw::ApplicationWindow, profile: Option<String>, background: bool) {
    let spinner = adw::Spinner::builder().width_request(px(32)).height_request(px(32)).build();
    let page = gtk::Overlay::builder().child(&spinner).build();
    window.set_content(Some(&page));
    glib::spawn_future_local(clone!(
        #[weak]
        window,
        #[weak]
        application,
        async move {
            let mut config = ClientConfig {
                // Another one can be chosen when signing up, too.
                server_url: default_server(),
                data_dir: keystore::data_dir(profile.as_deref()),
                db_key: [0; 32],
            };
            let failed =
                |title: &str, detail: &str| couldnt_begin(&application, &window, profile.clone(), title, detail);
            // Deleted before Tether started over. The files were in use then.
            let deleted = config.data_dir.join(DELETED);
            if deleted.exists()
                && let Err(error) = Client::erase(&config).and_then(|()| std::fs::remove_file(&deleted))
            {
                return failed("Couldn't Erase Your Old Account", &error.to_string());
            }
            let there = Client::exists(&config);
            config.db_key = match rt::run(keystore::db_key(profile.clone(), !there)).await {
                Ok(key) => key,
                Err(error) => {
                    tracing::warn!("no database key: {error:#}");
                    let title = if there { "Couldn't Open Your Account" } else { "Couldn't Start Tether" };
                    let plain = error.to_string() == keystore::NO_KEY;
                    return failed(title, &if plain { error.to_string() } else { format!("{error:#}") });
                }
            };
            if there {
                match rt::run(Client::open(config)).await {
                    Ok(client) => {
                        if update::first(&client, &window, &page, background).await {
                            return application.quit();
                        }
                        Ui::start(&application, &window, client);
                    }
                    Err(tether_core::Error::Unreadable) => failed("Couldn't Open Your Account", keystore::NO_KEY),
                    Err(error) => failed("Couldn't Open Your Account", &error.to_string()),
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

/// Why the account couldn't be opened, and the ways on: trying again, once
/// the keyring is unlocked, say, or doing without what's on this computer.
fn couldnt_begin(
    application: &adw::Application,
    window: &adw::ApplicationWindow,
    profile: Option<String>,
    title: &str,
    detail: &str,
) {
    let again = gtk::Button::builder().label("Try Again").css_classes(["pill", "suggested-action"]).build();
    let erase = gtk::Button::builder().label("Erase and Start Over…").css_classes(["pill"]).build();
    let buttons = gtk::Box::new(gtk::Orientation::Vertical, px(10));
    buttons.set_halign(gtk::Align::Center);
    buttons.append(&again);
    buttons.append(&erase);
    let page = adw::StatusPage::builder()
        .icon_name("dialog-error-symbolic")
        .title(title)
        .description(glib::markup_escape_text(detail).as_str())
        .child(&buttons)
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&page));
    window.set_content(Some(&toolbar));
    window.present();
    again.grab_focus();
    again.connect_clicked(clone!(
        #[weak]
        application,
        #[weak]
        window,
        #[strong]
        profile,
        move |_| begin(&application, &window, profile.clone(), false)
    ));
    let config = ClientConfig {
        server_url: default_server(),
        data_dir: keystore::data_dir(profile.as_deref()),
        db_key: [0; 32],
    };
    erase.set_visible(Client::exists(&config));
    erase.connect_clicked(clone!(
        #[weak]
        application,
        #[weak]
        window,
        move |_| {
            let (config, profile) = (config.clone(), profile.clone());
            glib::spawn_future_local(async move {
                if !confirm_erasing(&window).await {
                    return;
                }
                match Client::erase(&config).and_then(|()| keystore::forget(profile.as_deref())) {
                    Ok(()) => begin(&application, &window, profile, false),
                    Err(error) => {
                        let title = "Couldn't Erase Your Old Account";
                        couldnt_begin(&application, &window, profile, title, &error.to_string());
                    }
                }
            });
        }
    ));
}

async fn confirm_erasing(window: &adw::ApplicationWindow) -> bool {
    let what = "The chats on it are erased. Any on your other devices stay there.";
    dialogs::confirm(window, "Erase Tether on This Computer?", what, "Erase").await
}

/// What had the keyboard in a dialog can go (someone's row, once they're
/// unblocked). Then it goes to something else in there: with it nowhere,
/// Escape doesn't close the dialog and Tab doesn't lead through it.
fn keep_focus_in_dialogs(window: &adw::ApplicationWindow) {
    window.connect_focus_widget_notify(|window| {
        if window.visible_dialog().is_none() || gtk::prelude::GtkWindowExt::focus(window).is_some() {
            return;
        }
        // Once it's clear that nothing else took it.
        let window = window.downgrade();
        glib::timeout_add_local_once(Duration::from_millis(150), move || {
            let Some(window) = window.upgrade() else { return };
            if gtk::prelude::GtkWindowExt::focus(&window).is_none()
                && let Some(dialog) = window.visible_dialog()
            {
                dialogs::focus_quietly(&dialog, || {
                    dialog.child_focus(gtk::DirectionType::TabForward);
                });
            }
        });
    });
}

/// When something moves under a pointer that rests, GTK wants to look anew at
/// what's there. But only Wayland makes it do so at once: elsewhere it waits
/// for the mouse's next event. That can be a click, and the click went to what
/// had been there before: the first one on a call that was just coming in did
/// nothing.
fn notice_what_is_under_the_pointer(window: &adw::ApplicationWindow) {
    window.connect_realize(|window| {
        if gtk::prelude::WidgetExt::display(window).backend().is_wayland() {
            return;
        }
        if let Some(clock) = window.frame_clock() {
            clock.connect_layout(|clock| clock.request_phase(gdk::FrameClockPhase::FLUSH_EVENTS));
        }
    });
}

/// The window opens as big as it was last time, and on Windows where it was.
/// (Elsewhere the desktop decides that.)
fn remember_size(window: &adw::ApplicationWindow, profile: Option<&str>) {
    let name = profile.map_or_else(|| "window.ini".to_owned(), |profile| format!("window-{profile}.ini"));
    let path = glib::user_data_dir().join("tether").join(name);
    let saved = glib::KeyFile::new();
    let _ = saved.load_from_file(&path, glib::KeyFileFlags::NONE);
    let size = |key: &str, usual: i32| saved.integer("window", key).ok().filter(|size| *size >= 200).unwrap_or(usual);
    window.set_default_size(size("width", px(980)), size("height", px(700)));
    window.set_maximized(saved.boolean("window", "maximized").unwrap_or(false));
    #[cfg(windows)]
    crate::frame::start(window, saved.integer("window", "x").ok().zip(saved.integer("window", "y").ok()));
    let save = move |window: &adw::ApplicationWindow| {
        let size = glib::KeyFile::new();
        size.set_integer("window", "width", window.default_width());
        size.set_integer("window", "height", window.default_height());
        size.set_boolean("window", "maximized", window.is_maximized());
        #[cfg(windows)]
        if let Some(place) = crate::frame::place(window) {
            size.set_integer("window", "x", place.x);
            size.set_integer("window", "y", place.y);
            size.set_integer("window", "width", place.width);
            size.set_integer("window", "height", place.height);
        }
        if let Err(error) = size.save_to_file(&path) {
            tracing::info!("couldn't remember the window's size: {error}");
        }
    };
    let save = Rc::new(save);
    window.connect_close_request(clone!(
        #[strong]
        save,
        move |window| {
            save(window);
            glib::Propagation::Proceed
        }
    ));
    if let Some(application) = window.application() {
        application.connect_shutdown(clone!(
            #[weak]
            window,
            move |_| save(&window)
        ));
    }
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
    pub split: adw::NavigationSplitView,
    list: gtk::ListBox,
    /// Has its rows glide when their order changes.
    places: look::Places,
    list_stack: gtk::Stack,
    /// Around it: what's found comes as what isn't goes.
    list_melts: look::Melts,
    search: gtk::SearchEntry,
    /// "Nothing found", and starting a chat with whoever was typed.
    not_found: adw::StatusPage,
    /// People there's no chat with yet whose name is searched for, under the
    /// chats.
    others: gtk::Box,
    other_list: gtk::ListBox,
    /// Messages with what's searched for in them, under those.
    hits: gtk::Box,
    hit_list: gtk::ListBox,
    /// Where each of them is: conversation and message.
    hit_places: RefCell<Vec<(String, String)>>,
    /// Counts the searches: an answer to an old one is thrown away.
    searches: Cell<u64>,
    /// The list as drawn: only what changed is drawn again.
    rows: RefCell<Vec<(Listed, gtk::ListBoxRow)>>,
    /// Unfinished messages, by conversation, until Tether quits.
    pub drafts: RefCell<HashMap<String, Draft>>,
    content: adw::NavigationPage,
    /// What the content side shows: a conversation, the call, or nothing.
    pub pages: Pages,
    /// Where whoever was just clicked on is on the first page.
    leaving: RefCell<Option<Whereabouts>>,
    /// The page with everybody on the line, once it was needed, and whether
    /// it's there now.
    home: RefCell<Option<Home>>,
    at_home: Cell<bool>,
    /// "Back to Call", while a call runs out of sight.
    call_bar: gtk::Revealer,
    call: RefCell<Option<CallPage>>,
    showing_call: Cell<bool>,
    toasts: adw::ToastOverlay,
    /// The photos or videos that are looked at, over all of the window.
    pub viewer: RefCell<Option<Rc<Viewer>>>,
    /// How many conversations were opened so far.
    pub views_made: Cell<usize>,
    clock_banner: adw::Banner,
    pub emojis: Emojis,
    pub updates: Updates,
    /// Do Not Disturb: how to turn it on, or off again.
    quiet_menu: gio::Menu,
    /// There while it's on.
    quiet_button: gtk::Button,
    /// Whose Tether this is, under the chats.
    me: gtk::Button,
    current: RefCell<Option<Rc<ConversationView>>>,
    refresh_queued: Cell<bool>,
    /// Decrypted attachments.
    pub files: files::Recent,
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
    /// When someone last came back to it (`clock::now_ms`).
    back: Cell<i64>,
    /// "Signed Out" is there instead of the chats.
    signed_out: Cell<bool>,
}

/// How long after the last touch a message in the open conversation counts
/// as seen. A window left in front with nobody there mustn't mark things
/// read: that tells the sender "seen", and keeps the phone quiet.
const PRESENT: Duration = Duration::from_secs(120);
/// What the core keeps the open conversation under.
const OPEN: &str = "open";
/// Older than this when it arrives, a message piled up while Tether was away.
const PILED_UP_MS: i64 = 60_000;

/// Somebody did this. When something moves under a pointer that only lies
/// there, GTK makes up a movement, which has no time: a message that came in
/// must not count as somebody who reads it. Nor must another window that
/// comes and goes over this one.
fn by_somebody(event: &gdk::Event) -> bool {
    match event.event_type() {
        gdk::EventType::MotionNotify => event.time() != gdk::CURRENT_TIME,
        gdk::EventType::EnterNotify | gdk::EventType::LeaveNotify => false,
        _ => true,
    }
}

/// Someone's using this computer, or watching something on the whole screen.
#[cfg(windows)]
fn somebody_there() -> bool {
    use windows_sys::Win32::{
        System::SystemInformation::GetTickCount,
        UI::{
            Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
            Shell::{
                QUNS_BUSY, QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
                SHQueryUserNotificationState,
            },
        },
    };
    let mut state = 0;
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: both fill in what's given, which is of the right size.
    unsafe {
        if SHQueryUserNotificationState(&mut state) == 0 {
            match state {
                // Locked, or a screen saver.
                QUNS_NOT_PRESENT => return false,
                QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE => return true,
                _ => {}
            }
        }
        GetLastInputInfo(&mut last) != 0 && GetTickCount().wrapping_sub(last.dwTime) < 300_000
    }
}

/// Someone's using this computer, as far as its desktop says: the screen
/// isn't locked, and it hasn't been left alone.
#[cfg(not(windows))]
fn somebody_there() -> bool {
    let says = |hint: &str| {
        let bus = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE).ok()?;
        let answer = bus.call_sync(
            Some("org.freedesktop.login1"),
            "/org/freedesktop/login1/session/auto",
            "org.freedesktop.DBus.Properties",
            "Get",
            Some(&("org.freedesktop.login1.Session", hint).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            1000,
            gio::Cancellable::NONE,
        );
        answer.ok()?.child_value(0).as_variant()?.get::<bool>()
    };
    !(says("LockedHint").unwrap_or(false) || says("IdleHint").unwrap_or(false))
}

/// A conversation as the list shows it.
#[derive(Clone, PartialEq)]
struct Listed {
    conversation: Conversation,
    hue: Hue,
    picture: Option<gdk::Texture>,
    time: String,
    draft: Option<String>,
    /// Who's typing in it.
    typing: Vec<String>,
    /// Something unread in it is meant for you.
    mentioned: bool,
    /// The call going on in it.
    call: Option<Call>,
}

/// A call going on in a chat.
#[derive(Clone, PartialEq)]
pub struct Call {
    /// Its id. `None`: this computer is in it.
    pub to_join: Option<String>,
    /// Who else is in it (user ids), where that's known.
    pub people: Vec<String>,
    /// What the chat says of it.
    says: String,
    /// That it began is one of the chat's unread messages.
    unread: bool,
}

impl Call {
    fn new(call: Option<InACall>, joined: bool, me: &str) -> Self {
        let says = if joined {
            "You're in this call".to_owned()
        } else {
            call.as_ref().and_then(InACall::summary).unwrap_or_else(|| "There's a call".to_owned())
        };
        let people = call.iter().flat_map(|call| &call.people).map(|person| person.user_id.clone());
        Self {
            people: people.filter(|id| id != me).collect(),
            unread: call.as_ref().is_some_and(|call| call.unread),
            to_join: call.map(|call| call.call_id).filter(|_| !joined),
            says,
        }
    }
}

impl Ui {
    pub fn start(application: &adw::Application, window: &adw::ApplicationWindow, client: Client) -> Rc<Self> {
        let list = gtk::ListBox::new();
        list.add_css_class("navigation-sidebar");
        let places = look::Places::new(&list);
        let found = |heading: &str| {
            let found = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
            found.add_css_class("navigation-sidebar");
            let part = gtk::Box::builder().orientation(gtk::Orientation::Vertical).visible(false).build();
            part.append(&gtk::Label::builder().label(heading).xalign(0.0).css_classes(["list-heading"]).build());
            part.append(&found);
            (part, found)
        };
        let (others, other_list) = found("People");
        let (hits, hit_list) = found("Messages");
        let lists = gtk::Box::new(gtk::Orientation::Vertical, 0);
        lists.append(&places);
        lists.append(&others);
        lists.append(&hits);
        let list_scroller = gtk::ScrolledWindow::builder()
            .child(&lists)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        // Beside it, the other side has a button to start one. Not on a
        // narrow window, which shows only this.
        let first_chat = gtk::Button::builder()
            .label("New Chat")
            .action_name("app.new-dm")
            .halign(gtk::Align::Center)
            .css_classes(["pill", "suggested-action"])
            .visible(false)
            .build();
        let no_conversations = adw::StatusPage::builder()
            .icon_name("chat-message-new-symbolic")
            .title("No Chats Yet")
            .description("They show up here.")
            .child(&first_chat)
            .build();
        no_conversations.add_css_class("compact");
        let not_found = adw::StatusPage::builder().icon_name("edit-find-symbolic").title("Nothing Found").build();
        not_found.add_css_class("compact");
        let list_stack = gtk::Stack::new();
        list_stack.add_named(&list_scroller, Some("list"));
        list_stack.add_named(&no_conversations, Some("empty"));
        list_stack.add_named(&not_found, Some("not-found"));
        let list_melts = look::Melts::new(&list_stack);
        list_melts.set_vexpand(true);
        let search = gtk::SearchEntry::builder().placeholder_text("Search").search_delay(0).build();

        // The dialog has a button for a group, too.
        let new_button = gtk::Button::builder()
            .icon_name("chat-message-new-symbolic")
            .tooltip_text("New Chat or Group")
            .action_name("app.new-dm")
            .build();
        let main_menu = gio::Menu::new();
        let quiet_menu = gio::Menu::new();
        main_menu.append_section(None, &quiet_menu);
        for section in [
            [("Settings", "app.account"), ("Link a Device…", "app.link-device")].as_slice(),
            &[("Keyboard Shortcuts", "app.shortcuts"), ("About Tether", "app.about")],
            &[("Quit", "app.quit")],
        ] {
            let part = gio::Menu::new();
            for (label, action) in section {
                part.append(Some(label), Some(action));
            }
            main_menu.append_section(None, &part);
        }
        let menu_button = gtk::MenuButton::builder()
            .icon_name("open-menu-symbolic")
            .tooltip_text("Main Menu")
            .menu_model(&main_menu)
            .primary(true)
            .css_classes(["flat"])
            .build();
        dialogs::hush_while_open(&menu_button);
        // Back to where everybody is.
        let brand = gtk::Button::builder()
            .child(&look::name(28))
            .tooltip_text("Your People")
            .action_name("app.home")
            .css_classes(["flat", "brand"])
            .halign(gtk::Align::Start)
            .build();
        let sidebar_header = adw::HeaderBar::builder().show_title(false).build();
        sidebar_header.pack_start(&brand);
        sidebar_header.pack_end(&new_button);
        let quiet_button = gtk::Button::builder()
            .icon_name("notifications-disabled-symbolic")
            .action_name("app.quiet")
            .action_target(&0i64.to_variant())
            .visible(false)
            .build();
        let me = gtk::Button::builder()
            .tooltip_text("Your Account")
            .action_name("app.account")
            .hexpand(true)
            .css_classes(["flat", "who"])
            .build();
        let myself = gtk::Box::builder().spacing(px(2)).css_classes(["self"]).build();
        for part in [me.upcast_ref::<gtk::Widget>(), quiet_button.upcast_ref(), menu_button.upcast_ref()] {
            part.set_valign(gtk::Align::Center);
            myself.append(part);
        }
        let sidebar_toolbar = adw::ToolbarView::new();
        sidebar_toolbar.add_css_class("chats");
        sidebar_toolbar.add_top_bar(&sidebar_header);
        // Shown while this computer's clock is too far off for encryption.
        let clock_banner = adw::Banner::new("");
        sidebar_toolbar.add_top_bar(&clock_banner);
        let updates = Updates::new();
        // Under the chats: coming in over them, it would move them away from
        // under the pointer.
        sidebar_toolbar.add_bottom_bar(&updates.banner);
        sidebar_toolbar.add_bottom_bar(&look::Melts::new(&myself));
        let sidebar_content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        sidebar_content.append(&search);
        sidebar_content.append(&list_melts);
        sidebar_toolbar.set_content(Some(&sidebar_content));
        let sidebar = adw::NavigationPage::builder().title("Tether").child(&sidebar_toolbar).build();

        let pages = Pages::default();
        let content = adw::NavigationPage::builder().title("Tether").child(&pages).build();

        let split = adw::NavigationSplitView::builder()
            .sidebar(&sidebar)
            .content(&content)
            .min_sidebar_width(304.0)
            .max_sidebar_width(304.0)
            .build();
        let whole = look::Melts::new(&split);
        split.connect_collapsed_notify(clone!(
            #[weak]
            whole,
            move |split| {
                // The list goes at once, and the chat takes its room. A window
                // hides all this while it gets narrow. Otherwise it's a call
                // that gets the whole screen, and glides there.
                if !whole.is_mapped() {
                    whole.turn();
                }
                if split.is_collapsed() {
                    split.add_css_class("collapsed");
                } else {
                    split.remove_css_class("collapsed");
                }
            }
        ));
        let toasts = adw::ToastOverlay::new();
        toasts.add_css_class("over-composer");
        toasts.set_child(Some(&whole));
        window.set_content(Some(&toasts));
        let narrow =
            adw::Breakpoint::new(adw::BreakpointCondition::parse("max-width: 660sp").expect("valid condition"));
        narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
        narrow.add_setter(&first_chat, "visible", Some(&true.to_value()));
        window.add_breakpoint(narrow);

        let (notifications, happened) = Notifications::start();
        let ui = Rc::new(Self {
            client: client.clone(),
            application: application.clone(),
            window: window.clone(),
            split,
            list,
            places,
            list_stack,
            list_melts,
            search,
            not_found,
            others,
            other_list,
            hits,
            hit_list,
            hit_places: RefCell::default(),
            searches: Cell::new(0),
            rows: RefCell::default(),
            drafts: RefCell::new(Draft::kept(&client)),
            content,
            pages,
            leaving: RefCell::default(),
            home: RefCell::default(),
            at_home: Cell::new(false),
            call_bar: gtk::Revealer::new(),
            call: RefCell::default(),
            showing_call: Cell::new(false),
            toasts,
            viewer: RefCell::default(),
            views_made: Cell::default(),
            clock_banner,
            emojis: Emojis::default(),
            updates,
            quiet_menu,
            quiet_button,
            me,
            current: RefCell::default(),
            refresh_queued: Cell::new(false),
            files: files::Recent::default(),
            thumbnails: Default::default(),
            calls: Calls::new(),
            tray: RefCell::default(),
            #[cfg(windows)]
            taskbar: crate::taskbar::Taskbar::new(window),
            notifications,
            touched: Rc::new(Cell::new(Instant::now())),
            back: Cell::new(clock::now_ms()),
            signed_out: Cell::new(false),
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
        ui.split.connect_collapsed_notify(clone!(
            #[weak]
            ui,
            move |_| {
                // Not while the window is being laid out.
                glib::idle_add_local_once(move || {
                    if let Some(view) = ui.current.borrow().as_ref() {
                        view.width_changed();
                    }
                });
            }
        ));
        ui.content.connect_hidden(clone!(
            #[weak]
            ui,
            move |_| {
                // Back to the list on a narrow window.
                if ui.split.is_collapsed() {
                    ui.leave_current();
                    ui.keep_open("");
                    ui.queue_refresh();
                }
            }
        ));
        window.connect_is_active_notify(clone!(
            #[weak]
            ui,
            move |window| {
                if window.is_active() {
                    ui.come_back();
                }
            }
        ));
        ui.add_search();
        ui.show_empty();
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
        ui.reopen();
        ui.show_quiet();
        ui.watch_clock();
        ui.watch_use();
        update::watch(&ui);
        if ui.client.signed_out() {
            ui.show_signed_out();
        }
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
            move |_| ui.finish()
        ));
        ui
    }

    /// Tether is about to be gone: what can't wait for the next time.
    fn finish(&self) {
        if let Some(view) = &*self.current.borrow() {
            view.keep_draft();
        }
        // Gone at once, whatever it takes to leave a call.
        self.window.set_visible(false);
        gtk::prelude::WidgetExt::display(&self.window).flush();
        self.calls.quit();
        self.notifications.close_all();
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
                        tray.set_quiet(notify::quiet().is_some());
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
                    tray::Request::Quiet if notify::quiet().is_some() => ui.set_quiet(0),
                    tray::Request::Quiet => ui.set_quiet(60),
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

    /// Do Not Disturb for that many minutes: 0 turns it off, and a negative
    /// number leaves it on until someone does.
    fn set_quiet(self: &Rc<Self>, minutes: i64) {
        notify::set_quiet(match minutes {
            0 => None,
            1.. => Some(clock::now_ms() + minutes * 60_000),
            _ => Some(notify::UNTIL_TURNED_OFF),
        });
        self.show_quiet();
        if minutes != 0 {
            self.toast("Nothing pops up, rings or makes a sound on this computer now.");
        }
    }

    /// Say whether Do Not Disturb is on, and notice when it's over.
    fn show_quiet(self: &Rc<Self>) {
        const LOOK: u32 = 15;
        const FOR: [(&str, i64); 3] = [("For 1 Hour", 60), ("For 4 Hours", 4 * 60), ("Until You Turn It Off", -1)];
        let quiet = notify::quiet();
        self.quiet_menu.remove_all();
        if quiet.is_some() {
            self.quiet_menu.append(Some("Turn Off Do Not Disturb"), Some("app.quiet(int64 0)"));
        } else {
            let times = gio::Menu::new();
            for (label, minutes) in FOR {
                times.append(Some(label), Some(&format!("app.quiet(int64 {minutes})")));
            }
            self.quiet_menu.append_submenu(Some("Do Not Disturb"), &times);
        }
        let until = match quiet {
            Some(until) if until < notify::UNTIL_TURNED_OFF => format!(" until {}", clock::brief_ahead(until)),
            _ => String::new(),
        };
        self.quiet_button.set_tooltip_text(Some(&format!("Do Not Disturb{until}. Click to Turn It Off")));
        if let Some(tray) = self.tray.borrow().as_ref() {
            tray.set_quiet(quiet.is_some());
        }
        if self.quiet_button.get_visible() == quiet.is_some() {
            return;
        }
        look::shows(&self.quiet_button, quiet.is_some());
        if quiet.is_none() {
            return;
        }
        // Not one wait until then: that would stand still while the computer
        // sleeps.
        glib::timeout_add_seconds_local(
            LOOK,
            clone!(
                #[weak(rename_to = ui)]
                self,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    if notify::quiet().is_some() {
                        return glib::ControlFlow::Continue;
                    }
                    ui.show_quiet();
                    glib::ControlFlow::Break
                }
            ),
        );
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
        self.read_emojis();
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
                    view.arrived(&message);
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
                if !fresh || self.on_screen(&announcement.conversation_id) {
                    return;
                }
                // A call to join is said in the window, if somebody's there.
                if self.present() && self.calls.tell(&announcement) {
                    return self.notifications.chime(self);
                }
                self.notifications.announce(self, announcement);
            }
            Event::AnnouncementChanged { announcement } => self.notifications.change(self, &announcement),
            Event::AnnouncementGone { conversation_id, id } => {
                self.calls.untell(&conversation_id, Some(&id));
                self.notifications.withdraw(self, &conversation_id, &id);
            }
            Event::MessageChanged { conversation_id, .. } => {
                if let Some(view) = self.current.borrow().as_ref().filter(|view| view.id == conversation_id) {
                    view.reload();
                }
                self.queue_refresh();
            }
            Event::SignedOut => self.show_signed_out(),
            // The server was wrong about that.
            Event::ConversationsChanged if self.signed_out.get() && !self.client.signed_out() => {
                crate::start_over(&[]);
                self.application.quit();
            }
            Event::ConversationsChanged => {
                self.notifications.read_elsewhere(self);
                self.follow_merged();
                // Also when history from another device filled in messages.
                if let Some(view) = self.current.borrow().as_ref() {
                    view.refresh_header();
                    view.reload();
                }
                self.calls.people_changed();
                self.queue_refresh();
            }
            Event::Rung { conversation_id, call_id, user_ids } => {
                self.calls.rung(&conversation_id, &call_id, &user_ids);
            }
            Event::TurnedDown { conversation_id, call_id, user_id } => {
                self.calls.turned_down(&conversation_id, &call_id, &user_id);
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
                self.picture_changed(&id);
            }
            Event::EmojiChanged { id } => self.emojis.changed(&self.client, &id),
            Event::OwnEmojisChanged => self.read_emojis(),
        }
    }

    /// This account's own.
    fn read_emojis(self: &Rc<Self>) {
        glib::spawn_future_local(clone!(
            #[weak(rename_to = ui)]
            self,
            async move { ui.emojis.read_own(ui.client.clone()).await }
        ));
    }

    /// The window is as narrow as a phone: the list, or one chat.
    pub fn narrow(&self) -> bool {
        self.split.is_collapsed()
    }

    /// Someone's or a group's picture is another one now.
    pub fn picture_changed(self: &Rc<Self>, id: &str) {
        self.pictures.forget(id);
        // Their colour comes with it.
        if let Ok(conversations) = self.client.conversations() {
            self.give_out_colours(&conversations);
        }
        if id == self.client.account().user_id {
            self.show_myself();
        }
        if let Some(view) = self.current.borrow().as_ref() {
            view.reload();
            view.refresh_header();
        }
        self.queue_refresh();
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

    /// Someone's at the window now, and looks at the chats.
    fn present(&self) -> bool {
        self.window.is_active() && self.viewer.borrow().is_none() && self.touched.get().elapsed() < PRESENT
    }

    /// The photos over the chats are closed.
    pub fn looks_again(self: &Rc<Self>) {
        if self.window.is_active() {
            self.come_back();
        }
    }

    /// Whoever goes somewhere else in the window is done with the photos.
    fn leave_viewer(&self) {
        let viewer = self.viewer.borrow().clone();
        if let Some(viewer) = viewer {
            viewer.close();
        }
    }

    /// Nobody would notice if Tether were gone for a moment: its window is
    /// closed, or nobody's at the computer, and nothing is going on in it.
    pub fn unused(&self) -> bool {
        const CLOSED: Duration = Duration::from_secs(60);
        const LEFT_OPEN: Duration = Duration::from_secs(600);
        let open = self.window.is_visible();
        let left = self.touched.get().elapsed() >= if open { LEFT_OPEN } else { CLOSED };
        let something = self.window.visible_dialog().is_some() || self.viewer.borrow().is_some();
        let still = left && !(open && (something || somebody_there()));
        still && !self.busy()
    }

    /// A restart would cut something off: a call, a recording, files that were
    /// picked and not sent yet. (What's been written is kept.)
    pub fn busy(&self) -> bool {
        self.calls.busy()
            || self.drafts.borrow().values().any(Draft::has_files)
            || self.current.borrow().as_ref().is_some_and(|view| view.busy())
    }

    /// Someone's looking at this conversation, and no call covers it.
    fn on_screen(&self, id: &str) -> bool {
        self.present() && !self.showing_call.get() && self.current.borrow().as_ref().is_some_and(|view| view.id == id)
    }

    /// Nobody saw this message come: it's from while nobody was here, also
    /// when it only gets here after them (the computer slept, say).
    pub fn missed(&self, message: &Message) -> bool {
        !self.on_screen(&message.conversation_id) || message.received_at < self.back.get()
    }

    /// Someone's back at the window, or no call covers the conversation any
    /// more: what came meanwhile is seen now.
    fn come_back(self: &Rc<Self>) {
        self.back.set(clock::now_ms());
        if !self.showing_call.get()
            && let Some(id) = self.current_id()
        {
            self.read(&id);
            self.queue_refresh();
        }
    }

    /// The conversation is on screen: nothing in it is unread any more, and
    /// the others may hear so.
    pub fn read(self: &Rc<Self>, id: &str) {
        let _ = self.client.mark_read(id);
        self.notifications.read(self, id);
        self.calls.untell(id, None);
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
            Press::Join(conversation) => {
                come_up();
                match self.client.ongoing_calls().unwrap_or_default().remove(&conversation) {
                    Some(call) => self.calls.join(&conversation, &call.call_id),
                    None => {
                        self.open(&conversation);
                        self.toast("The call is over.");
                    }
                }
            }
        }
    }

    pub fn current_id(&self) -> Option<String> {
        self.current.borrow().as_ref().map(|view| view.id.clone())
    }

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
        let in_use = Rc::new(Cell::new(true));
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
                let used = here || ui.calls.in_call();
                ui.client.set_in_use(used);
                if in_use.replace(used) && !used {
                    memory::give_back();
                }
            }
        );
        #[cfg(target_os = "linux")]
        self.watch_sleep(sleeping, check.clone());
        let input = gtk::EventControllerLegacy::new();
        input.set_propagation_phase(gtk::PropagationPhase::Capture);
        // In a dialog, too.
        input.set_propagation_limit(gtk::PropagationLimit::None);
        input.connect_event(clone!(
            #[strong]
            touched,
            #[strong]
            check,
            #[weak(rename_to = ui)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, event| {
                if !by_somebody(event) {
                    return glib::Propagation::Proceed;
                }
                let away = touched.replace(Instant::now()).elapsed();
                if away >= IDLE {
                    check();
                }
                if away >= PRESENT {
                    ui.come_back();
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

    /// Warn while the clock is wrong: soon after starting, then every
    /// half minute, judged by the server's newest answer. And notice when a
    /// new day begins.
    fn watch_clock(self: &Rc<Self>) {
        glib::timeout_add_seconds_local_once(
            5,
            clone!(
                #[weak(rename_to = ui)]
                self,
                move || ui.show_clock_problem()
            ),
        );
        let day = Cell::new(clock::today());
        glib::timeout_add_seconds_local(
            30,
            clone!(
                #[weak(rename_to = ui)]
                self,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    // "Today" and "Yesterday" are others from midnight on.
                    if day.replace(clock::today()) != clock::today() {
                        ui.handle(Event::ConversationsChanged);
                    }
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
        // Not markup: it may have a file's or someone's name in it.
        let toast = dialogs::toast(text);
        match self.viewer.borrow().as_ref() {
            Some(viewer) => viewer.toast(toast),
            None => self.toasts.add_toast(toast),
        }
    }

    pub fn add_toast(&self, toast: adw::Toast) {
        self.toasts.add_toast(toast);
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
            view.close_details();
        }
    }

    /// Typing above the list narrows it down; Enter opens the first.
    fn add_search(self: &Rc<Self>) {
        self.search.connect_search_changed(clone!(
            #[weak(rename_to = ui)]
            self,
            move |_| {
                ui.list_melts.turn();
                ui.filter_list();
                ui.search_messages();
            }
        ));
        self.search.connect_activate(clone!(
            #[weak(rename_to = ui)]
            self,
            move |_| {
                // Whoever's name it starts, before groups they're only in.
                let wanted = ui.search.text().trim().trim_start_matches('@').to_lowercase();
                let rank = |name: &str| (!name.starts_with(&wanted), !name.contains(&wanted));
                let first = {
                    let rows = ui.rows.borrow();
                    let visible = rows.iter().filter(|(_, row)| row.is_visible()).map(|(shown, _)| &shown.conversation);
                    let ranked = visible.map(|chat| (rank(&chat.title.to_lowercase()), chat.id.clone()));
                    ranked.min_by_key(|(rank, _)| *rank)
                };
                let other = ui.other_list.row_at_index(0).map(|row| (rank(&row.widget_name()), row));
                match (first, other) {
                    (chat, Some((rank, row))) if chat.as_ref().is_none_or(|(chat, _)| rank < *chat) => {
                        row.emit_activate();
                    }
                    (Some((_, id)), _) => {
                        ui.search.set_text("");
                        ui.open(&id);
                    }
                    // The newest message with it in, or a chat with them.
                    _ if ui.hits.is_visible() => ui.open_hit(0),
                    _ => ui.start_with_searched(),
                }
            }
        ));
        self.other_list.connect_row_activated(clone!(
            #[weak(rename_to = ui)]
            self,
            move |_, row| {
                ui.search.set_text("");
                glib::spawn_future_local(ui.start_dm(row.widget_name().to_string()));
            }
        ));
        self.hit_list.connect_row_activated(clone!(
            #[weak(rename_to = ui)]
            self,
            move |_, row| ui.open_hit(row.index() as usize)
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
                let first = ui.rows.borrow().iter().find(|(_, row)| row.is_visible()).map(|(_, row)| row.clone());
                let found = first.or_else(|| ui.other_list.row_at_index(0)).or_else(|| ui.hit_list.row_at_index(0));
                if let Some(row) = found {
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

    fn start_with_searched(self: &Rc<Self>) {
        if let Some(username) = people::username(&self.search.text()) {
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
        self.show_others(&wanted, &rows);
        let page = match (rows.is_empty(), found || self.others.is_visible() || self.hits.is_visible()) {
            (true, _) if wanted.is_empty() => "empty",
            (_, true) => "list",
            _ => "not-found",
        };
        if page == "not-found" {
            let name = people::username(&wanted);
            if let Some(start) = self.not_found.child().and_downcast::<gtk::Button>() {
                start.set_visible(name.is_some());
                start.set_label(&format!("Message @{}", name.unwrap_or_default()));
            }
        }
        self.list_stack.set_visible_child_name(page);
    }

    /// Offer the people from groups with that name who there's no chat with
    /// yet.
    fn show_others(&self, wanted: &str, rows: &[(Listed, gtk::ListBoxRow)]) {
        let known = |person: &Person| {
            let mut chats = rows.iter().map(|(shown, _)| &shown.conversation);
            chats.any(|chat| chat.kind != ConversationKind::Group && chat.members.first() == Some(person))
        };
        let mut people = if wanted.is_empty() { Vec::new() } else { self.people() };
        people.retain(|person| person.username.contains(wanted) && !known(person));
        people.sort_by_key(|person| !person.username.starts_with(wanted));
        let shown: Vec<_> = dialogs::children(self.other_list.upcast_ref()).map(|row| row.widget_name()).collect();
        if !shown.iter().map(|name| name.as_str()).eq(people.iter().map(|person| person.username.as_str())) {
            self.other_list.remove_all();
            for person in &people {
                self.other_list.append(&other_row(person, self.picture(&person.user_id).as_ref()));
            }
        }
        self.others.set_visible(!people.is_empty());
    }

    /// Look for messages with what's typed in them, once typing pauses.
    fn search_messages(self: &Rc<Self>) {
        const PAUSE: Duration = Duration::from_millis(150);
        const SHOWN: usize = 50;
        let asked = self.searches.get() + 1;
        self.searches.set(asked);
        let query = self.search.text().trim().to_owned();
        // One letter is in nearly all of them.
        if query.chars().count() < 2 {
            self.show_hits(&[]);
            return;
        }
        glib::spawn_future_local(clone!(
            #[weak(rename_to = ui)]
            self,
            async move {
                glib::timeout_future(PAUSE).await;
                if ui.searches.get() != asked {
                    return;
                }
                let client = ui.client.clone();
                // Going through everything takes a moment.
                let found = gio::spawn_blocking(move || client.search(&query, None, SHOWN)).await;
                if ui.searches.get() == asked
                    && let Ok(Ok(hits)) = found
                {
                    ui.show_hits(&hits);
                }
            }
        ));
    }

    fn show_hits(&self, hits: &[Hit]) {
        if !hits.is_empty() || self.hits.is_visible() {
            self.list_melts.turn();
        }
        self.hit_list.remove_all();
        for hit in hits {
            if let Ok(conversation) = self.client.conversation(&hit.message.conversation_id) {
                self.hit_list.append(&hit_row(hit, &conversation, self.picture_of(&conversation).as_ref()));
            }
        }
        *self.hit_places.borrow_mut() =
            hits.iter().map(|hit| (hit.message.conversation_id.clone(), hit.message.id.clone())).collect();
        self.hits.set_visible(!hits.is_empty());
        self.filter_list();
    }

    fn open_hit(self: &Rc<Self>, at: usize) {
        let Some((conversation, message)) = self.hit_places.borrow().get(at).cloned() else { return };
        if let Some(view) = self.view(&conversation) {
            view.show_message(&message);
        }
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

    /// The pinned chats, from the top.
    fn pinned(&self) -> Vec<String> {
        let rows = self.rows.borrow();
        let pinned = rows.iter().map(|(shown, _)| &shown.conversation).filter(|chat| chat.pinned);
        pinned.map(|chat| chat.id.clone()).collect()
    }

    /// Move a pinned chat right above another one, or below it.
    fn move_pinned(&self, moved: &str, to: &str, below: bool) {
        if let Err(error) = self.client.order_pinned(&moved_to(self.pinned(), moved, to, below)) {
            self.toast(&error.to_string());
        }
    }

    /// Move a pinned chat up or down by one.
    pub fn step_pinned(&self, moved: &str, down: bool) {
        let pinned = self.pinned();
        let at = pinned.iter().position(|id| id == moved);
        let next = at.and_then(|at| if down { at.checked_add(1) } else { at.checked_sub(1) });
        if let Some(to) = next.and_then(|next| pinned.get(next)) {
            self.move_pinned(moved, to, down);
        }
    }

    /// Open that conversation in the list, counted from the top.
    fn open_nth(self: &Rc<Self>, nth: usize) {
        let rows = self.rows.borrow();
        let id =
            rows.iter().filter(|(_, row)| row.is_visible()).nth(nth).map(|(shown, _)| shown.conversation.id.clone());
        drop(rows);
        if let Some(id) = id {
            self.view(&id);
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

    /// Everybody has a colour: their picture's, or one for their name.
    fn give_out_colours(&self, conversations: &[Conversation]) {
        let people = conversations.iter().flat_map(|conversation| &conversation.members);
        let people: HashMap<_, _> = people.map(|person| (person.user_id.clone(), person.username.clone())).collect();
        let groups = conversations.iter().filter(|conversation| conversation.kind == ConversationKind::Group);
        let groups: HashMap<_, _> = groups.map(|group| (group.id.clone(), group.title.clone())).collect();
        let hues = || -> tether_core::Result<_> {
            let hues = self.client.hues(people.clone(), groups.clone())?;
            if hues.unseen.is_empty() {
                return Ok(hues.of);
            }
            for id in &hues.unseen {
                let picture = self.pictures.get(&self.client, id);
                self.client.look_at_picture(id, &picture.as_ref().map(pictures::rgba).unwrap_or_default())?;
            }
            Ok(self.client.hues(people, groups)?.of)
        };
        match hues() {
            Ok(hues) => look::know(hues),
            Err(error) => tracing::info!("couldn't give out colours: {error}"),
        }
        look::belongs_to(look::hue_of(&self.client.username()));
    }

    /// Your own picture and name, under the chats.
    fn show_myself(&self) {
        let username = self.client.username();
        let row = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
        row.append(&pictures::avatar(34, &username, self.picture(&self.client.account().user_id).as_ref()));
        let name = one_line();
        name.set_label(&username);
        name.add_css_class("name");
        row.append(&name);
        self.me.set_child(Some(&row));
    }

    fn refresh_list(self: &Rc<Self>) {
        self.count_unread();
        let conversations = match self.client.conversations() {
            Ok(conversations) => conversations,
            Err(error) => return self.toast(&error.to_string()),
        };
        self.give_out_colours(&conversations);
        if self.me.child().is_none() {
            self.show_myself();
        }
        let current = self.current_id();
        let mentioned = self.client.mentioned().unwrap_or_default();
        let mut calls = self.client.ongoing_calls().unwrap_or_default();
        let joined = self.calls.joined();
        let me = self.client.account().user_id;
        let drafts = self.drafts.borrow();
        let wanted: Vec<Listed> = conversations
            .into_iter()
            .map(|conversation| Listed {
                hue: look::hue_of(&conversation.title),
                picture: self.picture_of(&conversation),
                time: clock::brief(conversation.last_activity),
                draft: drafts.get(&conversation.id).and_then(Draft::summary),
                typing: self.client.typing(&conversation.id),
                mentioned: mentioned.contains(&conversation.id),
                call: match (calls.remove(&conversation.id), joined.as_ref() == Some(&conversation.id)) {
                    (call, true) => Some(Call::new(call, true, &me)),
                    (Some(call), _) if conversation.state == ConversationState::Active => {
                        Some(Call::new(Some(call), false, &me))
                    }
                    _ => None,
                },
                conversation,
            })
            .collect();
        drop(drafts);
        if !self.rows.borrow().iter().map(|(shown, _)| shown).eq(wanted.iter()) {
            // A row that's taken out, even for a moment, loses the keyboard.
            let focused = gtk::prelude::GtkWindowExt::focus(&self.window)
                .filter(|focus| focus.is_ancestor(&self.list))
                .and_then(|focus| match focus.downcast::<gtk::ListBoxRow>() {
                    Ok(row) => Some(row),
                    Err(inside) => inside.ancestor(gtk::ListBoxRow::static_type()).and_downcast(),
                })
                .map(|row| row.widget_name());
            let mut before: HashMap<String, (Listed, gtk::ListBoxRow)> =
                self.rows.take().into_iter().map(|row| (row.0.conversation.id.clone(), row)).collect();
            let still: HashSet<&str> = wanted.iter().map(|shown| shown.conversation.id.as_str()).collect();
            before.retain(|id, (_, row)| {
                let stays = still.contains(id.as_str());
                if !stays {
                    self.places.remember();
                    self.list.remove(row);
                }
                stays
            });
            let mut rows = Vec::with_capacity(wanted.len());
            for (at, shown) in (0..).zip(wanted) {
                let row = match before.remove(&shown.conversation.id) {
                    Some((old, row)) => {
                        // Only what's different: with hundreds of chats, all of
                        // them would take a while each time someone types.
                        if old != shown {
                            fill_row(self, &row, &shown);
                        }
                        row
                    }
                    None => conversation_row(self, &shown),
                };
                // A row is never replaced by a new one, and only taken out if it
                // moves: its menu stays open, and a click on it counts.
                if self.list.row_at_index(at).as_ref() != Some(&row) {
                    self.places.remember();
                    if row.parent().is_some() {
                        self.list.remove(&row);
                    }
                    self.list.insert(&row, at);
                }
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
        if let Some(view) = self.current.borrow().as_ref() {
            view.refresh_call();
        }
        if self.at_home.get() {
            self.fill_home();
        }
    }

    /// That conversation, opened if it wasn't.
    pub fn view(self: &Rc<Self>, id: &str) -> Option<Rc<ConversationView>> {
        if self.current_id().as_deref() != Some(id) {
            self.open(id);
        } else if self.showing_call.get() {
            self.show_chat();
        }
        self.split.set_show_content(true);
        self.current.borrow().clone().filter(|view| view.id == id)
    }

    /// It was left, its people were blocked, or it's to be read later.
    pub fn close_if_open(self: &Rc<Self>, id: &str) {
        if self.current_id().as_deref() == Some(id) {
            self.close_conversation();
        }
        self.queue_refresh();
    }

    pub fn open(self: &Rc<Self>, id: &str) {
        // First, so what's written there is kept, also for this same one.
        self.leave_current();
        let view = match ConversationView::new(self, id) {
            Ok(view) => view,
            Err(error) => return self.toast(&error.to_string()),
        };
        let from = self.leaving.take().or_else(|| self.place_in_call_with(id));
        let turn = match from.and_then(|from| view.flight(from)) {
            Some(flight) => Turn::Flies(flight),
            None => Turn::Fades,
        };
        self.at_home.set(false);
        self.show_page(view.page(), view.root(), &view.title(), turn);
        *self.current.borrow_mut() = Some(view.clone());
        self.keep_open(id);
        self.split.set_show_content(true);
        self.read(id);
        self.fetch_media(id);
        view.focus_composer();
        self.queue_refresh();
    }

    /// The open conversation became part of another with the same person, as
    /// both began one at the same moment: go on in that, with what's being
    /// written.
    fn follow_merged(self: &Rc<Self>) {
        let Some(open) = self.current_id() else { return };
        let Ok(now) = self.client.conversation(&open).map(|conversation| conversation.id) else { return };
        if now == open {
            return;
        }
        let page = self.current.borrow().as_ref().map(|view| view.root().clone());
        let writing =
            page.is_some_and(|page| gtk::prelude::RootExt::focus(&self.window).is_some_and(|at| at.is_ancestor(&page)));
        self.leave_current();
        let view = match ConversationView::new(self, &now) {
            Ok(view) => view,
            Err(error) => return self.toast(&error.to_string()),
        };
        if !self.showing_call.get() {
            self.show_page(view.page(), view.root(), &view.title(), Turn::AtOnce);
        }
        *self.current.borrow_mut() = Some(view.clone());
        self.keep_open(&now);
        if self.on_screen(&now) {
            self.read(&now);
        }
        self.fetch_media(&now);
        if writing {
            view.focus_composer();
        }
    }

    /// Open the conversation that was open when Tether quit. Not one with
    /// something new in it: that would be read without anyone choosing to,
    /// and tell whoever wrote it so. A narrow window has the list first.
    fn reopen(self: &Rc<Self>) {
        let Ok(Some(id)) = self.client.kept(OPEN) else { return };
        let read = self.client.conversation(&id).is_ok_and(|conversation| {
            conversation.unread == 0 && !conversation.marked_unread && conversation.state == ConversationState::Active
        });
        let listed = self.rows.borrow().iter().any(|(shown, _)| shown.conversation.id == id);
        if read && listed && (self.window.is_maximized() || self.window.default_width() >= px(640)) {
            self.open(&id);
        }
    }

    /// Remember which conversation is open, for the next time.
    fn keep_open(&self, id: &str) {
        if let Err(error) = self.client.keep(OPEN, id) {
            tracing::info!("couldn't remember the open chat: {error}");
        }
    }

    /// Show the empty page (after leaving a conversation, for example).
    fn close_conversation(self: &Rc<Self>) {
        let view = self.current.borrow_mut().take();
        if let Some(view) = view {
            view.close_details();
        }
        self.show_empty();
        self.keep_open("");
        self.split.set_show_content(false);
        self.queue_refresh();
    }

    /// Where everybody is on the line.
    fn go_home(self: &Rc<Self>) {
        self.close_conversation();
        self.split.set_show_content(true);
    }

    fn show_empty(self: &Rc<Self>) {
        let page = self.home.borrow_mut().get_or_insert_with(|| Home::new(self)).root.clone();
        self.show_page(&page, &page, "Tether", Turn::Fades);
        self.at_home.set(true);
        self.fill_home();
    }

    fn fill_home(self: &Rc<Self>) {
        let rows = self.rows.borrow();
        let conversations: Vec<Conversation> = rows.iter().map(|(shown, _)| shown.conversation.clone()).collect();
        let calls =
            rows.iter().filter_map(|(shown, _)| Some((shown.conversation.id.clone(), shown.call.clone()?))).collect();
        drop(rows);
        if let Some(home) = self.home.borrow().as_ref() {
            home.fill(self, &conversations, &calls);
        }
    }

    /// Do what one of the menu's items does.
    pub fn act(&self, name: &str) {
        self.application.activate_action(name, None);
    }

    /// The same, and they fly there from where they were clicked on.
    pub fn fly_to(self: &Rc<Self>, user_id: &str, from: impl FnOnce(&Pages) -> Option<Whereabouts>) {
        self.leaving.replace(from(&self.pages));
        self.talk_to(user_id);
        self.leaving.take();
    }

    /// The chat with only this person, a new one if there's none.
    pub fn talk_to(self: &Rc<Self>, user_id: &str) {
        let alone = |conversation: &Conversation| {
            conversation.kind != ConversationKind::Group
                && conversation.members.first().is_some_and(|person| person.user_id == user_id)
        };
        let chat = self
            .rows
            .borrow()
            .iter()
            .find(|(shown, _)| alone(&shown.conversation))
            .map(|(shown, _)| shown.conversation.id.clone());
        if let Some(chat) = chat {
            self.view(&chat);
            return;
        }
        if let Some(person) = self.people().into_iter().find(|person| person.user_id == user_id) {
            drop(glib::spawn_future_local(self.clone().start_dm(person.username)));
        }
    }

    /// The call that goes on there.
    pub fn call_in(&self, id: &str) -> Option<Call> {
        let rows = self.rows.borrow();
        rows.iter().find(|(shown, _)| shown.conversation.id == id).and_then(|(shown, _)| shown.call.clone())
    }

    /// Join the call that goes on there, or go back to it.
    pub fn join_or_show(self: &Rc<Self>, id: &str) {
        match self.call_in(id).map(|call| call.to_join) {
            Some(Some(call)) => self.calls.join(id, &call),
            Some(None) => self.show_call(),
            None => {}
        }
    }

    /// The same, and whoever it's with flies there.
    pub fn join_from(self: &Rc<Self>, id: &str, from: impl FnOnce(&Pages) -> Option<Whereabouts>) {
        self.leaving.replace(from(&self.pages));
        self.join_or_show(id);
        self.leaving.take();
    }

    /// Put a conversation (or the empty page) on the content side.
    fn show_page(&self, page: &impl IsA<gtk::Widget>, bars: &adw::ToolbarView, title: &str, turn: Turn) {
        // The call's bar comes along, under the page's own: over it, "Leave"
        // would be in the corner that closes the window.
        let before = self.call_bar.ancestor(adw::ToolbarView::static_type());
        if let Some(before) = before.and_downcast::<adw::ToolbarView>() {
            before.remove(&self.call_bar);
        }
        bars.add_top_bar(&self.call_bar);
        if !self.pages.shows(page) {
            self.leave_viewer();
        }
        self.pages.show_page(page, turn);
        self.content.set_title(title);
        self.showing_call.set(false);
        self.update_call_bar();
    }

    /// A call started or ended. `flight`: somebody gets there from elsewhere in
    /// the window.
    pub fn set_call(self: &Rc<Self>, call: Option<CallPage>, flight: Option<Flight>) {
        if let Some(call) = &call {
            self.call_bar.set_child(Some(&call.window.bar));
            self.call.replace(Some(call.clone()));
            self.go_to_call(flight);
        } else {
            let from = self.place_in_call();
            self.call.take();
            if self.showing_call.get() {
                self.go_to_chat(from);
            } else {
                self.update_call_bar();
            }
        }
        // The list says which chat it's in, and the chat what its button does.
        self.queue_refresh();
        if let Some(view) = self.current.borrow().as_ref() {
            view.reload();
        }
    }

    /// That call is over. There may be another one already.
    pub fn call_over(self: &Rc<Self>, window: &Rc<CallWindow>) {
        if self.call.borrow().as_ref().is_some_and(|call| Rc::ptr_eq(&call.window, window)) {
            self.set_call(None, None);
        }
    }

    /// Show the running call.
    pub fn show_call(&self) {
        self.go_to_call(None);
    }

    fn go_to_call(&self, flight: Option<Flight>) {
        let Some(CallPage { window, title, chat }) = self.call.borrow().clone() else { return };
        // From the top of their chat, if that's what's there.
        let from_chat = || {
            let here = !self.showing_call.get() && !self.at_home.get();
            let view = self.current.borrow().clone().filter(|view| here && view.id == chat)?;
            view.whereabouts(&self.pages)
        };
        let flight = flight.or_else(|| window.flight(self.leaving.take().or_else(from_chat)?, None));
        self.leave_viewer();
        self.pages.show_page(&window.root, flight.map_or(Turn::Fades, Turn::Flies));
        self.content.set_title(&format!("Call · {title}"));
        self.showing_call.set(true);
        self.at_home.set(false);
        self.split.set_show_content(true);
        self.update_call_bar();
    }

    /// Where whoever the call is with is on its page, for when that turns into
    /// this chat, which has to be the one with them.
    fn place_in_call_with(&self, chat: &str) -> Option<Whereabouts> {
        let call = self.call.borrow();
        let call = call.as_ref().filter(|call| self.showing_call.get() && call.chat == chat)?;
        call.window.whereabouts(&self.pages)
    }

    /// The same for the one that's open.
    fn place_in_call(&self) -> Option<Whereabouts> {
        self.place_in_call_with(&self.current_id()?)
    }

    /// Back to the conversation (or the empty page), the call going on.
    pub fn show_chat(self: &Rc<Self>) {
        self.go_to_chat(self.place_in_call());
    }

    fn go_to_chat(self: &Rc<Self>, from: Option<Whereabouts>) {
        let current = self.current.borrow().clone();
        match current {
            Some(view) => {
                let turn = from.and_then(|from| view.flight(from)).map_or(Turn::Fades, Turn::Flies);
                self.show_page(view.page(), view.root(), &view.title(), turn);
                view.focus_composer();
                if self.present() {
                    self.come_back();
                }
            }
            None => self.show_empty(),
        }
    }

    fn update_call_bar(&self) {
        // Toasts come up over the call's buttons, rather than on them.
        if self.showing_call.get() {
            self.toasts.add_css_class("over-call");
        } else {
            self.toasts.remove_css_class("over-call");
        }
        self.call_bar.set_reveal_child(self.call.borrow().is_some() && !self.showing_call.get());
    }

    fn add_actions(self: &Rc<Self>) {
        let app = &self.application;
        let action = |name: &'static str, run: Box<dyn Fn(Rc<Ui>)>| {
            let action = gio::SimpleAction::new(name, None);
            action.connect_activate(clone!(
                #[weak(rename_to = ui)]
                self,
                move |_, _| {
                    // The others lead somewhere else, or are for what's under photos.
                    if !name.starts_with("call-") && !["close-window", "quit"].contains(&name) {
                        ui.leave_viewer();
                    }
                    run(ui)
                }
            ));
            app.add_action(&action);
        };
        action("home", Box::new(|ui| ui.go_home()));
        action("new-dm", Box::new(|ui| people::new_chat(&ui)));
        action("new-group", Box::new(|ui| people::new_group(&ui)));
        action("link-device", Box::new(|ui| drop(glib::spawn_future_local(ui.link_device()))));
        action("account", Box::new(|ui| settings::show(&ui, settings::Page::Account)));
        action("notifications", Box::new(|ui| settings::show(&ui, settings::Page::Notifications)));
        action("sound", Box::new(|ui| settings::show(&ui, settings::Page::Calls)));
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
        action(
            "find",
            Box::new(|ui| {
                let view = ui.current.borrow().clone().filter(|_| !ui.showing_call.get());
                match view {
                    Some(view) => view.open_find(),
                    None => {
                        ui.search.grab_focus();
                    }
                }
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
        let nth = gio::SimpleAction::new("nth-chat", Some(glib::VariantTy::INT32));
        nth.connect_activate(clone!(
            #[weak(rename_to = ui)]
            self,
            move |_, nth| {
                if let Some(nth) = nth.and_then(i32::from_variant) {
                    ui.open_nth(nth as usize - 1);
                }
            }
        ));
        app.add_action(&nth);
        let quiet = gio::SimpleAction::new("quiet", Some(glib::VariantTy::INT64));
        quiet.connect_activate(clone!(
            #[weak(rename_to = ui)]
            self,
            move |_, minutes| {
                if let Some(minutes) = minutes.and_then(i64::from_variant) {
                    ui.set_quiet(minutes);
                }
            }
        ));
        app.add_action(&quiet);
        for key in 1..=9 {
            app.set_accels_for_action(&format!("app.nth-chat({key})"), &[&format!("<Primary>{key}")]);
        }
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
            ("app.search", &["<Primary>k", "<Primary><Shift>f"]),
            ("app.find", &["<Primary>f"]),
            ("app.next-chat", &["<Alt>Down", "<Primary>Tab"]),
            ("app.previous-chat", &["<Alt>Up", "<Primary><Shift>Tab"]),
            ("app.account", &["<Primary>comma"]),
            ("app.shortcuts", &["<Primary>question", "<Primary>slash"]),
            ("app.close-window", &["<Primary>w"]),
        ] {
            app.set_accels_for_action(action, keys);
        }
    }

    /// Open the chat with someone, starting it if there isn't one yet.
    pub async fn start_dm(self: Rc<Self>, username: String) {
        match self.dm_with(&username).await {
            Ok(id) => self.open(&id),
            Err(error) => self.toast(&error.to_string()),
        }
    }

    /// The chat with someone, started if there isn't one yet.
    pub async fn dm_with(&self, username: &str) -> tether_core::Result<String> {
        let username = username.trim_start_matches('@').to_lowercase();
        let client = self.client.clone();
        rt::run(async move { client.start_dm(&username).await }).await
    }

    async fn link_device(self: Rc<Self>) {
        let Some(code) = dialogs::ask_link_code(&self.window, &self.client).await else { return };
        let client = self.client.clone();
        match rt::run(async move { client.approve_link(&code).await }).await {
            Ok(()) => self.toast("Linked. The new device finishes setting up on its own."),
            Err(error) => self.toast(&error.to_string()),
        }
    }

    /// Someone's profile picture (yours too), once this device has it.
    pub fn picture(&self, user_id: &str) -> Option<gdk::Texture> {
        self.pictures.get(&self.client, user_id)
    }

    /// Delete the account from the server, then start over.
    pub async fn delete_account(&self, username: String) -> anyhow::Result<()> {
        let client = self.client.clone();
        rt::run(async move { client.delete_account(&username).await }).await?;
        self.erase()
    }

    /// Take this computer out of the account, then start over.
    pub async fn sign_out(&self) -> anyhow::Result<()> {
        let client = self.client.clone();
        rt::run(async move { client.sign_out().await }).await?;
        self.erase()
    }

    /// Start over without what's on this computer: it goes once nothing uses
    /// it any more.
    fn erase(&self) -> anyhow::Result<()> {
        let profile = std::env::var("TETHER_PROFILE").ok().filter(|profile| !profile.is_empty());
        std::fs::write(keystore::data_dir(profile.as_deref()).join(DELETED), "")?;
        crate::start_over(&[]);
        self.application.quit();
        Ok(())
    }

    /// This computer was removed from the account: say so in place of the
    /// chats, which whoever has it now shouldn't get to read.
    fn show_signed_out(self: &Rc<Self>) {
        if self.signed_out.replace(true) {
            return;
        }
        self.calls.hang_up(None);
        self.notifications.close_all();
        while let Some(dialog) = self.window.visible_dialog() {
            dialog.force_close();
        }
        self.leave_viewer();
        for name in self.application.list_actions() {
            let action = self.application.lookup_action(&name).and_downcast::<gio::SimpleAction>();
            if let Some(action) = action.filter(|_| !["quit", "close-window", "about"].contains(&name.as_str())) {
                action.set_enabled(false);
            }
        }
        let erase = gtk::Button::builder()
            .label("Erase and Start Over…")
            .halign(gtk::Align::Center)
            .css_classes(["pill", "suggested-action"])
            .build();
        let page = adw::StatusPage::builder()
            .icon_name("system-log-out-symbolic")
            .title("Signed Out")
            .description(format!(
                "This computer isn't part of {}'s account any more: it was removed on another device, or the account \
                 was restored somewhere else or deleted. Messages and calls don't come in here.",
                self.client.username()
            ))
            .child(&erase)
            .build();
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&page));
        self.window.set_content(Some(&toolbar));
        erase.grab_focus();
        erase.connect_clicked(clone!(
            #[weak(rename_to = ui)]
            self,
            move |_| {
                glib::spawn_future_local(async move {
                    if confirm_erasing(&ui.window).await
                        && let Err(error) = ui.erase()
                    {
                        show_error(&ui.window, "Couldn't Erase Your Old Account", &error.to_string());
                    }
                });
            }
        ));
    }
}

/// Someone who was found, to start a chat with.
fn other_row(person: &Person, picture: Option<&gdk::Texture>) -> gtk::ListBoxRow {
    let name = one_line();
    name.set_label(&person.username);
    name.add_css_class("chat-title");
    let line = gtk::Box::builder().spacing(px(12)).css_classes(["lies"]).build();
    line.append(&pictures::avatar(32, &person.username, picture));
    line.append(&name);
    gtk::ListBoxRow::builder()
        .child(&line)
        .name(&person.username)
        .tooltip_text(format!("Message {}", person.username))
        .css_classes(["chat-row"])
        .build()
}

/// A message that was found: where, when, and the words around.
fn hit_row(hit: &Hit, conversation: &Conversation, picture: Option<&gdk::Texture>) -> gtk::ListBoxRow {
    let title = one_line();
    title.set_label(&conversation.title);
    title.add_css_class("chat-title");
    let when = gtk::Label::builder().label(clock::brief(hit.message.sent_at)).css_classes(["chat-time"]).build();
    let top = gtk::Box::new(gtk::Orientation::Horizontal, px(8));
    top.append(&title);
    top.append(&when);
    let words = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .lines(2)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .css_classes(["chat-preview"])
        .build();
    let mut markup = String::new();
    if hit.message.outgoing {
        markup += "You: ";
    } else if conversation.kind == ConversationKind::Group {
        markup += &format!("{}: ", glib::markup_escape_text(&hit.message.sender_username));
    }
    for piece in &hit.snippet {
        let text = glib::markup_escape_text(&piece.text);
        markup += &if piece.hit { format!("<b>{text}</b>") } else { text.to_string() };
    }
    words.set_markup(&markup);
    let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(px(3)).hexpand(true).build();
    text.append(&top);
    text.append(&words);
    let line = gtk::Box::builder().spacing(px(12)).css_classes(["lies"]).build();
    let face = pictures::avatar(32, &conversation.title, picture);
    face.set_valign(gtk::Align::Start);
    line.append(&face);
    line.append(&text);
    let row = gtk::ListBoxRow::builder().child(&line).build();
    row.add_css_class("chat-row");
    row
}

/// `chats` with `moved` right above `to`, or below it.
fn moved_to(mut chats: Vec<String>, moved: &str, to: &str, below: bool) -> Vec<String> {
    let Some(from) = chats.iter().position(|id| id == moved) else { return chats };
    let chat = chats.remove(from);
    let at = chats.iter().position(|id| id == to).map_or(from, |at| at + usize::from(below));
    chats.insert(at, chat);
    chats
}

/// Pinned chats are dragged into the order someone wants them in.
fn make_movable(ui: &Rc<Ui>, row: &gtk::ListBoxRow) {
    const LINES: [&str; 2] = ["drop-above", "drop-below"];
    let pinned = |ui: &Ui, row: &gtk::Widget| ui.pinned().iter().any(|id| *id == row.widget_name());
    let drag = gtk::DragSource::builder().actions(gdk::DragAction::MOVE).build();
    drag.connect_prepare(clone!(
        #[weak]
        ui,
        #[upgrade_or]
        None,
        move |drag, x, y| {
            let row = drag.widget().filter(|row| pinned(&ui, row))?;
            // A finger scrolls the list.
            if drag.current_event_device().is_some_and(|device| device.source() == gdk::InputSource::Touchscreen) {
                return None;
            }
            row.add_css_class("dragged");
            drag.set_icon(Some(&gtk::WidgetPaintable::new(Some(&row))), x as i32, y as i32);
            // Of a kind that nothing else here takes.
            let chat = glib::BoxedAnyObject::new(row.widget_name().to_string());
            Some(gdk::ContentProvider::for_value(&chat.to_value()))
        }
    ));
    drag.connect_drag_end(|drag, _, _| {
        if let Some(row) = drag.widget() {
            row.remove_css_class("dragged");
        }
    });
    row.add_controller(drag);
    let drop = gtk::DropTarget::new(glib::BoxedAnyObject::static_type(), gdk::DragAction::MOVE);
    let below = |target: &gtk::DropTarget, y: f64| target.widget().is_some_and(|row| y > f64::from(row.height()) / 2.0);
    let unmark = |target: &gtk::DropTarget| {
        if let Some(row) = target.widget() {
            LINES.iter().for_each(|line| row.remove_css_class(line));
        }
    };
    drop.connect_motion(clone!(
        #[weak]
        ui,
        #[upgrade_or]
        gdk::DragAction::empty(),
        move |target, _, y| {
            unmark(target);
            let Some(row) = target.widget().filter(|row| pinned(&ui, row)) else { return gdk::DragAction::empty() };
            row.add_css_class(LINES[usize::from(below(target, y))]);
            gdk::DragAction::MOVE
        }
    ));
    drop.connect_leave(unmark);
    drop.connect_drop(clone!(
        #[weak]
        ui,
        #[upgrade_or]
        false,
        move |target, chat, _, y| {
            unmark(target);
            let Some(row) = target.widget().filter(|row| pinned(&ui, row)) else { return false };
            let Ok(chat) = chat.get::<glib::BoxedAnyObject>() else { return false };
            let Ok(moved) = chat.try_borrow::<String>() else { return false };
            ui.move_pinned(&moved, &row.widget_name(), below(target, y));
            true
        }
    ));
    row.add_controller(drop);
}

fn one_line() -> gtk::Label {
    gtk::Label::builder()
        .xalign(0.0)
        .hexpand(true)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .single_line_mode(true)
        .build()
}

fn conversation_row(ui: &Rc<Ui>, shown: &Listed) -> gtk::ListBoxRow {
    let row: gtk::ListBoxRow = look::PlacedRow::default().upcast();
    row.set_widget_name(&shown.conversation.id);
    row.add_css_class("chat-row");
    fill_row(ui, &row, shown);
    make_movable(ui, &row);
    open_for_drops(ui, &row);
    dialogs::add_context_menu(
        row.upcast_ref(),
        clone!(
            #[weak]
            ui,
            #[weak]
            row,
            #[upgrade_or]
            None,
            move |popover| {
                let id = row.widget_name();
                let conversation = ui.client.conversation(&id).ok()?;
                popover.insert_action_group("conv", Some(&actions::group(&ui, &id)));
                let pinned = ui.pinned();
                let at = pinned.iter().position(|pinned| *pinned == id);
                let from = actions::From::List {
                    up: at.is_some_and(|at| at > 0),
                    down: at.is_some_and(|at| at + 1 < pinned.len()),
                };
                Some(actions::menu(&conversation, from))
            }
        ),
    );
    row
}

/// Files held over a chat for a moment open it, to drop them there.
fn open_for_drops(ui: &Rc<Ui>, row: &gtk::ListBoxRow) {
    const MOMENT: Duration = Duration::from_millis(600);
    let over = gtk::DropControllerMotion::new();
    over.connect_enter(clone!(
        #[weak]
        ui,
        move |over, _, _| {
            // Not for a chat that's being moved.
            let files = over.drop().is_some_and(|drop| drop.formats().contains_type(gdk::FileList::static_type()));
            if !files {
                return;
            }
            let over = over.downgrade();
            glib::timeout_add_local_once(MOMENT, move || {
                let Some(over) = over.upgrade().filter(|over| over.contains_pointer()) else { return };
                if let Some(row) = over.widget() {
                    ui.view(&row.widget_name());
                }
            });
        }
    ));
    row.add_controller(over);
}

/// The core's words about a message, and the sign for the emoji they begin
/// with: the system's own can be loud (Windows' telephone is pink).
pub fn sign_of(text: &str) -> (Option<&'static str>, &str) {
    let Some((emoji, words)) = text.split_once(' ') else { return (None, text) };
    let sign = match emoji {
        "📞" | "📹" if words.starts_with("Missed") => "call-missed-symbolic",
        "📞" => "call-start-symbolic",
        "📹" | "🎥" => "camera-web-symbolic",
        "🎤" => "audio-input-microphone-symbolic",
        "📷" => "camera-photo-symbolic",
        "🎞️" => "image-x-generic-symbolic",
        "🎵" => "audio-x-generic-symbolic",
        "📎" => "text-x-generic-symbolic",
        _ => return (None, text),
    };
    (Some(sign), words)
}

/// What a chat's row says.
fn fill_row(ui: &Rc<Ui>, row: &gtk::ListBoxRow, shown: &Listed) {
    let Listed { conversation, hue, picture, time, draft, typing, mentioned, call } = shown;
    look::wear(row, *hue);
    let to_join = call.as_ref().and_then(|call| call.to_join.as_ref());
    // That there's a call is said already.
    let unread = conversation.unread.saturating_sub(call.as_ref().is_some_and(|call| call.unread).into());
    let title = one_line();
    title.set_label(&conversation.title);
    title.add_css_class("chat-title");
    let top = gtk::Box::new(gtk::Orientation::Horizontal, px(8));
    top.append(&title);
    if call.is_none() {
        top.append(&gtk::Label::builder().label(time).css_classes(["chat-time"]).build());
    }

    let subtitle = one_line();
    subtitle.add_css_class("chat-preview");
    let (sign, last) = sign_of(conversation.last_message.as_deref().unwrap_or(""));
    let mut signed = None;
    // What's said of it, in red.
    let before = gtk::Label::builder().css_classes(["chat-before"]).visible(false).build();
    let say = |what: &str, text: &str| {
        before.set_label(what);
        before.set_visible(true);
        subtitle.add_css_class("draft");
        subtitle.set_label(text);
    };
    match (conversation.state, draft) {
        (ConversationState::Request, _) => {
            let group = conversation.kind == ConversationKind::Group;
            subtitle.set_label(if group { "You were added" } else { "Wants to message you" });
            subtitle.add_css_class("accent");
        }
        (ConversationState::Left, _) => subtitle.set_label("You're no longer in it"),
        _ if !typing.is_empty() => {
            subtitle.set_label(&match typing.as_slice() {
                _ if conversation.kind != ConversationKind::Group => "typing…".to_owned(),
                [one] => format!("{one} is typing…"),
                several => format!("{} are typing…", several.join(", ")),
            });
            subtitle.add_css_class("accent");
        }
        _ if let Some(call) = call => {
            signed = call.to_join.is_none().then_some("call-start-symbolic");
            subtitle.set_label(&call.says);
            subtitle.add_css_class("call");
        }
        (_, Some(draft)) => say("Draft:", if draft.is_empty() { "Attachment" } else { draft }),
        _ if conversation.last_unsent => {
            signed = sign;
            say("Not sent:", last);
        }
        _ => {
            signed = sign;
            subtitle.set_label(&match &conversation.last_sender {
                Some(sender) if !last.is_empty() => format!("{sender}: {last}"),
                _ if last.is_empty() => "No messages yet".to_owned(),
                _ => last.to_owned(),
            });
        }
    }
    let bottom = gtk::Box::new(gtk::Orientation::Horizontal, px(8));
    let preview = gtk::Box::new(gtk::Orientation::Horizontal, px(4));
    preview.append(&before);
    if let Some(sign) = signed {
        let sign = gtk::Image::builder().icon_name(sign).pixel_size(px(15)).css_classes(["chat-preview"]).build();
        if call.is_some() {
            sign.add_css_class("call");
        }
        preview.append(&sign);
    }
    preview.append(&subtitle);
    bottom.append(&preview);
    let mark = |icon: &str, says: &str| {
        let mark = gtk::Image::builder().icon_name(icon).tooltip_text(says).pixel_size(px(15)).build();
        mark.add_css_class("chat-time");
        bottom.append(&mark);
    };
    if conversation.pinned {
        mark("view-pin-symbolic", "Pinned");
    }
    if conversation.muted {
        mark("notifications-disabled-symbolic", "Muted");
    }
    if *mentioned {
        let badge = gtk::Label::builder()
            .label("@")
            .tooltip_text("Someone Mentioned You")
            .valign(gtk::Align::Center)
            .css_classes(["unread-badge"])
            .build();
        bottom.append(&badge);
    }
    if unread > 0 {
        let count = if unread > 99 { "99+".into() } else { unread.to_string() };
        let badge = gtk::Label::new(Some(&count));
        badge.add_css_class("unread-badge");
        if conversation.muted {
            badge.add_css_class("quiet");
        }
        badge.set_valign(gtk::Align::Center);
        bottom.append(&badge);
    } else if conversation.marked_unread {
        let dot = gtk::Box::builder().valign(gtk::Align::Center).tooltip_text("Marked as Unread").build();
        dot.add_css_class("unread-dot");
        if conversation.muted {
            dot.add_css_class("quiet");
        }
        bottom.append(&dot);
    }
    let text = gtk::Box::new(gtk::Orientation::Vertical, px(2));
    text.set_hexpand(true);
    text.set_valign(gtk::Align::Center);
    text.append(&top);
    text.append(&bottom);
    // Some texts are far higher than a line, with accents over accents.
    let row_box = gtk::Box::builder().spacing(px(11)).overflow(gtk::Overflow::Hidden).css_classes(["lies"]).build();
    // Whoever is in a call is on the line.
    let face: gtk::Widget = if call.is_some() {
        pictures::tied(28, &conversation.title, picture.as_ref()).upcast()
    } else {
        pictures::avatar(38, &conversation.title, picture.as_ref()).upcast()
    };
    face.set_valign(gtk::Align::Center);
    row_box.append(&face);
    row_box.append(&text);
    if let Some(call) = to_join {
        let join = gtk::Button::builder()
            .label("Join")
            .tooltip_text("Join the Call")
            .valign(gtk::Align::Center)
            .css_classes(["join"])
            .build();
        let (id, call) = (conversation.id.clone(), call.clone());
        join.connect_clicked(clone!(
            #[weak]
            ui,
            move |_| ui.calls.join(&id, &call)
        ));
        row_box.append(&join);
    }
    match row.child().and_downcast::<look::Melts>() {
        Some(melts) => melts.show(&row_box),
        None => row.set_child(Some(&look::Melts::new(&row_box))),
    }
    for (class, is) in [("unread", unread > 0 || conversation.marked_unread), ("live", call.is_some())] {
        if is {
            row.add_css_class(class);
        } else {
            row.remove_css_class(class);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_shows_our_own_signs() {
        assert_eq!(sign_of("📞 Missed call"), (Some("call-missed-symbolic"), "Missed call"));
        assert_eq!(sign_of("📹 Video call · 0:12"), (Some("camera-web-symbolic"), "Video call · 0:12"));
        assert_eq!(sign_of("🎞️ GIF"), (Some("image-x-generic-symbolic"), "GIF"));
        assert_eq!(sign_of("📎 packing list.pdf"), (Some("text-x-generic-symbolic"), "packing list.pdf"));
        for text in ["", "📞", "see you at eight", "🎉 finally"] {
            assert_eq!(sign_of(text), (None, text));
        }
    }

    #[test]
    fn a_dragged_chat_goes_where_its_dropped() {
        let after = |moved: &str, to: &str, below: bool| {
            moved_to(["a", "b", "c", "d"].map(str::to_owned).to_vec(), moved, to, below).concat()
        };
        assert_eq!(after("a", "c", false), "bacd");
        assert_eq!(after("a", "c", true), "bcad");
        assert_eq!(after("d", "a", false), "dabc");
        assert_eq!(after("d", "a", true), "adbc");
        assert_eq!(after("b", "b", true), "abcd");
        assert_eq!(after("x", "b", true), "abcd");
    }
}
