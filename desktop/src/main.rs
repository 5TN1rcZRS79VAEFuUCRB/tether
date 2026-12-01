//! Tether for the desktop: GTK 4 and libadwaita on top of tether-core.

// No console window behind the app in Windows release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod call;
mod conversation;
mod dialogs;
mod keystore;
mod onboarding;
mod rt;
mod style;
mod ui;
mod voice;

use adw::prelude::*;
use gtk::{gio, glib};

pub const APP_ID: &str = "xyz._3500000.Tether";
pub const DEFAULT_SERVER: &str = "https://t.3500000.xyz";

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

fn main() -> glib::ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn,tether=info".into()),
        )
        .init();
    #[cfg(windows)]
    set_windows_app_id();
    // TETHER_PROFILE runs a separate account (for testing several on one machine).
    let profile = std::env::var("TETHER_PROFILE").ok().filter(|profile| !profile.is_empty());
    let flags = if profile.is_some() { gio::ApplicationFlags::NON_UNIQUE } else { gio::ApplicationFlags::empty() };
    let application = adw::Application::builder().application_id(APP_ID).flags(flags).build();
    application.connect_startup(|_| {
        // GTK's Windows input-method context trips over its own message filter
        // (critical warnings, then a crash in gobject once a call starts), so
        // use GTK's built-in one; it still handles dead keys and compose.
        if cfg!(windows)
            && std::env::var_os("GTK_IM_MODULE").is_none()
            && let Some(settings) = gtk::Settings::default()
        {
            settings.set_gtk_im_module(Some("gtk-im-context-simple"));
        }
        style::load();
    });
    application.connect_activate(move |application| ui::activate(application, profile.clone()));
    application.run_with_args::<&str>(&[])
}
