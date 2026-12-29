//! Notifications as Windows shows them (toasts), in the corner of the screen
//! and in its notification center. Asked directly instead of through GLib,
//! which only has the old balloon tips: no pictures, buttons, or reply box.
//!
//! What was pressed comes back over COM, which also works for those already
//! in the notification center; ones still on screen may say it twice, with
//! their own event.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Instant,
};

use gtk::{gdk, glib, prelude::*};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use windows::{
    Data::Xml::Dom::XmlDocument,
    Foundation::{IPropertyValue, TypedEventHandler},
    UI::Notifications::{
        NotificationData, NotificationSetting, ToastActivatedEventArgs, ToastDismissalReason, ToastDismissedEventArgs,
        ToastFailedEventArgs, ToastNotification, ToastNotificationHistory, ToastNotificationManager, ToastNotifier,
    },
    Win32::{
        System::{
            Com::{CLSCTX_LOCAL_SERVER, CoRegisterClassObject, IClassFactory, IClassFactory_Impl, REGCLS_MULTIPLEUSE},
            WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
        },
        UI::{
            Notifications::{
                INotificationActivationCallback, INotificationActivationCallback_Impl, NOTIFICATION_USER_INPUT_DATA,
            },
            Shell::{QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState},
        },
    },
    core::{BOOL, GUID, HSTRING, IInspectable, IUnknown, Interface, PCWSTR, Ref, Result, h, implement},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, STILL_ACTIVE},
    System::{
        Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW},
        Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    },
};

use super::{Card, Happened, Kind, Order, Press, UP};
use crate::{APP_ID, pictures, rt};

/// What Windows tells of presses. The installer's shortcut names it too.
const ACTIVATOR: GUID = GUID::from_u128(0xbba6f876_abe2_44f9_802e_3e53bd94c3b7);

/// All of ours are in one group; as tags they have their numbers.
const GROUP: &HSTRING = h!("tether");

/// Clicking the notification itself, and its reply box.
const OPEN: &str = "open";
const REPLY: &str = "reply";

/// A game or a film has the whole screen, or someone's presenting.
pub fn something_full_screen() -> bool {
    // SAFETY: it only asks.
    let state = unsafe { SHQueryUserNotificationState() };
    state.is_ok_and(|state| [QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, QUNS_PRESENTATION_MODE].contains(&state))
}

pub fn start(orders: UnboundedReceiver<Order>, happened: async_channel::Sender<Happened>) {
    let icon = icon();
    let run = move || {
        if let Err(error) = run(orders, happened, icon) {
            tracing::warn!("no notifications: {error}");
        }
    };
    if let Err(error) = std::thread::Builder::new().name("notifications".into()).spawn(run) {
        tracing::warn!("no notifications: {error}");
    }
}

/// Tether's icon as a file, for the notifications' own small one. Each version
/// has its own, as an update can bring another icon, and Windows may go on
/// showing what it has seen under a name.
fn icon() -> Option<PathBuf> {
    let folder = glib::user_data_dir().join("tether");
    let path = folder.join(concat!("icon-", env!("CARGO_PKG_VERSION"), ".png"));
    if !path.exists() {
        let written = pictures::app_icon(256, false)?.save_to_png(&path);
        written.inspect_err(|error| tracing::info!("no icon for notifications: {error}")).ok()?;
        let files = std::fs::read_dir(&folder).into_iter().flatten().flatten();
        for older in files.map(|file| file.path()).filter(|file| *file != path) {
            let name = older.file_name().unwrap_or_default().to_string_lossy();
            // Up to 0.3.5 there was only the first.
            if name == "icon.png" || name.starts_with("icon-") && name.ends_with(".png") {
                let _ = std::fs::remove_file(&older);
            }
        }
    }
    Some(path)
}

/// What Windows calls back with, from threads of its own.
enum Heard {
    /// `which` is the notification's number and what was pressed.
    Pressed {
        which: String,
        text: String,
    },
    Dismissed(u32),
    /// Its time was up: only in the notification center now.
    TimedOut(u32),
}

fn run(
    mut orders: UnboundedReceiver<Order>,
    happened: async_channel::Sender<Happened>,
    icon: Option<PathBuf>,
) -> Result<()> {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    register(icon);
    let (tell, mut heard) = unbounded_channel();
    let factory: IClassFactory = Factory(tell.clone()).into();
    // Without it, only those still on screen can be clicked.
    if let Err(error) = unsafe { CoRegisterClassObject(&ACTIVATOR, &factory, CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE) }
    {
        tracing::warn!("notifications can't be clicked in the notification center: {error}");
    }
    let app = HSTRING::from(APP_ID);
    let history = ToastNotificationManager::History()?;
    // From a copy that didn't get to clean up.
    let _ = history.ClearWithId(&app);
    let mut desk = Desk {
        notifier: ToastNotificationManager::CreateToastNotifierWithId(&app)?,
        history,
        app,
        tell,
        happened,
        up: HashMap::new(),
        pictures: Pictures::new(),
        shown: 0,
    };
    rt::runtime().block_on(async {
        loop {
            tokio::select! {
                order = orders.recv() => match order {
                    Some(order) => desk.carry_out(order),
                    None => return,
                },
                Some(heard) = heard.recv() => desk.hear(heard).await,
            }
        }
    });
    Ok(())
}

struct Up {
    /// A new one for each time it pops up: one that takes the place of
    /// another still on screen, by having its tag, only makes that go away.
    number: u32,
    card: Card,
    /// Its events only come while this is around.
    toast: ToastNotification,
    /// When it popped up, while it's on screen.
    since: Option<Instant>,
    pictures: Vec<PathBuf>,
}

impl Up {
    /// On screen for longer than it stays by itself: someone's pointer is on
    /// it, or they're writing in its reply box. A new one would throw what
    /// they wrote away.
    fn in_use(&self) -> bool {
        self.since.is_some_and(|since| since.elapsed() > UP)
    }
}

struct Desk {
    notifier: ToastNotifier,
    history: ToastNotificationHistory,
    app: HSTRING,
    tell: UnboundedSender<Heard>,
    happened: async_channel::Sender<Happened>,
    /// Those that are up, by tag.
    up: HashMap<String, Up>,
    pictures: Pictures,
    /// How many there have been.
    shown: u32,
}

impl Desk {
    fn carry_out(&mut self, order: Order) {
        match order {
            Order::Show(card) => {
                let tag = card.tag.clone();
                let off = self.notifier.Setting().is_ok_and(|setting| setting != NotificationSetting::Enabled);
                if let Err(error) = self.show(*card) {
                    tracing::info!("a notification wasn't shown: {error}");
                } else if !off {
                    return;
                }
                let _ = self.happened.try_send(Happened::NotShown(tag));
            }
            Order::Close(tag) => self.close(&tag),
            // On the icon in the taskbar, which is the window's: see taskbar.rs.
            Order::Count(_) => {}
            Order::CloseAll(done) => {
                for tag in self.up.keys().cloned().collect::<Vec<_>>() {
                    self.close(&tag);
                }
                let _ = self.history.ClearWithId(&self.app);
                self.pictures.clear();
                let _ = done.send(());
            }
        }
    }

    fn close(&mut self, tag: &str) {
        let Some(up) = self.up.remove(tag) else { return };
        // From the screen, and from the notification center.
        let _ = self.notifier.Hide(&up.toast);
        let _ = self.history.RemoveGroupedTagWithId(&windows_tag(up.number), GROUP, &self.app);
        self.pictures.remove(&up.pictures);
    }

    fn show(&mut self, card: Card) -> Result<()> {
        let in_use = card.news && self.up.get(&card.tag).is_some_and(Up::in_use);
        let text = card.text(card.photo.is_some() && !in_use, str::to_owned, str::to_owned);
        let data = NotificationData::new()?;
        data.Values()?.Insert(h!("title"), &HSTRING::from(&card.title))?;
        data.Values()?.Insert(h!("text"), &HSTRING::from(text))?;

        if let Some(up) = self.up.get_mut(&card.tag)
            && if card.news { in_use } else { up.card.photo == card.photo }
        {
            // In place, without popping up again.
            self.notifier.UpdateWithTagAndGroup(&data, &windows_tag(up.number), GROUP)?;
            if card.sound {
                let _ = self.happened.try_send(Happened::Chime);
            }
            // What it shows is still the old one, if any.
            up.card = Card { photo: up.card.photo.take(), ..card };
            return Ok(());
        }

        self.shown += 1;
        let number = self.shown;
        let face = card.face.as_ref().and_then(|face| self.pictures.keep(face));
        let photo = card.photo.as_ref().and_then(|photo| self.pictures.keep(photo));
        let document = XmlDocument::new()?;
        document.LoadXml(&HSTRING::from(xml(&card, number, face.as_deref(), photo.as_deref())))?;
        let toast = ToastNotification::CreateToastNotification(&document)?;
        toast.SetTag(&windows_tag(number))?;
        toast.SetGroup(GROUP)?;
        toast.SetData(&data)?;
        // What isn't news only changes in the notification center.
        toast.SetSuppressPopup(!card.news)?;
        self.listen(&toast, number)?;
        self.close(&card.tag);
        self.notifier.Show(&toast)?;
        let since = card.news.then(Instant::now);
        let pictures = face.into_iter().chain(photo).collect();
        self.up.insert(card.tag.clone(), Up { number, card, toast, since, pictures });
        Ok(())
    }

    fn listen(&self, toast: &ToastNotification, number: u32) -> Result<()> {
        let tell = self.tell.clone();
        toast.Activated(&TypedEventHandler::new(move |_, args: Ref<IInspectable>| {
            let args: ToastActivatedEventArgs = args.ok()?.cast()?;
            let text = args.UserInput().and_then(|input| input.Lookup(h!("reply"))).and_then(|text| {
                let text: IPropertyValue = text.cast()?;
                text.GetString()
            });
            let text = text.map(|text| text.to_string_lossy()).unwrap_or_default();
            let _ = tell.send(Heard::Pressed { which: args.Arguments()?.to_string_lossy(), text });
            Ok(())
        }))?;
        let tell = self.tell.clone();
        toast.Dismissed(&TypedEventHandler::new(move |_, args: Ref<ToastDismissedEventArgs>| {
            let _ = match args.ok()?.Reason()? {
                ToastDismissalReason::UserCanceled => tell.send(Heard::Dismissed(number)),
                ToastDismissalReason::TimedOut => tell.send(Heard::TimedOut(number)),
                _ => Ok(()),
            };
            Ok(())
        }))?;
        toast.Failed(&TypedEventHandler::new(move |_, args: Ref<ToastFailedEventArgs>| {
            tracing::info!("a notification wasn't shown: {}", args.ok()?.ErrorCode()?);
            Ok(())
        }))?;
        Ok(())
    }

    async fn hear(&mut self, heard: Heard) {
        match heard {
            Heard::Pressed { which, text } => {
                let Some((number, action)) = which.split_once('|') else { return };
                let up = self.up.values().find(|up| up.number.to_string() == number);
                // Handled already.
                let Some(up) = up else { return };
                let press = match action {
                    OPEN => Some(up.card.open.clone()),
                    REPLY => {
                        let reply = up.card.reply.clone();
                        reply.map(|(conversation, _)| Press::Reply { conversation, text })
                    }
                    button => {
                        let button = button.parse::<usize>().ok();
                        button.and_then(|button| up.card.buttons.get(button)).map(|(_, press)| press.clone())
                    }
                };
                let Some(press) = press else { return };
                let tag = up.card.tag.clone();
                let _ = self.happened.send(Happened::Pressed { press, token: None }).await;
                self.close(&tag);
                let _ = self.happened.send(Happened::Dismissed(tag)).await;
            }
            Heard::Dismissed(number) => {
                let Some(up) = self.up.values().find(|up| up.number == number) else { return };
                let tag = up.card.tag.clone();
                self.close(&tag);
                let _ = self.happened.send(Happened::Dismissed(tag)).await;
            }
            Heard::TimedOut(number) => {
                if let Some(up) = self.up.values_mut().find(|up| up.number == number) {
                    up.since = None;
                }
            }
        }
    }
}

fn windows_tag(number: u32) -> HSTRING {
    HSTRING::from(number.to_string())
}

/// How it looks. Title and text are filled in from its data, which can be
/// changed later.
fn xml(card: &Card, number: u32, face: Option<&Path>, photo: Option<&Path>) -> String {
    let picture = |path: &Path, how: &str| format!("<image {how} src=\"{}\"/>", escaped(&address(path)));
    let mut look = "<text>{title}</text><text>{text}</text>".to_owned();
    if let Some(face) = face {
        look += &picture(face, "placement=\"appLogoOverride\" hint-crop=\"circle\"");
    }
    if let Some(photo) = photo {
        look += &picture(photo, "alt=\"Photo\"");
    }
    let mut actions = String::new();
    if let Some((_, name)) = &card.reply {
        actions += &format!(
            "<input id=\"{REPLY}\" type=\"text\" placeHolderContent=\"{}\"/>\
             <action content=\"Send\" arguments=\"{number}|{REPLY}\" hint-inputId=\"{REPLY}\" activationType=\"background\"/>",
            escaped(&format!("Message {name}")),
        );
    }
    for (index, (label, press)) in card.buttons.iter().enumerate() {
        let (style, how) = match press {
            Press::Answer { .. } | Press::Join(_) => (" hint-buttonStyle=\"Success\"", "foreground"),
            Press::Decline { .. } => (" hint-buttonStyle=\"Critical\"", "background"),
            Press::Read(_) => ("", "background"),
            _ => ("", "foreground"),
        };
        actions += &format!(
            "<action content=\"{}\" arguments=\"{number}|{index}\" activationType=\"{how}\"{style}/>",
            escaped(label),
        );
    }
    // A call stays up as long as it rings, and Tether does the ringing.
    let scenario = if card.kind == Kind::Call { " scenario=\"incomingCall\"" } else { "" };
    let audio = if card.sound { "src=\"ms-winsoundevent:Notification.IM\"" } else { "silent=\"true\"" };
    format!(
        "<toast launch=\"{number}|{OPEN}\" useButtonStyle=\"true\"{scenario}>\
         <visual><binding template=\"ToastGeneric\">{look}</binding></visual>\
         <actions>{actions}</actions><audio {audio}/></toast>"
    )
}

fn address(path: &Path) -> String {
    format!("file:///{}", path.display().to_string().replace('\\', "/"))
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Tell Windows who sends them, and who to tell when one is pressed. The
/// installer's shortcut says so as well, but older ones didn't.
fn register(icon: Option<PathBuf>) {
    let app = format!(r"Software\Classes\AppUserModelId\{APP_ID}");
    let activator = format!("{{{ACTIVATOR:?}}}");
    let mut values = vec![
        (app.clone(), Some("DisplayName"), "Tether".to_owned()),
        (app.clone(), Some("CustomActivator"), activator.clone()),
    ];
    if let Some(icon) = icon {
        values.push((app, Some("IconUri"), icon.display().to_string()));
    }
    if let Ok(program) = std::env::current_exe() {
        // For one that's still there after Tether is gone.
        let server = format!(r"Software\Classes\CLSID\{activator}\LocalServer32");
        values.push((server, None, format!("\"{}\"", program.display())));
    }
    for (key, name, value) in values {
        let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
        let (key, value) = (wide(&key), wide(&value));
        let name = name.map(wide);
        let name = name.as_ref().map_or(std::ptr::null(), |name| name.as_ptr());
        let size = (value.len() * 2) as u32;
        // SAFETY: NUL-terminated UTF-16 strings that outlive the call.
        let status =
            unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name, REG_SZ, value.as_ptr().cast(), size) };
        if status != 0 {
            tracing::info!("couldn't register for notifications: error {status}");
        }
    }
}

/// Windows gets what it tells of presses from this.
#[implement(IClassFactory)]
struct Factory(UnboundedSender<Heard>);

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        wanted: *const GUID,
        made: *mut *mut core::ffi::c_void,
    ) -> Result<()> {
        if outer.is_some() {
            return Err(windows::Win32::Foundation::CLASS_E_NOAGGREGATION.into());
        }
        let activator: INotificationActivationCallback = Activator(self.0.clone()).into();
        unsafe { activator.query(wanted, made).ok() }
    }

    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

#[implement(INotificationActivationCallback)]
struct Activator(UnboundedSender<Heard>);

impl INotificationActivationCallback_Impl for Activator_Impl {
    fn Activate(
        &self,
        _app: &PCWSTR,
        pressed: &PCWSTR,
        written: *const NOTIFICATION_USER_INPUT_DATA,
        count: u32,
    ) -> Result<()> {
        // SAFETY: Windows gives NUL-terminated strings, and as many inputs
        // as it says (none may be a null pointer).
        let (which, text) = unsafe {
            let written = if written.is_null() { &[] } else { std::slice::from_raw_parts(written, count as usize) };
            let reply = written.iter().find(|input| input.Key.to_string().is_ok_and(|key| key == REPLY));
            let text = reply.and_then(|input| input.Value.to_string().ok()).unwrap_or_default();
            (pressed.to_string().unwrap_or_default(), text)
        };
        let _ = self.0.send(Heard::Pressed { which, text });
        Ok(())
    }
}

/// Pictures in notifications, which only take them as files. They're in the
/// user's own temporary folder, for as long as their notification is up.
struct Pictures {
    folder: PathBuf,
    kept: u32,
}

impl Pictures {
    fn new() -> Self {
        // A folder for each running copy (there's one per profile).
        let base = std::env::temp_dir().join("tether-notifications");
        for entry in std::fs::read_dir(&base).into_iter().flatten().flatten() {
            let running = entry.file_name().to_str().and_then(|id| id.parse().ok()).is_some_and(running);
            if !running {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
        Self { folder: base.join(std::process::id().to_string()), kept: 0 }
    }

    fn keep(&mut self, picture: &gdk::Texture) -> Option<PathBuf> {
        self.kept += 1;
        let path = self.folder.join(format!("{}.png", self.kept));
        let written =
            std::fs::create_dir_all(&self.folder).and_then(|()| std::fs::write(&path, picture.save_to_png_bytes()));
        written.inspect_err(|error| tracing::info!("no picture in a notification: {error}")).ok()?;
        Some(path)
    }

    fn remove(&self, pictures: &[PathBuf]) {
        for picture in pictures {
            let _ = std::fs::remove_file(picture);
        }
    }

    fn clear(&self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn running(process: u32) -> bool {
    // SAFETY: the handle is checked, and closed.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if handle.is_null() {
            return false;
        }
        // One that has ended can be opened too, while anything still has it.
        let mut code = 0;
        let known = GetExitCodeProcess(handle, &mut code) != 0;
        CloseHandle(handle);
        known && code == STILL_ACTIVE as u32
    }
}
