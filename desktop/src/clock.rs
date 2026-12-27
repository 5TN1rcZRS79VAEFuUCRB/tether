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

/// How many midnights lie between the two (0: the same day).
pub fn days_ago(time: &gtk::glib::DateTime, now: &gtk::glib::DateTime) -> i64 {
    let midnight = |at: &glib::DateTime| {
        glib::DateTime::from_utc(at.year(), at.month(), at.day_of_month(), 0, 0, 0.0).map_or(0, |day| day.to_unix())
    };
    (midnight(now) - midnight(time)) / 86_400
}

/// Which day it is, to notice when another has begun.
pub fn today() -> (i32, i32) {
    glib::DateTime::now_local().map_or((0, 0), |now| (now.year(), now.day_of_year()))
}

/// For the list of devices: "Last used today", "Last used Mon".
pub fn last_used(milliseconds: i64) -> String {
    let days = match (glib::DateTime::from_unix_local(milliseconds / 1000), glib::DateTime::now_local()) {
        (Ok(at), Ok(now)) => days_ago(&at, &now),
        _ => 2,
    };
    match days {
        ..=0 => "Last used today".into(),
        1 => "Last used yesterday".into(),
        _ => format!("Last used {}", brief(milliseconds)),
    }
}

/// When something happened, as briefly as a list has room for: the time
/// today, then "Yesterday", "Mon", "Dec 3", "3/12/25".
pub fn brief(milliseconds: i64) -> String {
    let (Ok(at), Ok(now)) = (glib::DateTime::from_unix_local(milliseconds / 1000), glib::DateTime::now_local()) else {
        return String::new();
    };
    let format = match days_ago(&at, &now) {
        ..=0 => return time(&at),
        1 => return "Yesterday".into(),
        2..=6 => "%a",
        _ if at.year() == now.year() => "%b %-e",
        _ => "%x",
    };
    at.format(format).map(|text| text.to_string()).unwrap_or_default()
}

/// When something will be: "9:30 PM", "tomorrow, 9:30 PM", "Mon, 9:30 PM".
pub fn brief_ahead(milliseconds: i64) -> String {
    let (Ok(at), Ok(now)) = (glib::DateTime::from_unix_local(milliseconds / 1000), glib::DateTime::now_local()) else {
        return String::new();
    };
    let day = match days_ago(&now, &at) {
        ..=0 => return time(&at),
        1 => "tomorrow".to_owned(),
        2..=6 => at.format("%a").map(|day| day.to_string()).unwrap_or_default(),
        _ => at.format("%b %-e").map(|day| day.to_string()).unwrap_or_default(),
    };
    format!("{day}, {}", time(&at))
}

/// "Monday, December 21, 3:45 PM", with the year when it's another.
pub fn full(milliseconds: i64) -> String {
    let (Ok(at), Ok(now)) = (glib::DateTime::from_unix_local(milliseconds / 1000), glib::DateTime::now_local()) else {
        return String::new();
    };
    let format = if at.year() == now.year() { "%A, %B %-e" } else { "%A, %B %-e, %Y" };
    format!("{}, {}", at.format(format).map(|day| day.to_string()).unwrap_or_default(), time(&at))
}

/// Now, in milliseconds since 1970, like message times.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_are_counted_by_midnights() {
        let at = |day, hour, minute| glib::DateTime::from_utc(2026, 12, day, hour, minute, 0.0).unwrap();
        assert_eq!(days_ago(&at(23, 0, 1), &at(23, 23, 59)), 0);
        assert_eq!(days_ago(&at(22, 23, 59), &at(23, 0, 1)), 1);
        assert_eq!(days_ago(&at(16, 12, 0), &at(23, 1, 0)), 7);
    }
}
