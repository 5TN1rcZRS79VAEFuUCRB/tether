//! A newer Tether. It's looked for when this one starts, every hour and once
//! the computer wakes up, comes quietly, and takes this one's place when
//! nobody's using it: never in a call, but soon after it. A banner offers to
//! do that right away, or as soon as the call is over. Whoever switches the
//! computer off before gets it at the next start. So it goes on Windows, and
//! on Linux where Tether is in the user's own folders; one that came some
//! other way gets the release's page.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    process::Command,
    rc::Rc,
    time::{Duration, Instant, SystemTime},
};

use adw::prelude::*;
use futures_util::future::{Either, select};
use gtk::{
    gio,
    glib::{self, clone},
};
use tether_core::{Client, Error, Release};
use tokio::{sync::Notify, task::AbortHandle};

use crate::{autostart, look, rt, ui::Ui, zoom::px};

/// A click this soon after the button became another one was a double click
/// on the one before.
const NOT_MEANT: Duration = Duration::from_millis(600);
/// How often to look for a newer one.
const EVERY: Duration = Duration::from_secs(3600);
/// When it couldn't: a computer that wakes up has no connection yet.
const SOON: Duration = Duration::from_secs(180);
/// How long one that couldn't be installed isn't tried again without being
/// asked.
const LATER: Duration = Duration::from_secs(24 * 3600);
/// How long notifications nobody has looked at yet, which go when Tether
/// quits, keep it from doing that by itself.
const UNSEEN: Duration = Duration::from_secs(12 * 3600);
/// How long the start waits to hear which one is the newest.
const ANSWER: Duration = Duration::from_secs(3);
/// When it takes longer than that at the start, one can go on without it.
const SLOW: Duration = Duration::from_secs(5);
/// How long the installer may be without getting any further. A virus scanner
/// can keep it waiting for a minute or more.
#[cfg(windows)]
const STUCK: Duration = Duration::from_secs(300);

thread_local! {
    /// One is being put in place right now.
    static INSTALLING: Cell<bool> = const { Cell::new(false) };
}

pub struct Updates {
    pub banner: adw::Banner,
    found: RefCell<Option<Release>>,
    /// Its installer, once that's here.
    installer: RefCell<Option<PathBuf>>,
    /// Its download, to stop it.
    getting: RefCell<Option<AbortHandle>>,
    here_since: Cell<Option<Instant>>,
    /// Asked for in a call, for when that's over.
    after_call: Cell<bool>,
    /// It failed before, and is being tried again.
    again: Cell<bool>,
    /// That failed too: the button leads to the release's page.
    by_hand: Cell<bool>,
    button_since: Cell<Option<Instant>>,
    /// When to look next, by the clock on the wall: that one goes on while
    /// the computer sleeps.
    next: Cell<SystemTime>,
}

fn folder() -> PathBuf {
    glib::user_data_dir().join("tether").join("update")
}

/// Which version was put in place last, or should have been.
fn tried() -> PathBuf {
    folder().join("tried")
}

/// This version was tried not long ago, and yet it's this one that runs.
fn failed(version: &str) -> bool {
    let lately = || {
        let since = std::fs::metadata(tried()).ok()?.modified().ok()?;
        Some(since.elapsed().unwrap_or_default() < LATER)
    };
    std::fs::read_to_string(tried()).is_ok_and(|tried| tried == version) && lately().unwrap_or(false)
}

/// Where it says why the last try failed. The installer writes it, too, if it
/// knows (desktop/windows/tether.iss).
fn why() -> PathBuf {
    folder().join("why")
}

/// "Couldn't install", and why, if that's known.
fn not_installed(version: &str, why: &str) -> String {
    match why.trim_start_matches('\u{feff}').trim().trim_end_matches('.') {
        "" => format!("Couldn't install Tether {version}."),
        why => format!("Couldn't install Tether {version}: {why}."),
    }
}

fn under_way(version: &str, percent: Option<u8>) -> String {
    match percent {
        Some(percent) => format!("Installing Tether {version}… {percent}%"),
        None => format!("Installing Tether {version}…"),
    }
}

/// Where install.sh put this Tether, if it's this user who may change it.
#[cfg(not(windows))]
fn prefix() -> Option<PathBuf> {
    let program = crate::program().ok()?;
    let bin = program.parent().filter(|folder| folder.ends_with("bin"))?;
    let writable = gio::FILE_ATTRIBUTE_ACCESS_CAN_WRITE;
    let info = gio::File::for_path(bin).query_info(writable, gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE);
    info.ok().filter(|info| info.boolean(writable))?;
    bin.parent().map(PathBuf::from)
}

/// What to get to install this release from here, if that's possible.
fn download(release: &Release) -> Option<String> {
    #[cfg(windows)]
    return release.windows_url.clone();
    #[cfg(not(windows))]
    release.linux_url.clone().filter(|_| cfg!(target_arch = "x86_64") && prefix().is_some())
}

impl Updates {
    pub fn new() -> Self {
        let banner = adw::Banner::builder().use_markup(false).build();
        // Why it couldn't be installed can take more than a banner's three lines.
        let mut inside = std::iter::successors(banner.first_child(), gtk::Widget::first_child);
        if let Some(title) = inside.find_map(|widget| widget.downcast::<gtk::Label>().ok()) {
            title.set_lines(9);
        }
        Self {
            banner,
            found: RefCell::default(),
            installer: RefCell::default(),
            getting: RefCell::default(),
            here_since: Cell::default(),
            after_call: Cell::default(),
            again: Cell::default(),
            by_hand: Cell::default(),
            button_since: Cell::default(),
            next: Cell::new(SystemTime::now() + Duration::from_secs(10)),
        }
    }

    /// There's always a button: one that comes back under a mouse that
    /// hasn't moved doesn't take the first click.
    fn say(&self, text: &str, button: &str) {
        self.banner.set_title(text);
        self.banner.set_button_label(Some(button));
        self.banner.set_revealed(true);
        self.button_since.set(Some(Instant::now()));
        self.by_hand.set(false);
    }

    fn say_not_installed(&self, release: &Release, button: &str) {
        let why = std::fs::read_to_string(why()).unwrap_or_default();
        self.say(&not_installed(&release.version, &why), button);
    }

    /// There's another way for whoever it doesn't work for.
    fn say_failed(&self, release: &Release) {
        let by_hand = self.again.take();
        self.say_not_installed(release, if by_hand { "Open Download Page" } else { "Try Again" });
        self.by_hand.set(by_hand);
    }

    fn say_out(&self, release: &Release) {
        let button = if download(release).is_some() { "Update" } else { "See What's New" };
        self.say(&format!("Tether {} is out.", release.version), button);
    }

    fn say_ready(&self, release: &Release) {
        if self.after_call.get() {
            self.say("Updating after this call.", "Cancel");
        } else if failed(&release.version) {
            self.say_not_installed(release, "Try Again");
        } else {
            self.say(&format!("Tether {} is ready.", release.version), "Restart to Update");
        }
    }
}

/// Look for newer releases for as long as Tether runs.
pub fn watch(ui: &Rc<Ui>) {
    ui.updates.banner.connect_button_clicked(clone!(
        #[weak]
        ui,
        move |_| {
            if ui.updates.button_since.get().is_some_and(|since| since.elapsed() > NOT_MEANT) {
                glib::spawn_future_local(go(ui));
            }
        }
    ));
    // If one was only just tried, whoever saw that hears at once that it
    // didn't work.
    if tried().exists() {
        ui.updates.next.set(SystemTime::now() + EVERY);
        glib::spawn_future_local(check(ui.clone()));
    }
    glib::timeout_add_seconds_local(
        10,
        clone!(
            #[weak]
            ui,
            #[upgrade_or]
            glib::ControlFlow::Break,
            move || {
                let (updates, now) = (&ui.updates, SystemTime::now());
                // Further away than that: the clock was wrong.
                if now >= updates.next.get() || updates.next.get() > now + EVERY {
                    updates.next.set(now + EVERY);
                    glib::spawn_future_local(check(ui.clone()));
                }
                let known = updates.found.borrow().as_ref().is_some_and(|release| !failed(&release.version));
                if known && updates.installer.borrow().is_some() && unused(&ui) {
                    glib::spawn_future_local(install(ui.clone(), false));
                }
                glib::ControlFlow::Continue
            }
        ),
    );
}

/// Nobody would notice if Tether were gone for a moment, or miss what it told
/// them.
fn unused(ui: &Ui) -> bool {
    let long = ui.updates.here_since.get().is_some_and(|since| since.elapsed() > UNSEEN);
    ui.unused() && (long || !ui.notifications.any())
}

async fn check(ui: Rc<Ui>) {
    let updates = &ui.updates;
    if INSTALLING.get() {
        // Also after a "Not Now" at the start: the banner comes a bit later.
        return updates.next.set(SystemTime::now() + SOON);
    }
    if updates.getting.borrow().is_some() {
        return;
    }
    let client = ui.client.clone();
    let release = match rt::run(async move { client.newer_release(env!("CARGO_PKG_VERSION")).await }).await {
        Ok(Some(release)) => release,
        // This is the newest: what it was installed from can go.
        Ok(None) => {
            updates.banner.set_revealed(false);
            updates.found.take();
            updates.installer.take();
            return drop(std::fs::remove_dir_all(folder()));
        }
        Err(error) => {
            updates.next.set(SystemTime::now() + SOON);
            return tracing::info!("couldn't look for a newer Tether: {error}");
        }
    };
    let here = updates.installer.borrow().is_some()
        && updates.found.borrow().as_ref().is_some_and(|found| found.version == release.version);
    if here || updates.getting.borrow().is_some() || INSTALLING.get() {
        return;
    }
    // Another one than what's here, if any is.
    updates.installer.take();
    let url = download(&release);
    updates.found.replace(Some(release.clone()));
    let Some(url) = url else { return updates.say_out(&release) };
    updates.banner.set_revealed(false);
    match get(&ui, &release, &url).await {
        Some(Ok(())) => updates.say_ready(&release),
        Some(Err(error)) => {
            tracing::info!("couldn't get the new version: {error}");
            updates.say_out(&release);
        }
        None => {}
    }
}

/// Get this release's installer. None: it was stopped.
async fn get(ui: &Rc<Ui>, release: &Release, url: &str) -> Option<Result<(), Error>> {
    let updates = &ui.updates;
    let client = ui.client.clone();
    let (wanted, from) = (release.clone(), url.to_owned());
    let task = rt::runtime().spawn(async move { client.download_release(&wanted, &from, &folder()).await });
    updates.getting.replace(Some(task.abort_handle()));
    let got = task.await;
    updates.getting.take();
    let got = got.ok()?;
    Some(got.map(|path| {
        tracing::info!(version = release.version, "a newer Tether is here");
        updates.installer.replace(Some(path));
        updates.here_since.set(Some(Instant::now()));
    }))
}

/// The banner's button.
async fn go(ui: Rc<Ui>) {
    let updates = &ui.updates;
    if INSTALLING.get() {
        return;
    }
    if let Some(getting) = &*updates.getting.borrow() {
        return getting.abort();
    }
    let Some(release) = updates.found.borrow().clone() else { return };
    if updates.by_hand.take() {
        updates.banner.set_revealed(false);
        return open(&ui, &release.page_url);
    }
    // Cancelled.
    if updates.after_call.take() {
        return updates.say_ready(&release);
    }
    if failed(&release.version) {
        updates.again.set(true);
    }
    if updates.installer.borrow().is_some() {
        if ui.calls.busy() {
            updates.after_call.set(true);
            updates.say_ready(&release);
            while ui.busy() {
                glib::timeout_future_seconds(1).await;
            }
            if !updates.after_call.take() {
                return;
            }
        }
        return install(ui, true).await;
    }
    // Asked for: what went wrong before doesn't count any more.
    let _ = std::fs::remove_file(tried());
    let Some(url) = download(&release) else {
        updates.banner.set_revealed(false);
        return open(&ui, &release.page_url);
    };
    let version = release.version.clone();
    updates.say(&format!("Getting Tether {version}…"), "Cancel");
    let watching = glib::timeout_add_local(
        Duration::from_millis(250),
        clone!(
            #[strong]
            ui,
            #[strong]
            version,
            move || {
                if let Some(percent) = ui.client.release_downloaded() {
                    ui.updates.banner.set_title(&format!("Getting Tether {version}… {percent}%"));
                }
                glib::ControlFlow::Continue
            }
        ),
    );
    let got = get(&ui, &release, &url).await;
    watching.remove();
    match got {
        // Cancelled.
        None => updates.say_out(&release),
        Some(Ok(())) => updates.say_ready(&release),
        // Not signed for this: by hand, then.
        Some(Err(Error::Server { .. } | Error::NotFound(_))) => {
            updates.banner.set_revealed(false);
            open(&ui, &url);
        }
        Some(Err(Error::Invalid(why))) => updates.say(&why, "Try Again"),
        Some(Err(error)) => {
            tracing::warn!("couldn't get the new version: {error}");
            updates.say(&format!("Couldn't get Tether {version}."), "Try Again");
        }
    }
}

/// Put the one that's here in this one's place, and quit for it. It comes
/// back as this one was: its window open, or only its icon in the tray.
/// `asked`: someone pressed the button.
async fn install(ui: Rc<Ui>, asked: bool) {
    let updates = &ui.updates;
    let (Some(release), Some(installer)) = (updates.found.borrow().clone(), updates.installer.borrow().clone()) else {
        return;
    };
    if INSTALLING.replace(true) {
        return;
    }
    tracing::info!(version = release.version, asked, "installing it");
    let tell = |percent| updates.banner.set_title(&under_way(&release.version, percent));
    match prepare(&ui.client, &release, installer, !ui.window.is_visible(), tell).await {
        // Someone called or came back meanwhile: another time, then.
        Ok(waiting) if ui.calls.busy() || !(asked || unused(&ui)) => {
            tracing::info!("not now");
            waiting.gives_up().await;
            let _ = std::fs::remove_file(tried());
            updates.say_ready(&release);
        }
        Ok(waiting) => {
            waiting.starts_again(!ui.window.is_visible());
            return ui.application.quit();
        }
        Err(error) => {
            tracing::warn!("couldn't install the new version: {error:#}");
            // From the start: it may be what's here that's broken.
            updates.installer.take();
            updates.say_failed(&release);
        }
    }
    INSTALLING.set(false);
}

/// Have it ready to take this one's place once this one quits. `tell` hears
/// how far it is.
async fn prepare(
    client: &Client,
    release: &Release,
    installer: PathBuf,
    hidden: bool,
    tell: impl Fn(Option<u8>),
) -> anyhow::Result<Waiting> {
    tell(None);
    let _ = std::fs::write(tried(), &release.version);
    let _ = std::fs::remove_file(why());
    // It may have been lying there for days.
    let (client, wanted, path) = (client.clone(), release.clone(), installer.clone());
    let intact = rt::run(async move { client.release_intact(&wanted, &path).await }).await;
    anyhow::ensure!(intact, "it isn't what was signed any more");
    put_in_place(installer, hidden, |percent| tell(Some(percent))).await
}

/// Before Tether's start goes on: one that came the last time takes this one's
/// place now, while nobody is in the middle of anything. `page` is what the
/// window shows meanwhile. Returns whether this one is to quit for it.
pub async fn first(client: &Client, window: &adw::ApplicationWindow, page: &gtk::Overlay, hidden: bool) -> bool {
    let Some((release, installer)) = left_over(client).await else { return false };
    tracing::info!(version = release.version, "installing it before anything else");
    let (says, later) = say_on(page);
    let skip = Rc::new(Notify::new());
    later.connect_clicked(clone!(
        #[strong]
        skip,
        move |_| skip.notify_one()
    ));
    INSTALLING.set(true);
    let client = client.clone();
    let installing = glib::spawn_future_local(async move {
        let tell = |percent| says.set_label(&under_way(&release.version, percent));
        prepare(&client, &release, installer, hidden, tell).await
    });
    let skipped = std::pin::pin!(skip.notified());
    let done = match select(installing, skipped).await {
        Either::Left((done, _)) => done,
        Either::Right((_, installing)) => {
            tracing::info!("not now");
            glib::spawn_future_local(async move {
                if let Ok(Ok(waiting)) = installing.await {
                    waiting.gives_up().await;
                }
                let _ = std::fs::remove_file(tried());
                INSTALLING.set(false);
            });
            return false;
        }
    };
    match done.unwrap_or_else(|error| Err(anyhow::anyhow!("{error}"))) {
        Ok(waiting) => {
            waiting.starts_again(!window.is_visible());
            true
        }
        Err(error) => {
            // The banner says so in a moment.
            tracing::warn!("couldn't install the new version: {error:#}");
            INSTALLING.set(false);
            false
        }
    }
}

/// One that came the last time and wasn't put in place, if it's still the
/// newest.
async fn left_over(client: &Client) -> Option<(Release, PathBuf)> {
    // As a rule there's none, and then nobody waits for an answer.
    if !folder().exists() {
        return None;
    }
    let client = client.clone();
    let newest = async move {
        let answer = tokio::time::timeout(ANSWER, client.newer_release(env!("CARGO_PKG_VERSION"))).await;
        let release = answer.ok()?.ok()??;
        let url = download(&release)?;
        let installer = client.release_here(&release, &url, &folder()).await?;
        Some((release, installer))
    };
    rt::run(newest).await.filter(|(release, _)| !failed(&release.version))
}

/// What's going on, under the spinner in the middle of a page, and, once it
/// takes long, a way around it.
fn say_on(page: &gtk::Overlay) -> (gtk::Label, gtk::Button) {
    // In the middle, and then so much further down.
    let under = |widget: &gtk::Widget, down: i32| {
        widget.set_halign(gtk::Align::Center);
        widget.set_valign(gtk::Align::Center);
        widget.set_margin_top(px(down) * 2);
        page.add_overlay(widget);
    };
    let says = gtk::Label::builder().css_classes(["dim-label", "numeric"]).build();
    under(says.upcast_ref(), 60);
    let later = gtk::Button::builder().label("Not Now").visible(false).build();
    under(later.upcast_ref(), 110);
    let slow = later.downgrade();
    glib::timeout_add_local_once(SLOW, move || {
        if let Some(later) = slow.upgrade() {
            later.set_visible(true);
            look::come_up(&later, &look::Since::default());
        }
    });
    (says, later)
}

/// The installer. It has the new Tether next to this one, and waits half a
/// minute for this one to quit. Then it starts the new one; if this one is
/// still there it leaves everything as it was.
#[cfg(windows)]
struct Waiting(std::process::Child);

#[cfg(windows)]
impl Waiting {
    async fn gives_up(mut self) {
        while matches!(self.0.try_wait(), Ok(None)) {
            glib::timeout_future(Duration::from_millis(250)).await;
        }
    }

    fn starts_again(self, _hidden: bool) {
        // It doesn't wait forever for something here that won't end.
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(10));
            // SAFETY: ends this program, whatever it's at.
            unsafe {
                use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
                TerminateProcess(GetCurrentProcess(), 0);
            }
        });
    }
}

/// Windows won't start it, whenever it's asked: it takes it for a virus, or
/// there's a rule against it. (Smart App Control says so as the last one.)
#[cfg(windows)]
fn refused(error: &std::io::Error) -> bool {
    use windows_sys::Win32::Foundation::{
        ERROR_ACCESS_DISABLED_BY_POLICY, ERROR_SYSTEM_INTEGRITY_POLICY_VIOLATION, ERROR_VIRUS_INFECTED,
    };
    let known = [ERROR_VIRUS_INFECTED, ERROR_ACCESS_DISABLED_BY_POLICY, ERROR_SYSTEM_INTEGRITY_POLICY_VIOLATION];
    error.raw_os_error().is_some_and(|code| known.contains(&code.cast_unsigned()))
}

/// Run the installer until this Tether is all that's in its way.
#[cfg(windows)]
async fn put_in_place(installer: PathBuf, hidden: bool, tell: impl Fn(u8)) -> anyhow::Result<Waiting> {
    // It makes this file then, and says in the other one how far it is
    // (desktop/windows/tether.iss).
    let ready = folder().join("ready");
    let percent = ready.with_extension("percent");
    let _ = (std::fs::remove_file(&ready), std::fs::remove_file(&percent));
    let mut command = Command::new(&installer);
    command.args(["/VERYSILENT", "/SP-", "/SUPPRESSMSGBOXES", "/NORESTART", "/NOCLOSEAPPLICATIONS"]);
    command.arg(format!("/ready={}", ready.display()));
    if hidden {
        command.arg(format!("/start={}", autostart::BACKGROUND));
    }
    // Not on this thread: a virus scanner can look at it for long, and the
    // window would stand still.
    let start = move || {
        let mut tries = 0;
        loop {
            match command.spawn() {
                Err(error) if tries < 20 && !refused(&error) => {
                    tracing::info!("the installer doesn't start yet: {error}");
                }
                started => return started,
            }
            tries += 1;
            std::thread::sleep(Duration::from_secs(1));
        }
    };
    let started = gio::spawn_blocking(start).await.map_err(|_| anyhow::anyhow!("starting it crashed"))?;
    let mut running = started.inspect_err(|error| {
        // In Windows' own words.
        let says = error.to_string();
        let says = says.split(" (os error").next().unwrap_or_default().trim_end_matches('.');
        let _ = std::fs::write(why(), format!("Windows didn't let its installer start ({says})"));
    })?;
    let (mut far, mut since) = (0, Instant::now());
    while !ready.exists() {
        if let Some(status) = running.try_wait()? {
            anyhow::bail!("the installer ended with {status}");
        }
        let now = std::fs::read_to_string(&percent).ok().and_then(|percent| percent.trim().parse().ok());
        if let Some(now) = now.filter(|now| *now != far) {
            (far, since) = (now, Instant::now());
            tell(far);
        }
        if since.elapsed() > STUCK {
            let _ = std::fs::write(why(), "its installer doesn't get anywhere");
            anyhow::bail!("the installer is stuck at {far}%");
        }
        glib::timeout_future(Duration::from_millis(250)).await;
    }
    Ok(Waiting(running))
}

/// The new Tether is in this one's place, and only has to be started.
#[cfg(not(windows))]
struct Waiting;

#[cfg(not(windows))]
impl Waiting {
    async fn gives_up(self) {}

    fn starts_again(self, hidden: bool) {
        crate::start_over(if hidden { &[autostart::BACKGROUND] } else { &[] });
    }
}

/// Unpack the archive and have its install.sh put the new Tether where this
/// one is: that takes no time to speak of.
#[cfg(not(windows))]
async fn put_in_place(archive: PathBuf, _hidden: bool, _tell: impl Fn(u8)) -> anyhow::Result<Waiting> {
    use anyhow::Context;

    let prefix = prefix().context("it isn't in a folder of this user's")?;
    let work = move || {
        let unpacked = archive.with_file_name("unpacked");
        let _ = std::fs::remove_dir_all(&unpacked);
        std::fs::create_dir_all(&unpacked)?;
        // `reason`: which line of its complaints says what's wrong.
        let run = |command: &mut Command, reason: fn(std::str::Lines<'_>) -> Option<&str>| {
            let done = command.output()?;
            if !done.status.success() {
                let said = String::from_utf8_lossy(&done.stderr);
                let _ = std::fs::write(why(), reason(said.trim().lines()).unwrap_or_default());
                anyhow::bail!("{:?}: {}", command.get_program(), said.trim());
            }
            Ok(())
        };
        let mut unpack = Command::new("tar");
        run(unpack.arg("-xzf").arg(&archive).arg("-C").arg(&unpacked).arg("--strip-components=1"), |mut said| {
            said.next()
        })?;
        run(Command::new("sh").arg(unpacked.join("install.sh")).env("PREFIX", prefix), |said| said.last())
    };
    gio::spawn_blocking(work).await.map_err(|_| anyhow::anyhow!("installing it crashed"))??;
    Ok(Waiting)
}

fn open(ui: &Rc<Ui>, url: &str) {
    gtk::UriLauncher::new(url).launch(Some(&ui.window), None::<&gio::Cancellable>, |_| {});
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_why_it_couldnt() {
        assert_eq!(not_installed("0.3.0", ""), "Couldn't install Tether 0.3.0.");
        // As the installer writes it.
        let why = "\u{feff}another program is using its files. Restart the computer, then try again\r\n";
        let says =
            "Couldn't install Tether 0.3.0: another program is using its files. Restart the computer, then try again.";
        assert_eq!(not_installed("0.3.0", why), says);
        assert_eq!(
            not_installed("0.3.0", "No space left on device.\n"),
            "Couldn't install Tether 0.3.0: No space left on device."
        );
        assert_eq!(under_way("0.3.0", None), "Installing Tether 0.3.0…");
        assert_eq!(under_way("0.3.0", Some(7)), "Installing Tether 0.3.0… 7%");
    }
}
