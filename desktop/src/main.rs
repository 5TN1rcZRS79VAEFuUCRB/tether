//! Tether for the desktop: GTK 4 and libadwaita on top of tether-core.

mod call;
mod conversation;
mod dialogs;
mod keystore;
mod onboarding;
mod rt;
mod style;
mod ui;

use adw::prelude::*;
use gtk::{gio, glib};

pub const APP_ID: &str = "xyz._3500000.Tether";
pub const DEFAULT_SERVER: &str = "https://t.3500000.xyz";

pub fn platform() -> &'static str {
    if cfg!(windows) { "windows" } else { "linux" }
}

fn main() -> glib::ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn,tether=info".into()),
        )
        .init();
    // TETHER_PROFILE runs a separate account (for testing several on one machine).
    let profile = std::env::var("TETHER_PROFILE").ok().filter(|profile| !profile.is_empty());
    let flags = if profile.is_some() { gio::ApplicationFlags::NON_UNIQUE } else { gio::ApplicationFlags::empty() };
    let application = adw::Application::builder().application_id(APP_ID).flags(flags).build();
    application.connect_startup(|_| style::load());
    application.connect_activate(move |application| ui::activate(application, profile.clone()));
    application.run_with_args::<&str>(&[])
}
