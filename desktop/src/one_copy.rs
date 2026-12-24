//! One copy of Tether per account on Windows.
//!
//! On Linux GApplication finds a running Tether over the session bus and
//! hands it the start. Windows has no session bus, so every start ran another
//! full copy on the same account and database: more tray icons, and a copy
//! that wasn't in your call could start another one. A named mutex tells
//! whether a copy is running; a named event asks it to show its window.

use std::sync::atomic::{AtomicUsize, Ordering};

use gtk::{gio, glib, prelude::*};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent, WaitForSingleObject,
};

/// The mutex, while this is the only copy.
static HELD: AtomicUsize = AtomicUsize::new(0);

/// Let another copy start before this one is gone.
pub fn release() {
    let held = HELD.swap(0, Ordering::Relaxed);
    if held != 0 {
        // SAFETY: a handle of ours, closed only once.
        unsafe { CloseHandle(held as _) };
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Whether this is the only copy for `name`. If another copy runs, it's
/// asked to show its window, unless this start was the one at login.
pub fn claim(name: &str, background: bool) -> bool {
    let mutex = wide(&format!("Local\\{name}"));
    let event = wide(&format!("Local\\{name}.show"));
    // SAFETY: NUL-terminated UTF-16 names that outlive the calls; handles
    // are checked before use.
    unsafe {
        let held = CreateMutexW(std::ptr::null(), 0, mutex.as_ptr());
        if held.is_null() {
            tracing::warn!("couldn't check for another copy of Tether");
            return true;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(held);
            if !background {
                let show = OpenEventW(EVENT_MODIFY_STATE, 0, event.as_ptr());
                if !show.is_null() {
                    SetEvent(show);
                    CloseHandle(show);
                }
            }
            return false;
        }
        // The mutex stays held until this copy exits.
        HELD.store(held as usize, Ordering::Relaxed);
        let show = CreateEventW(std::ptr::null(), 0, 0, event.as_ptr());
        if show.is_null() {
            return true;
        }
        // A handle is a plain number that any thread may wait on.
        let show = show as usize;
        std::thread::spawn(move || {
            while WaitForSingleObject(show as _, INFINITE) == WAIT_OBJECT_0 {
                glib::MainContext::default().invoke(|| {
                    if let Some(application) = gio::Application::default() {
                        application.activate();
                    }
                });
            }
        });
    }
    true
}
