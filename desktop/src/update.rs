//! The banner about a newer Tether. On Windows its button gets it and then
//! installs it; elsewhere it opens the release's page.

use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    process::Command,
    rc::Rc,
    time::Duration,
};

use adw::prelude::*;
use gtk::{
    gio,
    glib::{self, clone},
};
use tether_core::{Error, Release};

use crate::{rt, ui::Ui};

/// Whether this Tether can install a newer one itself.
const INSTALLS: bool = cfg!(windows);

pub struct Updates {
    pub banner: adw::Banner,
    found: RefCell<Option<Release>>,
    /// Its installer, once that's here.
    installer: RefCell<Option<PathBuf>>,
    getting: Cell<bool>,
}

fn folder() -> PathBuf {
    glib::user_data_dir().join("tether").join("update")
}

impl Updates {
    pub fn new() -> Self {
        Self {
            banner: adw::Banner::builder().use_markup(false).build(),
            found: RefCell::default(),
            installer: RefCell::default(),
            getting: Cell::default(),
        }
    }

    fn say(&self, text: &str, button: Option<&str>) {
        self.banner.set_title(text);
        self.banner.set_button_label(button);
        self.banner.set_revealed(true);
    }
}

/// Tell about a newer release: soon after starting, then every 6 hours.
pub fn watch(ui: &Rc<Ui>) {
    ui.updates.banner.connect_button_clicked(clone!(
        #[weak]
        ui,
        move |_| {
            glib::spawn_future_local(go(ui));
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
    if updates.getting.get() || updates.installer.borrow().is_some() {
        return;
    }
    let client = ui.client.clone();
    match rt::run(async move { client.newer_release(env!("CARGO_PKG_VERSION")).await }).await {
        Ok(Some(release)) => {
            let button = if INSTALLS && release.windows_url.is_some() { "Update" } else { "See What's New" };
            updates.say(&format!("Tether {} is out.", release.version), Some(button));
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
    let installer = updates.installer.borrow().clone();
    if let Some(installer) = installer {
        return install(&ui, installer);
    }
    let Some(release) = updates.found.borrow().clone() else { return };
    let url = if cfg!(windows) { release.windows_url.clone() } else { None };
    let Some(url) = url.filter(|_| INSTALLS) else {
        updates.banner.set_revealed(false);
        return open(&ui, &release.page_url);
    };
    let version = release.version.clone();
    updates.getting.set(true);
    updates.say(&format!("Getting Tether {version}…"), None);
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
    let from = url.clone();
    let got = rt::run(async move { client.download_release(&release, &from, &folder()).await }).await;
    watching.remove();
    updates.getting.set(false);
    match got {
        Ok(path) => {
            *updates.installer.borrow_mut() = Some(path);
            updates.say(&format!("Tether {version} is ready."), Some("Restart to Update"));
        }
        // Not signed for this: by hand, then.
        Err(Error::Server { .. } | Error::NotFound(_)) => {
            updates.banner.set_revealed(false);
            open(&ui, &url);
        }
        Err(Error::Invalid(why)) => updates.say(&why, Some("Try Again")),
        Err(error) => {
            tracing::warn!("couldn't get the new version: {error}");
            updates.say(&format!("Couldn't get Tether {version}."), Some("Try Again"));
        }
    }
}

/// Run the installer, which starts the new Tether when it's done.
fn install(ui: &Rc<Ui>, installer: PathBuf) {
    if ui.calls.in_call() {
        return ui.toast("Updating restarts Tether. Hang up first.");
    }
    match Command::new(&installer).args(["/SILENT", "/SP-", "/SUPPRESSMSGBOXES", "/NORESTART"]).spawn() {
        Ok(_) => ui.application.quit(),
        Err(error) => {
            tracing::warn!("couldn't start the installer: {error}");
            ui.updates.installer.take();
            ui.updates.say("Couldn't start the installer.", Some("Try Again"));
        }
    }
}

fn open(ui: &Rc<Ui>, url: &str) {
    gtk::UriLauncher::new(url).launch(Some(&ui.window), None::<&gio::Cancellable>, |_| {});
}
