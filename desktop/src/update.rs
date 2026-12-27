//! A newer Tether. It's looked for when this one starts, every hour and once
//! the computer wakes up, comes quietly, and takes this one's place when
//! nobody's using it: never in a call, but soon after it. A banner offers to
//! do that right away, or as soon as the call is over. So it goes on Windows,
//! and on Linux where Tether is in the user's own folders; one that came some
//! other way gets the release's page.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    process::Command,
    rc::Rc,
    time::{Duration, Instant, SystemTime},
};

use adw::prelude::*;
use gtk::{
    gio,
    glib::{self, clone},
};
use tether_core::{Error, Release};
use tokio::task::AbortHandle;

use crate::{autostart, rt, ui::Ui};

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

pub struct Updates {
    pub banner: adw::Banner,
    found: RefCell<Option<Release>>,
    /// Its installer, once that's here.
    installer: RefCell<Option<PathBuf>>,
    /// Its download, to stop it.
    getting: RefCell<Option<AbortHandle>>,
    here_since: Cell<Option<Instant>>,
    installing: Cell<bool>,
    /// Asked for in a call, for when that's over.
    after_call: Cell<bool>,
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

/// "Couldn't install", and why, if the installer knew (desktop/windows/tether.iss).
fn not_installed(version: &str) -> String {
    let why = std::fs::read_to_string(folder().join("why")).unwrap_or_default();
    match why.trim_start_matches('\u{feff}').trim() {
        "" => format!("Couldn't install Tether {version}."),
        why => format!("Couldn't install Tether {version}: {why}."),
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
        Self {
            banner: adw::Banner::builder().use_markup(false).build(),
            found: RefCell::default(),
            installer: RefCell::default(),
            getting: RefCell::default(),
            here_since: Cell::default(),
            installing: Cell::default(),
            after_call: Cell::default(),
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
    }

    fn say_out(&self, release: &Release) {
        let button = if download(release).is_some() { "Update" } else { "See What's New" };
        self.say(&format!("Tether {} is out.", release.version), button);
    }

    fn say_ready(&self, release: &Release) {
        if self.after_call.get() {
            self.say("Updating after this call.", "Cancel");
        } else if failed(&release.version) {
            self.say(&not_installed(&release.version), "Try Again");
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
    if updates.getting.borrow().is_some() || updates.installing.get() {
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
    if here || updates.getting.borrow().is_some() || updates.installing.get() {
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
    if updates.installing.get() {
        return;
    }
    if let Some(getting) = &*updates.getting.borrow() {
        return getting.abort();
    }
    let Some(release) = updates.found.borrow().clone() else { return };
    // Cancelled.
    if updates.after_call.take() {
        return updates.say_ready(&release);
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
    if updates.installing.replace(true) {
        return;
    }
    let version = release.version.clone();
    tracing::info!(version, asked, "installing it");
    let _ = std::fs::write(tried(), &version);
    let _ = std::fs::remove_file(folder().join("why"));
    updates.banner.set_title(&format!("Installing Tether {version}…"));
    let (client, wanted, path) = (ui.client.clone(), release.clone(), installer.clone());
    // It may have been lying there for days.
    let done = if rt::run(async move { client.release_intact(&wanted, &path).await }).await {
        put_in_place(installer, !ui.window.is_visible()).await
    } else {
        Err(anyhow::anyhow!("it isn't what was signed any more"))
    };
    match done {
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
            updates.say(&not_installed(&version), "Try Again");
        }
    }
    updates.installing.set(false);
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

/// Run the installer until this Tether is all that's in its way.
#[cfg(windows)]
async fn put_in_place(installer: PathBuf, hidden: bool) -> anyhow::Result<Waiting> {
    // It makes this file then (desktop/windows/tether.iss).
    let ready = folder().join("ready");
    let _ = std::fs::remove_file(&ready);
    let mut command = Command::new(&installer);
    command.args(["/VERYSILENT", "/SP-", "/SUPPRESSMSGBOXES", "/NORESTART", "/NOCLOSEAPPLICATIONS"]);
    command.arg(format!("/ready={}", ready.display()));
    if hidden {
        command.arg(format!("/start={}", autostart::BACKGROUND));
    }
    let mut tries = 0;
    let mut running = loop {
        match command.spawn() {
            Ok(running) => break running,
            // A virus scanner may be looking at it first.
            Err(error) if tries < 20 => tracing::info!("the installer doesn't start yet: {error}"),
            Err(error) => return Err(error.into()),
        }
        tries += 1;
        glib::timeout_future(Duration::from_secs(1)).await;
    };
    let since = Instant::now();
    while !ready.exists() {
        if let Some(status) = running.try_wait()? {
            anyhow::bail!("the installer ended with {status}");
        }
        anyhow::ensure!(since.elapsed() < Duration::from_secs(900), "the installer doesn't get anywhere");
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
/// one is.
#[cfg(not(windows))]
async fn put_in_place(archive: PathBuf, _hidden: bool) -> anyhow::Result<Waiting> {
    use anyhow::Context;

    let prefix = prefix().context("it isn't in a folder of this user's")?;
    let work = move || {
        let unpacked = archive.with_file_name("unpacked");
        let _ = std::fs::remove_dir_all(&unpacked);
        std::fs::create_dir_all(&unpacked)?;
        let run = |command: &mut Command| {
            let done = command.output()?;
            let said = String::from_utf8_lossy(&done.stderr);
            anyhow::ensure!(done.status.success(), "{:?}: {}", command.get_program(), said.trim());
            anyhow::Ok(())
        };
        run(Command::new("tar").arg("-xzf").arg(&archive).arg("-C").arg(&unpacked).arg("--strip-components=1"))?;
        run(Command::new("sh").arg(unpacked.join("install.sh")).env("PREFIX", prefix))
    };
    gio::spawn_blocking(work).await.map_err(|_| anyhow::anyhow!("installing it crashed"))??;
    Ok(Waiting)
}

fn open(ui: &Rc<Ui>, url: &str) {
    gtk::UriLauncher::new(url).launch(Some(&ui.window), None::<&gio::Cancellable>, |_| {});
}
