//! Listing what Windows can share: the screens, and the windows a person
//! would recognise (visible, titled, not tool windows or hidden apps).

use windows_sys::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, RECT},
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO},
        },
        System::Threading::{
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
        },
        UI::WindowsAndMessaging::{
            EnumWindows, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW,
            GetWindowThreadProcessId, IsIconic, IsWindowVisible, MONITORINFOF_PRIMARY, WS_EX_TOOLWINDOW,
        },
    },
    core::BOOL,
};

pub struct Monitor {
    /// The HMONITOR, as d3d11screencapturesrc's monitor-handle wants it.
    pub handle: u64,
    pub width: i32,
    pub height: i32,
    pub primary: bool,
}

pub struct Window {
    /// The HWND, as d3d11screencapturesrc's window-handle wants it.
    pub handle: u64,
    pub title: String,
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, found: LPARAM) -> BOOL {
        // SAFETY: `found` is the Vec passed below, alive for the whole enumeration.
        let found = unsafe { &mut *(found as *mut Vec<Monitor>) };
        let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
        info.cbSize = size_of::<MONITORINFO>() as u32;
        // SAFETY: `info` is a properly sized MONITORINFO.
        if unsafe { GetMonitorInfoW(monitor, &mut info) } != 0 {
            let area = info.rcMonitor;
            found.push(Monitor {
                handle: monitor as u64,
                width: area.right - area.left,
                height: area.bottom - area.top,
                primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
            });
        }
        1
    }
    let mut found: Vec<Monitor> = Vec::new();
    // SAFETY: the callback only touches `found`, which outlives the call.
    unsafe { EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(each), &mut found as *mut _ as LPARAM) };
    // The main screen first.
    found.sort_by_key(|monitor| !monitor.primary);
    found
}

/// Top-level windows worth offering, leaving out this process's own.
pub fn windows() -> Vec<Window> {
    unsafe extern "system" fn each(window: HWND, found: LPARAM) -> BOOL {
        // SAFETY: `found` is the Vec passed below, alive for the whole enumeration.
        let found = unsafe { &mut *(found as *mut Vec<Window>) };
        // SAFETY: plain queries on a window handle Windows just gave us.
        unsafe {
            if IsWindowVisible(window) == 0 || !GetWindow(window, GW_OWNER).is_null() {
                return 1;
            }
            if GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0 {
                return 1;
            }
            // Store apps that are suspended, and windows on other virtual desktops.
            let mut cloaked = 0u32;
            DwmGetWindowAttribute(
                window,
                DWMWA_CLOAKED as u32,
                &mut cloaked as *mut u32 as *mut _,
                size_of::<u32>() as u32,
            );
            if cloaked != 0 {
                return 1;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(window, &mut pid);
            if pid == std::process::id() {
                return 1;
            }
            let length = GetWindowTextLengthW(window);
            if length <= 0 {
                return 1;
            }
            let mut text = vec![0u16; length as usize + 1];
            let copied = GetWindowTextW(window, text.as_mut_ptr(), text.len() as i32);
            let title = String::from_utf16_lossy(&text[..copied.max(0) as usize]);
            if !title.trim().is_empty() && title != "Program Manager" {
                found.push(Window { handle: window as u64, title });
            }
        }
        1
    }
    let mut found: Vec<Window> = Vec::new();
    // SAFETY: the callback only touches `found`, which outlives the call.
    unsafe { EnumWindows(Some(each), &mut found as *mut _ as LPARAM) };
    found
}

/// How big a window is as its capture sees it: without the invisible edges to
/// drag it by. `None` while it's minimised, or gone.
pub fn window_size(handle: u64) -> Option<(u32, u32)> {
    let mut area = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: plain queries, with room for a RECT; a stale handle just fails.
    let found = unsafe {
        IsIconic(handle as HWND) == 0
            && DwmGetWindowAttribute(
                handle as HWND,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                &mut area as *mut RECT as *mut _,
                size_of::<RECT>() as u32,
            ) == 0
    };
    found.then_some(((area.right - area.left) as u32, (area.bottom - area.top) as u32))
}

/// The process whose sound goes with a shared window: the one that owns it.
/// `None` for a Store app, whose window belongs to ApplicationFrameHost while
/// the app itself runs (and plays) in another process.
pub fn window_process(handle: u64) -> Option<u32> {
    let mut pid = 0u32;
    // SAFETY: a plain query; a stale handle just gives 0.
    unsafe { GetWindowThreadProcessId(handle as HWND, &mut pid) };
    if pid == 0 {
        return None;
    }
    let name = process_name(pid).unwrap_or_default();
    (!name.eq_ignore_ascii_case("ApplicationFrameHost.exe")).then_some(pid)
}

fn process_name(pid: u32) -> Option<String> {
    // SAFETY: the handle is checked and closed; the buffer's length is passed.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut path = [0u16; 1024];
        let mut length = path.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, path.as_mut_ptr(), &mut length);
        CloseHandle(process);
        if ok == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&path[..length as usize]);
        path.rsplit('\\').next().map(str::to_owned)
    }
}
