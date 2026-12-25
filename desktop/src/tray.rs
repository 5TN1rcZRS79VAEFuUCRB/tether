//! Tether's icon in the system tray, so it can keep running with its window
//! closed: click it to open Tether again, or use its menu to quit.
//!
//! Linux: a StatusNotifierItem over D-Bus (the tray of KDE, most Wayland
//! bars, and GNOME with the AppIndicator extension). Windows: an icon in the
//! notification area.

/// What the tray asks the app to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    Show,
    /// Do Not Disturb for an hour, or off again.
    Quiet,
    Quit,
}

#[cfg(target_os = "linux")]
pub use linux::Tray;
#[cfg(windows)]
pub use windows::Tray;

#[cfg(not(any(target_os = "linux", windows)))]
pub struct Tray;

#[cfg(not(any(target_os = "linux", windows)))]
impl Tray {
    pub fn set_unread(&self, _unread: u32) {}
    pub fn set_quiet(&self, _quiet: bool) {}
}

/// The menu's entry about Do Not Disturb.
fn quiet_label(quiet: bool) -> &'static str {
    if quiet { "Turn Off Do Not Disturb" } else { "Do Not Disturb for 1 Hour" }
}

/// "Tether", and how much is waiting there.
pub fn said(unread: u32) -> String {
    match unread {
        0 => "Tether".to_owned(),
        1 => "Tether: 1 unread message".to_owned(),
        _ => format!("Tether: {unread} unread messages"),
    }
}

/// Show the icon. Linux talks D-Bus from the background runtime; Windows'
/// icon belongs to the GTK thread, whose main loop delivers its messages.
pub async fn start(requests: async_channel::Sender<Request>) -> anyhow::Result<Tray> {
    #[cfg(target_os = "linux")]
    return crate::rt::run(Tray::start(requests)).await;
    #[cfg(windows)]
    return Tray::start(requests).await;
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = requests;
        anyhow::bail!("no tray on this system")
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::HashMap;

    use gtk::{gdk, prelude::*};
    use zbus::{
        OwnedObjectPath, OwnedVariant as OwnedValue, Variant as Value, connection, object_server::SignalEmitter,
    };

    use super::Request;
    use crate::APP_ID;

    const WATCHER: &str = "org.kde.StatusNotifierWatcher";
    const ITEM_PATH: &str = "/StatusNotifierItem";
    const MENU_PATH: &str = "/MenuBar";

    /// The menu's entries, by dbusmenu id (0 is the menu itself).
    const OPEN: i32 = 1;
    const QUIT: i32 = 3;
    const QUIET: i32 = 4;
    /// In their order; the others are lines between them.
    const ENTRIES: [i32; 5] = [OPEN, 2, QUIET, 5, QUIT];

    /// Keeps the icon on its D-Bus connection for as long as it's held.
    pub struct Tray {
        connection: zbus::Connection,
    }

    impl Tray {
        /// Put the icon in the tray. Fails when there's no session bus; a
        /// tray that shows up later (or restarts) gets the icon then.
        pub async fn start(requests: async_channel::Sender<Request>) -> anyhow::Result<Self> {
            let name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
            let connection = connection::Builder::session()
                .name(name.as_str())
                .serve_at(ITEM_PATH, Item { requests: requests.clone(), unread: 0, marked: Vec::new() })
                .serve_at(MENU_PATH, Menu { requests, quiet: false, revision: 1 })
                .build()
                .await?;
            register(&connection, &name).await;
            // Register again whenever the tray itself (re)starts.
            let (watching, name) = (connection.clone(), name.clone());
            tokio::spawn(async move {
                use futures_util::StreamExt;
                let Ok(bus) = zbus::fdo::DBusProxy::new(&watching).await else { return };
                let Ok(mut changes) = bus.receive_name_owner_changed().await else { return };
                while let Some(change) = changes.next().await {
                    let Ok(args) = change.args() else { continue };
                    if args.name().as_str() == WATCHER && args.new_owner().is_some() {
                        register(&watching, &name).await;
                    }
                }
            });
            Ok(Self { connection })
        }

        /// Put a dot on the icon while there's something unread.
        pub fn set_unread(&self, unread: u32) {
            let marked =
                if unread > 0 { SIZES.iter().filter_map(|side| marked_icon(*side)).collect() } else { Vec::new() };
            let connection = self.connection.clone();
            crate::rt::runtime().spawn(async move {
                let Ok(item) = connection.object_server().interface::<_, Item>(ITEM_PATH).await else { return };
                {
                    let mut item = item.get_mut().await;
                    item.unread = unread;
                    item.marked = marked;
                }
                let emitter = item.signal_emitter();
                let _ = Item::new_icon(emitter).await;
                let _ = Item::new_tool_tip(emitter).await;
            });
        }
    }

    impl Tray {
        /// Do Not Disturb went on or off: the menu says the other.
        pub fn set_quiet(&self, quiet: bool) {
            let connection = self.connection.clone();
            crate::rt::runtime().spawn(async move {
                let Ok(menu) = connection.object_server().interface::<_, Menu>(MENU_PATH).await else { return };
                let revision = {
                    let mut menu = menu.get_mut().await;
                    if menu.quiet == quiet {
                        return;
                    }
                    menu.quiet = quiet;
                    menu.revision += 1;
                    menu.revision
                };
                let _ = Menu::layout_updated(menu.signal_emitter(), revision, 0).await;
            });
        }
    }

    async fn register(connection: &zbus::Connection, name: &str) {
        let result = connection
            .call_method(Some(WATCHER), "/StatusNotifierWatcher", Some(WATCHER), "RegisterStatusNotifierItem", &(name,))
            .await;
        if let Err(error) = result {
            tracing::info!("no tray to show the icon in (yet): {error}");
        }
    }

    struct Item {
        requests: async_channel::Sender<Request>,
        unread: u32,
        /// The icon with a dot on it, in a few sizes.
        marked: Vec<Pixmap>,
    }

    /// Width, height, and pixels: transparency, red, green, blue.
    type Pixmap = (i32, i32, Vec<u8>);

    /// Icon name, icon pictures, title, description.
    type ToolTip = (String, Vec<Pixmap>, String, String);

    /// What trays use on ordinary and sharper screens.
    const SIZES: [i32; 4] = [22, 32, 48, 64];

    fn marked_icon(side: i32) -> Option<Pixmap> {
        let texture = crate::pictures::app_icon(side, true)?;
        let mut downloader = gdk::TextureDownloader::new(&texture);
        downloader.set_format(gdk::MemoryFormat::A8r8g8b8);
        let (pixels, stride) = downloader.download_bytes();
        let (width, height) = (texture.width(), texture.height());
        let lines = pixels.chunks(stride).take(height as usize);
        Some((width, height, lines.flat_map(|line| &line[..width as usize * 4]).copied().collect()))
    }

    #[zbus::interface(name = "org.kde.StatusNotifierItem")]
    impl Item {
        #[zbus(property)]
        fn category(&self) -> &str {
            "Communications"
        }
        #[zbus(property)]
        fn id(&self) -> &str {
            "tether"
        }
        #[zbus(property)]
        fn title(&self) -> &str {
            "Tether"
        }
        #[zbus(property)]
        fn status(&self) -> &str {
            "Active"
        }
        /// Trays prefer this one: it's empty while the pictures count.
        #[zbus(property)]
        fn icon_name(&self) -> &str {
            if self.marked.is_empty() { APP_ID } else { "" }
        }
        #[zbus(property)]
        fn icon_pixmap(&self) -> Vec<Pixmap> {
            self.marked.clone()
        }
        #[zbus(property)]
        fn tool_tip(&self) -> ToolTip {
            (APP_ID.to_owned(), Vec::new(), super::said(self.unread), String::new())
        }
        #[zbus(signal)]
        async fn new_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
        #[zbus(signal)]
        async fn new_tool_tip(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
        /// Clicking opens Tether; the menu comes from right-clicking.
        #[zbus(property)]
        fn item_is_menu(&self) -> bool {
            false
        }
        #[zbus(property)]
        fn menu(&self) -> OwnedObjectPath {
            OwnedObjectPath::try_from(MENU_PATH).expect("a valid path")
        }

        async fn activate(&self, _x: i32, _y: i32) {
            let _ = self.requests.send(Request::Show).await;
        }
        async fn secondary_activate(&self, _x: i32, _y: i32) {
            let _ = self.requests.send(Request::Show).await;
        }
        /// Trays that don't read the menu themselves ask for it like this.
        async fn context_menu(&self, _x: i32, _y: i32) {
            let _ = self.requests.send(Request::Show).await;
        }
        fn scroll(&self, _delta: i32, _orientation: &str) {}
    }

    /// The right-click menu, in the dbusmenu format trays read.
    struct Menu {
        requests: async_channel::Sender<Request>,
        /// Do Not Disturb is on.
        quiet: bool,
        /// Counts how often it changed.
        revision: u32,
    }

    type Layout = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);

    fn value(value: Value<'_>) -> OwnedValue {
        OwnedValue::try_from(value).expect("no file descriptors in menu values")
    }

    fn properties(id: i32, quiet: bool) -> HashMap<String, OwnedValue> {
        let (name, said) = match id {
            0 => ("children-display", "submenu"),
            OPEN => ("label", "Open Tether"),
            QUIET => ("label", super::quiet_label(quiet)),
            QUIT => ("label", "Quit Tether"),
            _ => ("type", "separator"),
        };
        HashMap::from([(name.to_owned(), value(Value::from(said)))])
    }

    fn layout(quiet: bool) -> Layout {
        let children = ENTRIES
            .into_iter()
            .map(|id| {
                let properties: HashMap<String, Value<'_>> =
                    properties(id, quiet).into_iter().map(|(key, value)| (key, Value::from(value))).collect();
                value(Value::from((id, properties, Vec::<Value<'_>>::new())))
            })
            .collect();
        (0, properties(0, quiet), children)
    }

    #[zbus::interface(name = "com.canonical.dbusmenu")]
    impl Menu {
        #[zbus(property)]
        fn version(&self) -> u32 {
            3
        }
        #[zbus(property)]
        fn text_direction(&self) -> &str {
            "ltr"
        }
        #[zbus(property)]
        fn status(&self) -> &str {
            "normal"
        }
        #[zbus(property)]
        fn icon_theme_path(&self) -> Vec<String> {
            Vec::new()
        }

        fn get_layout(&self, parent: i32, _depth: i32, _names: Vec<String>) -> (u32, Layout) {
            let layout =
                if parent == 0 { layout(self.quiet) } else { (parent, properties(parent, self.quiet), Vec::new()) };
            (self.revision, layout)
        }
        fn get_group_properties(&self, ids: Vec<i32>, _names: Vec<String>) -> Vec<(i32, HashMap<String, OwnedValue>)> {
            let ids = if ids.is_empty() { [0].into_iter().chain(ENTRIES).collect() } else { ids };
            ids.into_iter().map(|id| (id, properties(id, self.quiet))).collect()
        }
        fn get_property(&self, id: i32, name: String) -> zbus::fdo::Result<OwnedValue> {
            properties(id, self.quiet).remove(&name).ok_or_else(|| zbus::fdo::Error::InvalidArgs(name))
        }
        #[zbus(signal)]
        async fn layout_updated(emitter: &SignalEmitter<'_>, revision: u32, parent: i32) -> zbus::Result<()>;
        async fn event(&self, id: i32, event: String, _data: OwnedValue, _timestamp: u32) {
            self.clicked(id, &event).await;
        }
        async fn event_group(&self, events: Vec<(i32, String, OwnedValue, u32)>) -> Vec<i32> {
            for (id, event, _, _) in events {
                self.clicked(id, &event).await;
            }
            Vec::new()
        }
        fn about_to_show(&self, _id: i32) -> bool {
            false
        }
        fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
            (Vec::new(), Vec::new())
        }
    }

    impl Menu {
        async fn clicked(&self, id: i32, event: &str) {
            if event != "clicked" {
                return;
            }
            let request = match id {
                OPEN => Request::Show,
                QUIET => Request::Quiet,
                QUIT => Request::Quit,
                _ => return,
            };
            let _ = self.requests.send(request).await;
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::{cell::RefCell, mem::size_of, time::Duration};

    use gtk::glib;
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{
                NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
                GetCursorPos, GetSystemMetrics, LoadIconW, MF_SEPARATOR, MF_STRING, RegisterClassW,
                RegisterWindowMessageW, SM_CXSMICON, SetForegroundWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON,
                TrackPopupMenu, WM_APP, WM_CLOSE, WM_ENDSESSION, WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW,
                WS_EX_TOOLWINDOW, WS_POPUP,
            },
        },
    };

    use super::Request;
    use crate::{pictures, taskbar::Icon};

    const CALLBACK: u32 = WM_APP + 1;
    const OPEN: usize = 1;
    const QUIT: usize = 2;
    const QUIET: usize = 3;

    thread_local! {
        static REQUESTS: RefCell<Option<async_channel::Sender<Request>>> = const { RefCell::new(None) };
        static TASKBAR_CREATED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
        /// Do Not Disturb is on.
        static IS_QUIET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// How many are unread, and the icon with a dot on it for when any are.
        static UNREAD: RefCell<(u32, Option<Icon>)> = const { RefCell::new((0, None)) };
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    /// The icon, owned by a hidden window on the GTK thread (GTK's main
    /// loop delivers its messages). An ordinary one: those only for messages
    /// (HWND_MESSAGE) aren't told that Explorer restarted.
    pub struct Tray {
        window: HWND,
    }

    impl Tray {
        pub async fn start(requests: async_channel::Sender<Request>) -> anyhow::Result<Self> {
            REQUESTS.with(|slot| *slot.borrow_mut() = Some(requests));
            let window = unsafe {
                let instance = GetModuleHandleW(std::ptr::null());
                let class = wide("TetherTray");
                let mut description: WNDCLASSW = std::mem::zeroed();
                description.lpfnWndProc = Some(window_proc);
                description.hInstance = instance;
                description.lpszClassName = class.as_ptr();
                RegisterClassW(&description);
                let window = CreateWindowExW(
                    WS_EX_TOOLWINDOW,
                    class.as_ptr(),
                    class.as_ptr(),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    instance,
                    std::ptr::null(),
                );
                if window.is_null() {
                    anyhow::bail!("couldn't make the tray's window");
                }
                // Explorer restarting forgets every icon; it says so with this.
                TASKBAR_CREATED.with(|id| id.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr())));
                window
            };
            let tray = Self { window };
            // Started with Windows, Tether can be there before the taskbar is.
            for _ in 0..60 {
                if show_icon(window, NIM_ADD) || show_icon(window, NIM_MODIFY) {
                    return Ok(tray);
                }
                glib::timeout_future(Duration::from_secs(1)).await;
            }
            anyhow::bail!("couldn't add the tray icon")
        }

        /// Put a dot on the icon while there's something unread.
        pub fn set_unread(&self, unread: u32) {
            let marked = (unread > 0).then(|| {
                let side = unsafe { GetSystemMetrics(SM_CXSMICON) };
                pictures::app_icon(side.max(16), true).and_then(|icon| Icon::new(&icon))
            });
            // The one before goes once this one is there.
            let _before = UNREAD.with(|slot| slot.replace((unread, marked.flatten())));
            show_icon(self.window, NIM_MODIFY);
        }

        /// Do Not Disturb went on or off: the menu says the other.
        pub fn set_quiet(&self, quiet: bool) {
            IS_QUIET.with(|slot| slot.set(quiet));
        }
    }

    impl Drop for Tray {
        fn drop(&mut self) {
            unsafe {
                let data = icon_data(self.window);
                Shell_NotifyIconW(NIM_DELETE, &data);
                DestroyWindow(self.window);
            }
        }
    }

    unsafe fn icon_data(window: HWND) -> NOTIFYICONDATAW {
        let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = window;
        data.uID = 1;
        data
    }

    /// `how`: a new one, or a change to the one that's there.
    fn show_icon(window: HWND, how: u32) -> bool {
        unsafe {
            let mut data = icon_data(window);
            data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            data.uCallbackMessage = CALLBACK;
            UNREAD.with(|slot| {
                let (unread, marked) = &*slot.borrow();
                data.hIcon = match marked {
                    Some(icon) => icon.handle(),
                    // The exe's own icon (resource 1, from build.rs).
                    None => LoadIconW(GetModuleHandleW(std::ptr::null()), 1 as _),
                };
                for (slot, unit) in data.szTip.iter_mut().zip(wide(&super::said(*unread))) {
                    *slot = unit;
                }
                Shell_NotifyIconW(how, &data) != 0
            })
        }
    }

    fn request(request: Request) {
        REQUESTS.with(|slot| {
            if let Some(requests) = slot.borrow().as_ref() {
                let _ = requests.try_send(request);
            }
        });
    }

    unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if message == CALLBACK {
            match lparam as u32 {
                WM_LBUTTONUP => request(Request::Show),
                WM_RBUTTONUP => unsafe { show_menu(window) },
                _ => {}
            }
            return 0;
        }
        if message != 0 && message == TASKBAR_CREATED.with(|id| id.get()) {
            show_icon(window, NIM_ADD);
            return 0;
        }
        // An installer or Windows itself asks Tether to end: closing the window
        // everyone sees only puts it away.
        if message == WM_CLOSE || message == WM_ENDSESSION && wparam != 0 {
            request(Request::Quit);
            return 0;
        }
        unsafe { DefWindowProcW(window, message, wparam, lparam) }
    }

    unsafe fn show_menu(window: HWND) {
        unsafe {
            let menu = CreatePopupMenu();
            let quiet = super::quiet_label(IS_QUIET.with(|slot| slot.get()));
            AppendMenuW(menu, MF_STRING, OPEN, wide("Open Tether").as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            AppendMenuW(menu, MF_STRING, QUIET, wide(quiet).as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            AppendMenuW(menu, MF_STRING, QUIT, wide("Quit Tether").as_ptr());
            let mut point = POINT { x: 0, y: 0 };
            GetCursorPos(&mut point);
            // Without this the menu doesn't close when clicking elsewhere.
            SetForegroundWindow(window);
            let chosen =
                TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, point.x, point.y, 0, window, std::ptr::null());
            DestroyMenu(menu);
            match chosen as usize {
                OPEN => request(Request::Show),
                QUIET => request(Request::Quiet),
                QUIT => request(Request::Quit),
                _ => {}
            }
        }
    }
}
