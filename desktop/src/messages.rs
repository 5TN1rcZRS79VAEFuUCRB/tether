//! What Windows tells GTK's windows, for the few things GTK does nothing with.

use std::ffi::{c_int, c_void};

use gtk::{gdk, prelude::*};
use windows_sys::Win32::UI::WindowsAndMessaging::MSG;

type Listener = Box<dyn Fn(&MSG) -> Option<isize>>;

unsafe extern "C" {
    /// In GTK itself.
    fn gdk_win32_display_add_filter(
        display: *mut gdk::ffi::GdkDisplay,
        filter: unsafe extern "C" fn(*mut gdk::ffi::GdkDisplay, *mut MSG, *mut c_int, *mut c_void) -> c_int,
        data: *mut c_void,
    );
}

/// Hears each message to a window of ours before GTK does, for as long as
/// Tether runs. An answer to it keeps it from GTK.
pub fn listen(listener: impl Fn(&MSG) -> Option<isize> + 'static) {
    let Some(display) = gdk::Display::default() else { return };
    let listener: Listener = Box::new(listener);
    let listener = Box::into_raw(Box::new(listener));
    // SAFETY: the display lives as long as the program, and so does the
    // listener. Both are only used on this thread.
    unsafe { gdk_win32_display_add_filter(display.as_ptr(), hear, listener.cast()) };
}

unsafe extern "C" fn hear(
    _display: *mut gdk::ffi::GdkDisplay,
    message: *mut MSG,
    answer: *mut c_int,
    listener: *mut c_void,
) -> c_int {
    // SAFETY: GDK gives a message and a place for the answer; the listener is
    // the one from above.
    let (listener, message) = unsafe { (&*listener.cast::<Listener>(), &*message) };
    match listener(message) {
        Some(answered) => {
            unsafe { *answer = answered as c_int };
            1
        }
        None => 0,
    }
}
