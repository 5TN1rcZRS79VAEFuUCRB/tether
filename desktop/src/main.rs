//! Tether for the desktop: GTK 4 and libadwaita on top of tether-core.

// No console window behind the app in Windows release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod actions;
mod autostart;
mod cable;
mod call;
mod choosing;
mod clock;
mod conversation;
#[cfg(windows)]
mod copied;
mod details;
mod devices;
mod dialogs;
mod emojis;
mod files;
#[cfg(windows)]
mod fonts;
mod forward;
#[cfg(windows)]
mod frame;
mod home;
#[cfg(windows)]
mod icon;
mod keystore;
mod look;
mod media;
mod memory;
#[cfg(windows)]
mod messages;
mod microphone;
mod moving;
mod notify;
mod onboarding;
#[cfg(windows)]
mod one_copy;
mod people;
mod pictures;
mod rt;
mod selection;
mod settings;
#[cfg(target_os = "linux")]
mod share_picker;
mod shared;
mod style;
#[cfg(windows)]
mod taskbar;
mod tray;
#[cfg(windows)]
mod typed;
mod ui;
mod update;
#[cfg(target_os = "linux")]
mod video_memory;
mod viewer;
mod voice;
mod words;
mod zoom;

use adw::prelude::*;
use gtk::{gio, glib};

pub const APP_ID: &str = "xyz._3500000.Tether";
const DEFAULT_SERVER: &str = "https://t.3500000.xyz";

/// The server new accounts are made on, unless another is typed: the one in
/// `TETHER_SERVER`, or ours.
pub fn default_server() -> String {
    std::env::var("TETHER_SERVER").unwrap_or_else(|_| DEFAULT_SERVER.into())
}

pub fn platform() -> &'static str {
    if cfg!(windows) { "windows" } else { "linux" }
}

/// Windows groups a program's windows and notifications by app id; using the
/// one on the Start menu shortcut shows them as "Tether" with its icon.
#[cfg(windows)]
fn set_windows_app_id() {
    let id: Vec<u16> = APP_ID.encode_utf16().chain([0]).collect();
    // SAFETY: a NUL-terminated UTF-16 string that outlives the call.
    unsafe { windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(id.as_ptr()) };
}

/// Log to the terminal and to a file, `tether.log` in the user's data
/// folder (the previous run's is kept as `tether.old.log`), so problems can
/// be looked into when the app was started from a launcher.
fn start_logging(profile: Option<&str>) {
    use tracing_subscriber::prelude::*;
    let filter = || tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn,tether=info".into());
    let folder = glib::user_data_dir().join("tether");
    let name = profile.map(|profile| format!("tether-{profile}")).unwrap_or_else(|| "tether".into());
    let path = folder.join(format!("{name}.log"));
    let file = std::fs::create_dir_all(&folder)
        .and_then(|()| {
            let _ = std::fs::rename(&path, folder.join(format!("{name}.old.log")));
            std::fs::File::create(&path)
        })
        .ok();
    let to_file = file.map(|file| {
        tracing_subscriber::fmt::layer().with_ansi(false).with_writer(std::sync::Mutex::new(file)).with_filter(filter())
    });
    tracing_subscriber::registry().with(tracing_subscriber::fmt::layer().with_filter(filter())).with(to_file).init();
}

/// Where this program is. Asked once, at the start: an update puts another
/// in its place while it runs.
pub fn program() -> std::io::Result<std::path::PathBuf> {
    static PROGRAM: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    let found = PROGRAM.get_or_init(|| std::env::current_exe().ok());
    found.clone().ok_or_else(|| std::io::ErrorKind::NotFound.into())
}

static START_OVER: std::sync::Mutex<Option<&[&str]>> = std::sync::Mutex::new(None);

/// Once Tether has quit, start it afresh, with these arguments.
pub fn start_over(arguments: &'static [&'static str]) {
    *START_OVER.lock().expect("start over lock") = Some(arguments);
}

/// The session is ending, or someone ended Tether: quit as from the menu, which
/// leaves a call and keeps what was being written.
#[cfg(unix)]
fn quit_when_told() {
    use tokio::signal::unix::{SignalKind, signal};
    let _runtime = rt::runtime().enter();
    for kind in [SignalKind::terminate(), SignalKind::interrupt()] {
        let Ok(mut told) = signal(kind) else { continue };
        rt::runtime().spawn(async move {
            told.recv().await;
            tracing::info!("told to quit");
            glib::MainContext::default().invoke(|| {
                if let Some(application) = gio::Application::default() {
                    application.quit();
                }
            });
            // Only when it's stuck: nobody should have to wait for that to log out.
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            std::process::exit(1);
        });
    }
}

fn main() -> glib::ExitCode {
    let _ = program();
    // What's opened from here (a video, a document) starts in the same folder,
    // and as long as it runs nobody can rename that one: not Tether's own, or
    // no newer Tether could take its place.
    #[cfg(windows)]
    let _ = std::env::set_current_dir(glib::home_dir());
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    // Also how install.sh finds out whether it runs on this system at all.
    if arguments.iter().any(|argument| argument == "--version") {
        println!("Tether {}", env!("CARGO_PKG_VERSION"));
        return glib::ExitCode::SUCCESS;
    }
    // The installer, after an update that changed it.
    #[cfg(windows)]
    if arguments.iter().any(|argument| argument == icon::ARGUMENT) {
        icon::look_again();
        return glib::ExitCode::SUCCESS;
    }
    // The screen-share picker the wlroots portal runs (see share_picker.rs).
    #[cfg(target_os = "linux")]
    if arguments.iter().any(|argument| argument == share_picker::ARGUMENT) {
        return share_picker::run();
    }
    // Started at login: stay in the tray until opened.
    let background = std::cell::Cell::new(arguments.iter().any(|argument| argument == autostart::BACKGROUND));
    let profile = std::env::var("TETHER_PROFILE").ok().filter(|profile| !profile.is_empty());
    // Another copy on this account is running: it shows its window instead.
    // Checked before logging starts, which would replace that copy's log.
    #[cfg(windows)]
    {
        let name = profile.as_deref().map_or_else(|| APP_ID.to_owned(), |profile| format!("{APP_ID}.{profile}"));
        if !one_copy::claim(&name, background.get()) {
            return glib::ExitCode::SUCCESS;
        }
    }
    start_logging(profile.as_deref());
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "starting");
    #[cfg(windows)]
    set_windows_app_id();
    // In case the last run ended without getting to it.
    files::forget_opened();
    // TETHER_PROFILE runs a separate account (for testing several on one machine).
    let flags = if profile.is_some() { gio::ApplicationFlags::NON_UNIQUE } else { gio::ApplicationFlags::empty() };
    let application = adw::Application::builder().application_id(APP_ID).flags(flags).build();
    application.connect_startup(|_| {
        // GTK's Windows input-method context trips over its own message filter
        // (critical warnings, then a crash in gobject once a call starts), so
        // use GTK's built-in one; it still handles dead keys and compose, and
        // typed.rs what isn't typed with keys.
        #[cfg(windows)]
        if std::env::var_os("GTK_IM_MODULE").is_none()
            && let Some(settings) = gtk::Settings::default()
        {
            settings.set_gtk_im_module(Some("gtk-im-context-simple"));
            typed::start();
        }
        #[cfg(windows)]
        {
            fonts::larger_text();
            fonts::mend_emoji();
        }
        style::load();
        #[cfg(unix)]
        quit_when_told();
        media::get_ready();
    });
    application.connect_activate(move |application| ui::activate(application, profile.clone(), background.take()));
    let code = application.run_with_args::<&str>(&[]);
    files::forget_opened();
    if let Some(arguments) = *START_OVER.lock().expect("start over lock") {
        // This copy mustn't be found running.
        #[cfg(windows)]
        one_copy::release();
        // Where it can, as this same process: systemd ends what a service
        // started when the service itself is over.
        #[cfg(unix)]
        let started = program().and_then(|program| {
            Err::<(), _>(std::os::unix::process::CommandExt::exec(std::process::Command::new(program).args(arguments)))
        });
        #[cfg(not(unix))]
        let started = program().and_then(|program| std::process::Command::new(program).args(arguments).spawn());
        if let Err(error) = started {
            tracing::warn!("couldn't start again: {error}");
        }
    }
    code
}
