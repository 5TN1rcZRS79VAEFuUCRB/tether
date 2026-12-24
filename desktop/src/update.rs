//! The banner about a newer Tether. Its button gets it and then installs it,
//! on Windows and on Linux where Tether is in the user's own folders; one
//! that came some other way gets the release's page.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    process::Command,
    rc::Rc,
    time::{Duration, Instant},
};

use adw::prelude::*;
use gtk::{
    gio,
    glib::{self, clone},
};
use tether_core::{Error, Release};
use tokio::task::AbortHandle;

use crate::{rt, ui::Ui};

/// A click this soon after the button became another one was a double click
/// on the one before.
const NOT_MEANT: Duration = Duration::from_millis(600);

pub struct Updates {
    pub banner: adw::Banner,
    found: RefCell<Option<Release>>,
    /// Its installer, once that's here.
    installer: RefCell<Option<PathBuf>>,
    /// Its download, to stop it.
    getting: RefCell<Option<AbortHandle>>,
    button_since: Cell<Option<Instant>>,
}

fn folder() -> PathBuf {
    glib::user_data_dir().join("tether").join("update")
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
            button_since: Cell::default(),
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
}

/// Tell about a newer release: soon after starting, then every 6 hours.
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
    let look = clone!(
        #[weak]
        ui,
        move || {
            glib::spawn_future_local(check(ui));
        }
    );
    glib::timeout_add_seconds_local_once(10, look.clone());
    glib::timeout_add_seconds_local(6 * 3600, move || {
        look();
        glib::ControlFlow::Continue
    });
}

async fn check(ui: Rc<Ui>) {
    let updates = &ui.updates;
    if updates.getting.borrow().is_some() || updates.installer.borrow().is_some() {
        return;
    }
    let client = ui.client.clone();
    match rt::run(async move { client.newer_release(env!("CARGO_PKG_VERSION")).await }).await {
        Ok(Some(release)) => {
            updates.say_out(&release);
            *updates.found.borrow_mut() = Some(release);
        }
        // This is the newest: what it was installed from can go.
        Ok(None) => drop(std::fs::remove_dir_all(folder())),
        Err(error) => tracing::info!("couldn't look for a newer Tether: {error}"),
    }
}

/// The banner's button.
async fn go(ui: Rc<Ui>) {
    let updates = &ui.updates;
    if let Some(getting) = &*updates.getting.borrow() {
        return getting.abort();
    }
    let installer = updates.installer.borrow().clone();
    if let Some(installer) = installer {
        return install(&ui, installer).await;
    }
    let Some(release) = updates.found.borrow().clone() else { return };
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
    let client = ui.client.clone();
    let (wanted, from) = (release.clone(), url.clone());
    let task = rt::runtime().spawn(async move { client.download_release(&wanted, &from, &folder()).await });
    updates.getting.replace(Some(task.abort_handle()));
    let got = task.await;
    watching.remove();
    updates.getting.take();
    // Cancelled.
    let Ok(got) = got else { return updates.say_out(&release) };
    match got {
        Ok(path) => {
            *updates.installer.borrow_mut() = Some(path);
            updates.say(&format!("Tether {version} is ready."), "Restart to Update");
        }
        // Not signed for this: by hand, then.
        Err(Error::Server { .. } | Error::NotFound(_)) => {
            updates.banner.set_revealed(false);
            open(&ui, &url);
        }
        Err(Error::Invalid(why)) => updates.say(&why, "Try Again"),
        Err(error) => {
            tracing::warn!("couldn't get the new version: {error}");
            updates.say(&format!("Couldn't get Tether {version}."), "Try Again");
        }
    }
}

async fn install(ui: &Rc<Ui>, installer: PathBuf) {
    if ui.calls.in_call() {
        return ui.toast("Updating restarts Tether. Hang up first.");
    }
    match put_in_place(installer).await {
        Ok(()) => ui.application.quit(),
        Err(error) => {
            tracing::warn!("couldn't install the new version: {error:#}");
            ui.updates.installer.take();
            ui.updates.say("Couldn't install it.", "Try Again");
        }
    }
}

/// Run the installer, which starts the new Tether when it's done.
#[cfg(windows)]
async fn put_in_place(installer: PathBuf) -> anyhow::Result<()> {
    Command::new(&installer).args(["/SILENT", "/SP-", "/SUPPRESSMSGBOXES", "/NORESTART"]).spawn()?;
    Ok(())
}

/// Unpack the archive and have its install.sh put the new Tether where this
/// one is, then start that.
#[cfg(not(windows))]
async fn put_in_place(archive: PathBuf) -> anyhow::Result<()> {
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
    crate::start_over();
    Ok(())
}

fn open(ui: &Rc<Ui>, url: &str) {
    gtk::UriLauncher::new(url).launch(Some(&ui.window), None::<&gio::Cancellable>, |_| {});
}
