//! Listing what Windows can share: the screens, and the windows a person
//! would recognise (visible, titled, not tool windows or hidden apps). And
//! what there is to know about them while they're shared.

use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_UNKNOWN,
            Direct3D11::{D3D11_CREATE_DEVICE_FLAG, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device},
            Dxgi::{
                CreateDXGIFactory1, DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
                IDXGIAdapter, IDXGIFactory1, IDXGIOutput1,
            },
        },
    },
    core::Interface,
};
use windows_sys::{
    Wdk::Graphics::Direct3D::{
        D3DKMT_CHECKVIDPNEXCLUSIVEOWNERSHIP, D3DKMT_CLOSEADAPTER, D3DKMT_OPENADAPTERFROMGDIDISPLAYNAME,
        D3DKMTCheckVidPnExclusiveOwnership, D3DKMTCloseAdapter, D3DKMTOpenAdapterFromGdiDisplayName,
    },
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT, STATUS_GRAPHICS_PRESENT_OCCLUDED},
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Gdi::{
                EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONULL, MONITORINFO,
                MONITORINFOEXW, MonitorFromWindow,
            },
        },
        System::Threading::{
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
        },
        UI::WindowsAndMessaging::{
            EnumWindows, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect,
            GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible,
            MONITORINFOF_PRIMARY, SW_RESTORE, SetForegroundWindow, ShowWindowAsync, WINDOWPLACEMENT, WS_EX_TOOLWINDOW,
            WindowFromPoint,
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
    // The one that was used last comes first. But a game in full screen goes to
    // the taskbar, behind all others, when someone turns to Tether to share it.
    let screens = monitors();
    found.sort_by_key(|window| !screens.iter().any(|screen| will_fill(window.handle, screen)));
    found
}

/// Whether a minimised window will fill a screen when it's back.
fn will_fill(window: u64, screen: &Monitor) -> bool {
    let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    // SAFETY: `placement` says that it has room for a WINDOWPLACEMENT; a stale handle just fails.
    let known = is_minimised(window) && unsafe { GetWindowPlacement(window as HWND, &mut placement) } != 0;
    let area = placement.rcNormalPosition;
    known && area.right - area.left >= screen.width && area.bottom - area.top >= screen.height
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

/// Whether there's still such a window.
pub fn exists(window: u64) -> bool {
    // SAFETY: a plain query, made for handles that may be stale.
    unsafe { IsWindow(window as HWND) != 0 }
}

pub fn is_minimised(window: u64) -> bool {
    // SAFETY: a plain query; a stale handle just gives false.
    unsafe { IsIconic(window as HWND) != 0 }
}

/// Gets a window back from the taskbar, as a click there does.
pub fn bring_back(window: u64) {
    // SAFETY: nothing but requests; with a stale handle they fail.
    unsafe {
        ShowWindowAsync(window as HWND, SW_RESTORE);
        SetForegroundWindow(window as HWND);
    }
}

/// The screen that a window fills from edge to edge, if it's on top there.
pub fn filled_by(window: u64) -> Option<u64> {
    let mut area = RECT::default();
    // SAFETY: plain queries, with room for what they give; a stale handle just fails.
    unsafe {
        let monitor = MonitorFromWindow(window as HWND, MONITOR_DEFAULTTONULL);
        let screen = monitor_info(monitor)?.monitorInfo.rcMonitor;
        if GetWindowRect(window as HWND, &mut area) == 0
            || area.left > screen.left
            || area.top > screen.top
            || area.right < screen.right
            || area.bottom < screen.bottom
        {
            return None;
        }
        let middle = POINT { x: (screen.left + screen.right) / 2, y: (screen.top + screen.bottom) / 2 };
        let owner = process_of(window)?;
        (process_of(WindowFromPoint(middle) as u64) == Some(owner)).then_some(monitor as u64)
    }
}

fn monitor_info(monitor: HMONITOR) -> Option<MONITORINFOEXW> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: `info` says that it has room for a MONITORINFOEXW.
    let known = !monitor.is_null() && unsafe { GetMonitorInfoW(monitor, (&raw mut info).cast()) } != 0;
    known.then_some(info)
}

/// Whether a program has this screen to itself, as games can: its pictures go
/// to the screen without Windows, which puts nothing else there and has no
/// pictures of the program's window.
pub fn is_taken(monitor: u64) -> bool {
    let Some(info) = monitor_info(monitor as HMONITOR) else { return false };
    let mut screen = D3DKMT_OPENADAPTERFROMGDIDISPLAYNAME { DeviceName: info.szDevice, ..Default::default() };
    // SAFETY: plain queries; what's opened is closed.
    unsafe {
        if D3DKMTOpenAdapterFromGdiDisplayName(&mut screen) != 0 {
            return false;
        }
        let source =
            D3DKMT_CHECKVIDPNEXCLUSIVEOWNERSHIP { hAdapter: screen.hAdapter, VidPnSourceId: screen.VidPnSourceId };
        let status = D3DKMTCheckVidPnExclusiveOwnership(&source);
        D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: screen.hAdapter });
        status == STATUS_GRAPHICS_PRESENT_OCCLUDED
    }
}

/// How long Windows may take to settle when a game takes the screen, and how
/// long a copy must last to be sure that it does.
const SETTLES: Duration = Duration::from_secs(2);
const LASTS: Duration = Duration::from_millis(400);

/// Whether this Windows can hide what's on a screen from every program. So it
/// is since Windows 11 24H2 while a game has the screen to itself through
/// OpenGL (<https://github.com/obsproject/obs-studio/issues/14021>).
pub fn windows_hides() -> bool {
    static HIDES: OnceLock<bool> = OnceLock::new();
    *HIDES.get_or_init(|| crate::style::windows_build() >= 26100)
}

/// Whether it's hidden now: Windows takes every copy of the screen back as
/// soon as it has given it. Can take a moment.
///
/// Only while this process doesn't capture the screen: it can have one copy.
pub fn is_hidden(monitor: u64) -> bool {
    if !windows_hides() {
        return false;
    }
    if std::env::var_os("TETHER_TEST_HIDDEN").is_some() {
        return true;
    }
    keeps_losing(monitor).unwrap_or_else(|error| {
        tracing::info!("couldn't try to copy the screen: {error}");
        false
    })
}

fn keeps_losing(monitor: u64) -> windows::core::Result<bool> {
    // SAFETY: Direct3D's own ways, on objects that live as long as they're used.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        let adapters = (0..).map_while(|number| factory.EnumAdapters1(number).ok());
        let mut outputs = adapters.flat_map(|adapter| (0..).map_while(move |number| adapter.EnumOutputs(number).ok()));
        let Some(output) = outputs.find(|output| output.GetDesc().is_ok_and(|desc| desc.Monitor.0 as u64 == monitor))
        else {
            return Ok(false);
        };
        let mut device: Option<ID3D11Device> = None;
        D3D11CreateDevice(
            &output.GetParent::<IDXGIAdapter>()?,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_FLAG(0),
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
        let (output, device) = (output.cast::<IDXGIOutput1>()?, device.ok_or(windows::core::Error::empty())?);
        let (started, mut lost) = (Instant::now(), 0);
        while started.elapsed() < SETTLES {
            let copy = output.DuplicateOutput(&device);
            let made = Instant::now();
            if let Ok(copy) = &copy {
                loop {
                    let (mut info, mut picture) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
                    match copy.AcquireNextFrame(50, &mut info, &mut picture) {
                        Ok(()) => copy.ReleaseFrame()?,
                        Err(error) if error.code() == DXGI_ERROR_WAIT_TIMEOUT => {}
                        Err(error) => {
                            lost += u32::from(error.code() == DXGI_ERROR_ACCESS_LOST);
                            break;
                        }
                    }
                    if made.elapsed() >= LASTS {
                        return Ok(false);
                    }
                }
            }
            std::thread::sleep(LASTS / 4);
        }
        Ok(lost > 4)
    }
}

/// The process whose sound goes with a shared window: the one that owns it.
/// `None` for a Store app, whose window belongs to ApplicationFrameHost while
/// the app itself runs (and plays) in another process.
pub fn window_process(handle: u64) -> Option<u32> {
    let pid = process_of(handle)?;
    let name = process_name(pid).unwrap_or_default();
    (!name.eq_ignore_ascii_case("ApplicationFrameHost.exe")).then_some(pid)
}

fn process_of(window: u64) -> Option<u32> {
    let mut pid = 0u32;
    // SAFETY: a plain query; a stale handle just gives 0.
    unsafe { GetWindowThreadProcessId(window as HWND, &mut pid) };
    (pid != 0).then_some(pid)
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
