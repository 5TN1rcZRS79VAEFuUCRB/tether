//! Windows keeps the icons it has seen, and would go on showing the one a
//! program had before, on the taskbar and the desktop, until the next login or
//! longer. When an update brings another, the installer has the new Tether tell
//! it (windows/tether.iss): nothing changes when a 32-bit program such as the
//! installer does. The Start menu only looks again at the next login.

use windows_sys::Win32::UI::Shell::{
    SHCNE_ASSOCCHANGED, SHCNE_UPDATEITEM, SHCNF_FLUSH, SHCNF_IDLIST, SHCNF_PATHW, SHChangeNotify,
};

pub const ARGUMENT: &str = "--new-icon";

/// Windows forgets all the icons it has kept (the desktop flickers once), and
/// what's pinned to the taskbar looks for its own again.
pub fn look_again() {
    use std::os::windows::ffi::OsStrExt;
    // SAFETY: no items, which is what this event wants.
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST | SHCNF_FLUSH, std::ptr::null(), std::ptr::null())
    };
    for link in pinned() {
        let link: Vec<u16> = link.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: a NUL-terminated UTF-16 path that outlives the call, which
        // returns once everybody has been told.
        unsafe {
            SHChangeNotify(SHCNE_UPDATEITEM as i32, SHCNF_PATHW | SHCNF_FLUSH, link.as_ptr().cast(), std::ptr::null())
        };
    }
}

/// Tether's shortcuts on the taskbar.
fn pinned() -> Vec<std::path::PathBuf> {
    let Some(settings) = std::env::var_os("APPDATA") else { return Vec::new() };
    let folder = std::path::Path::new(&settings).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
    let Ok(links) = std::fs::read_dir(folder) else { return Vec::new() };
    let ours = |link: &std::path::PathBuf| {
        link.file_name().is_some_and(|name| name.to_string_lossy().to_lowercase().contains("tether"))
    };
    links.flatten().map(|link| link.path()).filter(ours).collect()
}
