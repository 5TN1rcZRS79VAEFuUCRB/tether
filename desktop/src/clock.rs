//! Times the way the computer shows them: "3:45 PM", or "15:45" where the
//! computer is set to a 24-hour clock.

use std::sync::OnceLock;

use gtk::glib;

/// Whether this computer reads the time on a 12-hour clock.
pub fn twelve_hour() -> bool {
    static TWELVE: OnceLock<bool> = OnceLock::new();
    *TWELVE.get_or_init(|| {
        #[cfg(windows)]
        {
            windows_time_format().is_none_or(|format| !format.contains('H'))
        }
        #[cfg(not(windows))]
        {
            // GNOME's clock setting, when someone chose it; otherwise the
            // language's custom (AM/PM if it has them).
            gnome_clock().unwrap_or_else(|| {
                glib::DateTime::now_local()
                    .ok()
                    .and_then(|now| now.format("%p").ok())
                    .is_some_and(|am_pm| !am_pm.is_empty())
            })
        }
    })
}

/// "3:45 PM" or "15:45".
pub fn time(time: &glib::DateTime) -> String {
    let format = if twelve_hour() { "%-l:%M %p" } else { "%H:%M" };
    time.format(format).map(|text| text.trim().to_string()).unwrap_or_default()
}

#[cfg(not(windows))]
fn gnome_clock() -> Option<bool> {
    use gtk::{gio, prelude::*};
    let schema = gio::SettingsSchemaSource::default()?.lookup("org.gnome.desktop.interface", true)?;
    if !schema.has_key("clock-format") {
        return None;
    }
    let settings = gio::Settings::new("org.gnome.desktop.interface");
    settings.user_value("clock-format")?;
    Some(settings.string("clock-format") != "24h")
}

#[cfg(windows)]
fn windows_time_format() -> Option<String> {
    use windows_sys::Win32::Globalization::{GetLocaleInfoEx, LOCALE_STIMEFORMAT};
    let mut buffer = [0u16; 80];
    // SAFETY: a null locale name means the user's; the buffer and its length match.
    let written =
        unsafe { GetLocaleInfoEx(std::ptr::null(), LOCALE_STIMEFORMAT, buffer.as_mut_ptr(), buffer.len() as i32) };
    (written > 0).then(|| String::from_utf16_lossy(&buffer[..written as usize - 1]))
}
