//! Windows' hot keys. They belong to a hidden window on the GTK thread, whose
//! main loop delivers their messages (as with the tray's).

use std::{cell::RefCell, collections::HashMap, ptr::null_mut};

use gtk::gdk;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Input::KeyboardAndMouse::{
            MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey,
        },
        WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, HWND_MESSAGE, RegisterClassW, WM_HOTKEY, WNDCLASSW,
        },
    },
};

use super::{ACTIONS, Press, settings, virtual_key};

pub const ASKED_HERE: bool = true;
/// As GTK writes them.
const FIRST: [&str; 2] = ["<Control><Alt>m", "<Shift><Control><Alt>m"];
pub const NOT_HERE: &str = "Windows didn't allow it";

thread_local! {
    static PRESSED: RefCell<Option<async_channel::Sender<Press>>> = const { RefCell::new(None) };
}

/// The keys go back when this is dropped.
pub struct Held {
    window: HWND,
}

/// Take the keys that were chosen; what's pressed goes to `pressed`.
pub fn hold(pressed: async_channel::Sender<Press>) -> Held {
    PRESSED.with(|slot| *slot.borrow_mut() = Some(pressed));
    let class: Vec<u16> = "TetherKeys".encode_utf16().chain([0]).collect();
    // SAFETY: the name is NUL-terminated and outlives the calls; making the
    // class again for the next call does nothing.
    let window = unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let mut description: WNDCLASSW = std::mem::zeroed();
        description.lpfnWndProc = Some(window_proc);
        description.hInstance = instance;
        description.lpszClassName = class.as_ptr();
        RegisterClassW(&description);
        let name = class.as_ptr();
        CreateWindowExW(0, name, name, 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), instance, std::ptr::null())
    };
    if window.is_null() {
        tracing::warn!("couldn't make a window for the keys that work everywhere");
        return Held { window };
    }
    let settings = settings();
    for (id, action) in ACTIONS.iter().enumerate() {
        let Some(keys) = settings.keys.get(action.name) else { continue };
        let taken = register(window, id as i32, keys);
        tracing::info!(taken, "the keys to {} from anywhere", action.name);
    }
    Held { window }
}

impl Drop for Held {
    fn drop(&mut self) {
        PRESSED.with(|slot| slot.take());
        if !self.window.is_null() {
            // SAFETY: a window of ours, on its own thread. Keys that weren't
            // registered are none to unregister.
            unsafe {
                for id in 0..ACTIONS.len() {
                    UnregisterHotKey(self.window, id as i32);
                }
                DestroyWindow(self.window);
            }
        }
    }
}

/// Those there were, or the ones to begin with.
pub async fn choose() -> anyhow::Result<Option<HashMap<String, String>>> {
    let before = settings().keys;
    let keys = ACTIONS.iter().zip(FIRST).map(|(action, first)| {
        let keys = before.get(action.name).cloned().unwrap_or_else(|| first.to_owned());
        (action.name.to_owned(), keys)
    });
    Ok(Some(keys.collect()))
}

/// Whether another program has these keys already.
pub fn taken(keys: &str) -> bool {
    /// None of `ACTIONS`' numbers.
    const TRYING: i32 = 100;
    if !register(null_mut(), TRYING, keys) {
        return true;
    }
    // SAFETY: the one just registered, by this thread.
    unsafe { UnregisterHotKey(null_mut(), TRYING) };
    false
}

pub fn said(keys: &str) -> String {
    gtk::accelerator_parse(keys).map(|(key, held)| gtk::accelerator_get_label(key, held).into()).unwrap_or_default()
}

fn register(window: HWND, id: i32, keys: &str) -> bool {
    let Some((key, held)) = gtk::accelerator_parse(keys) else { return false };
    let Some(number) = virtual_key(key) else { return false };
    let mut modifiers = MOD_NOREPEAT;
    for (modifier, windows) in [
        (gdk::ModifierType::CONTROL_MASK, MOD_CONTROL),
        (gdk::ModifierType::ALT_MASK, MOD_ALT),
        (gdk::ModifierType::SHIFT_MASK, MOD_SHIFT),
        (gdk::ModifierType::SUPER_MASK, MOD_WIN),
    ] {
        if held.contains(modifier) {
            modifiers |= windows;
        }
    }
    // SAFETY: `window` is ours or none, and only numbers are handed over.
    unsafe { RegisterHotKey(window, id, modifiers, number) != 0 }
}

unsafe extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == WM_HOTKEY {
        if let Some(action) = ACTIONS.get(wparam) {
            PRESSED.with(|slot| {
                if let Some(pressed) = slot.borrow().as_ref() {
                    let _ = pressed.try_send(action.press);
                }
            });
        }
        return 0;
    }
    // SAFETY: as it came.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
