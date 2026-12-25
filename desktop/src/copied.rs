//! Files copied in Windows' Explorer. GTK knows they're on the clipboard but
//! can't read them ("No compatible transfer format found").

use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf, time::Duration};

use windows_sys::Win32::{
    System::{
        DataExchange::{CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard},
        Ole::CF_HDROP,
    },
    UI::Shell::DragQueryFileW,
};

/// Whether there are any.
pub fn any() -> bool {
    // SAFETY: it only asks.
    unsafe { IsClipboardFormatAvailable(CF_HDROP.into()) != 0 }
}

pub fn files() -> Vec<PathBuf> {
    let mut files = Vec::new();
    // Another program (or GTK) may be looking at the clipboard just now.
    // SAFETY: what's on the clipboard stays there while it's open, and names
    // are read into room for as much as they're said to take.
    unsafe {
        if !(0..20).any(|_| {
            OpenClipboard(std::ptr::null_mut()) != 0 || {
                std::thread::sleep(Duration::from_millis(10));
                false
            }
        }) {
            tracing::info!("the clipboard is in use");
            return files;
        }
        let list = GetClipboardData(CF_HDROP.into());
        if !list.is_null() {
            for index in 0..DragQueryFileW(list, u32::MAX, std::ptr::null_mut(), 0) {
                let length = DragQueryFileW(list, index, std::ptr::null_mut(), 0);
                let mut name = vec![0; length as usize + 1];
                let written = DragQueryFileW(list, index, name.as_mut_ptr(), length + 1);
                files.push(OsString::from_wide(&name[..written as usize]).into());
            }
        }
        CloseClipboard();
    }
    files
}
