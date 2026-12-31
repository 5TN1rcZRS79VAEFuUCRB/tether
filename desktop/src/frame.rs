//! Windows' own frame around Tether's window, instead of the one GTK would
//! draw. That makes it a window like any other there: half the screen when
//! it's dragged to an edge or sent there with Win and an arrow, the choice of
//! layouts over the maximise button, the menu on Alt+Space, and Windows'
//! shadow and corners. Only the title bar in it stays Tether's.

use std::{
    cell::{Cell, RefCell},
    ptr::null_mut,
    rc::Rc,
};

use gtk::{gdk, glib, prelude::*};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::{
        Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
        Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromRect,
            MonitorFromWindow, ScreenToClient,
        },
    },
    System::{
        LibraryLoader::{GetModuleHandleW, GetProcAddress},
        Threading::GetCurrentThreadId,
    },
    UI::{
        Input::KeyboardAndMouse::{TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent},
        Shell::{ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETAUTOHIDEBAREX, APPBARDATA, SHAppBarMessage},
        WindowsAndMessaging::*,
    },
};
use windows_sys::{core::PCWSTR, w};

/// Where the window is and how big what's in it is, while it has neither the
/// whole screen nor half of it.
pub struct Place {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// The window keeps its frame under this name.
const FRAME: PCWSTR = w!("Tether.Frame");

struct Frame {
    window: glib::WeakRef<gtk::Window>,
    /// What gets the messages after this.
    gtk: Cell<WNDPROC>,
    /// How wide Windows' frame is left, right and below. Above there's none.
    edge: Cell<i32>,
    /// Where to open the first time.
    opens_at: Cell<Option<(i32, i32)>>,
    shown: Cell<bool>,
    /// GTK is about to show it, and finds a place for it. It has one.
    has_place: Rc<Cell<bool>>,
    /// The last thing GTK did was to give it a size.
    sized: Cell<bool>,
    refuses: Cell<HHOOK>,
    /// The maximise button, while the pointer's on it: Windows has it then,
    /// not GTK.
    under: RefCell<Option<gtk::Widget>>,
    /// The pointer was inside last, where GTK hears of it, not in the title
    /// bar.
    inside: Cell<bool>,
}

/// Before the window is shown for the first time.
pub fn start(window: &impl IsA<gtk::Window>, opens_at: Option<(i32, i32)>) {
    let window: &gtk::Window = window.upcast_ref();
    // GTK draws no shadow then, and leaves the edges alone.
    window.set_decorated(false);
    window.add_css_class("windows-frame");
    window.connect_realize(move |window| {
        let Some(surface) = window.surface() else { return };
        let frame = Box::new(Frame {
            window: window.downgrade(),
            gtk: Cell::default(),
            edge: Cell::new(0),
            opens_at: Cell::new(opens_at.filter(|at| on_a_screen(*at))),
            shown: Cell::default(),
            has_place: Rc::default(),
            sized: Cell::default(),
            refuses: Cell::default(),
            under: RefCell::default(),
            inside: Cell::default(),
        });
        let handle = handle(&surface);
        let frame = Box::into_raw(frame);
        // SAFETY: the window is there and on this thread. It gives the frame
        // back when it goes.
        unsafe {
            if SetPropW(handle, FRAME, frame.cast()) == 0 {
                drop(Box::from_raw(frame));
                window.set_decorated(true);
                window.remove_css_class("windows-frame");
                return;
            }
            let gtk = GetWindowLongPtrW(handle, GWLP_WNDPROC);
            (*frame).gtk.set(std::mem::transmute::<isize, WNDPROC>(gtk));
            SetWindowLongPtrW(handle, GWLP_WNDPROC, messages as *const () as isize);
            (*frame).refuses.set(SetWindowsHookExW(WH_CBT, Some(refuse), null_mut(), GetCurrentThreadId()));
        }
        // What GTK took from the window is Windows' again.
        if let Some(toplevel) = surface.downcast_ref::<gdk::Toplevel>() {
            toplevel.set_decorated(true);
        }
        let style = adw::StyleManager::default();
        dark(handle, style.is_dark());
        style.connect_dark_notify(glib::clone!(
            #[weak]
            window,
            move |style| {
                if let Some(surface) = window.surface() {
                    dark(self::handle(&surface), style.is_dark());
                }
            }
        ));
    });
}

/// Where to open next time.
pub fn place(window: &impl IsA<gtk::Window>) -> Option<Place> {
    let window: &gtk::Window = window.upcast_ref();
    let surface = window.surface()?;
    let (handle, scale) = (handle(&surface), surface.scale());
    // SAFETY: Windows fills in structures of the size they say, and gives back
    // the frame it got, which is there as long as the window.
    unsafe {
        let frame: *const Frame = GetPropW(handle, FRAME).cast();
        let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..std::mem::zeroed() };
        if frame.is_null() || !framed(handle) || GetWindowPlacement(handle, &mut placement) == 0 {
            return None;
        }
        let edge = (*frame).edge.get();
        // Counted from the corner of what the taskbar leaves.
        let screen = screen(handle);
        let usual = placement.rcNormalPosition;
        Some(Place {
            x: usual.left + screen.rcWork.left - screen.rcMonitor.left,
            y: usual.top + screen.rcWork.top - screen.rcMonitor.top,
            width: (f64::from(usual.right - usual.left - 2 * edge) / scale).round() as i32,
            height: (f64::from(usual.bottom - usual.top - edge) / scale).round() as i32,
        })
    }
}

unsafe extern "C" {
    /// In GTK itself.
    fn gdk_win32_surface_get_handle(surface: *mut gdk::ffi::GdkSurface) -> HWND;
}

fn handle(surface: &gdk::Surface) -> HWND {
    // SAFETY: every surface here is one of Windows'.
    unsafe { gdk_win32_surface_get_handle(surface.as_ptr()) }
}

/// A click in the popover leaves the keyboard with the window it belongs to, as
/// on Linux. Windows would give it to the popover. Whatever is being written
/// counts as left then, so a list of names that only shows while it isn't would
/// be gone before one of them was clicked.
pub fn leave_keyboard(popover: &gtk::Popover) {
    popover.connect_realize(|popover| {
        let Some(window) = popover.surface().map(|surface| handle(&surface)) else { return };
        // SAFETY: it's a window of this thread, and what got its messages
        // until now still does.
        unsafe {
            if SetPropW(window, BEFORE, GetWindowLongPtrW(window, GWLP_WNDPROC) as *mut _) != 0 {
                SetWindowLongPtrW(window, GWLP_WNDPROC, without_keyboard as *const () as isize);
            }
        }
    });
}

/// What gets a popover's messages after this, under this name.
const BEFORE: PCWSTR = w!("Tether.Before");

unsafe extern "system" fn without_keyboard(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: Windows calls this with what belongs to the message, and there's
    // nothing else under that name.
    unsafe {
        let before: WNDPROC = std::mem::transmute(GetPropW(window, BEFORE));
        match message {
            WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
            WM_POINTERACTIVATE => return PA_NOACTIVATE as LRESULT,
            WM_NCDESTROY => {
                RemovePropW(window, BEFORE);
            }
            _ => {}
        }
        CallWindowProcW(before, window, message, wparam, lparam)
    }
}

/// The line around the window and its menu go with what's in it.
fn dark(window: HWND, dark: bool) {
    let dark = i32::from(dark);
    // SAFETY: it only reads the number. Older ones don't know it, and say so.
    unsafe {
        DwmSetWindowAttribute(
            window,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&raw const dark).cast(),
            size_of::<i32>() as u32,
        )
    };
}

/// A window there could be taken by its title bar: the screen it was on may
/// be gone.
fn on_a_screen((x, y): (i32, i32)) -> bool {
    let bar = RECT { left: x + 60, top: y + 10, right: x + 260, bottom: y + 40 };
    // SAFETY: it only reads the rectangle.
    unsafe { !MonitorFromRect(&bar, MONITOR_DEFAULTTONULL).is_null() }
}

/// The screen the window's on: all of it, and what the taskbar leaves.
fn screen(window: HWND) -> MONITORINFO {
    // SAFETY: Windows fills in a structure of the size it says.
    unsafe {
        let mut about = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..std::mem::zeroed() };
        GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut about);
        about
    }
}

/// It's an ordinary window now: nothing's on the whole screen, title bar and
/// all.
fn framed(window: HWND) -> bool {
    const FRAMED: u32 = WS_CAPTION | WS_THICKFRAME;
    // SAFETY: it's only asked.
    unsafe { GetWindowLongPtrW(window, GWL_STYLE) as u32 & FRAMED == FRAMED }
}

fn fills_screen(window: HWND) -> bool {
    // SAFETY: it's only asked.
    unsafe { IsZoomed(window) != 0 }
}

/// Windows put it beside others: half the screen, or a quarter.
fn arranged(window: HWND) -> bool {
    type IsWindowArranged = unsafe extern "system" fn(HWND) -> i32;
    // SAFETY: older ones lack it, which is looked at. It's only asked.
    unsafe {
        let user = GetModuleHandleW(w!("user32.dll"));
        GetProcAddress(user, windows_sys::s!("IsWindowArranged")).is_some_and(|ask| {
            let ask: IsWindowArranged = std::mem::transmute(ask);
            ask(window) != 0
        })
    }
}

/// A taskbar that hides comes back when the pointer is at its edge of the
/// screen, unless a window covers that.
fn leave_taskbar(window: HWND, rect: &mut RECT) {
    let whole = screen(window).rcMonitor;
    let hides = |edge: u32| {
        // SAFETY: Windows only reads the structure, of the size it says.
        unsafe {
            let mut about =
                APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, uEdge: edge, rc: whole, ..std::mem::zeroed() };
            SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &mut about) != 0
        }
    };
    const LEFT: i32 = 2;
    if hides(ABE_BOTTOM) {
        rect.bottom = rect.bottom.min(whole.bottom - LEFT);
    } else if hides(ABE_TOP) {
        rect.top = rect.top.max(whole.top + LEFT);
    } else if hides(ABE_LEFT) {
        rect.left = rect.left.max(whole.left + LEFT);
    } else if hides(ABE_RIGHT) {
        rect.right = rect.right.min(whole.right - LEFT);
    }
}

fn point(lparam: LPARAM) -> POINT {
    POINT { x: i32::from(lparam as i16), y: i32::from((lparam >> 16) as i16) }
}

impl Frame {
    /// How much bigger than its inside GTK takes the window to be, more than
    /// it is: it counts the title bar in that Windows would draw.
    fn too_much(&self, window: HWND) -> (i32, i32) {
        let mut around = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        // SAFETY: it's only asked, and there's a place for the answer.
        unsafe {
            let style = GetWindowLongPtrW(window, GWL_STYLE) as u32;
            AdjustWindowRectEx(&mut around, style, 0, GetWindowLongPtrW(window, GWL_EXSTYLE) as u32);
        }
        let edge = self.edge.get();
        let above = if fills_screen(window) { edge } else { 0 };
        (around.right - around.left - 2 * edge, around.bottom - around.top - edge - above)
    }

    /// What Tether has at a point of the screen, as Windows calls it: its
    /// title bar, the maximise button, or something of its own.
    fn at(&self, window: HWND, mut at: POINT) -> (u32, Option<gtk::Widget>) {
        let Some(gtk) = self.window.upgrade() else { return (HTCLIENT, None) };
        // SAFETY: there's a place for the answer.
        unsafe { ScreenToClient(window, &mut at) };
        let scale = gtk.surface().map_or(1.0, |surface| surface.scale());
        let (left, top) = gtk.surface_transform();
        let (x, y) = (f64::from(at.x) / scale - left, f64::from(at.y) / scale - top);
        let mut next = gtk.pick(x, y, gtk::PickFlags::DEFAULT);
        while let Some(widget) = next {
            if widget.is::<gtk::Button>() && widget.has_css_class("maximize") {
                return (HTMAXBUTTON, Some(widget));
            }
            // Something to press, or to write in.
            if widget.is_focusable() {
                break;
            }
            if widget.is::<gtk::WindowHandle>() {
                return (HTCAPTION, None);
            }
            next = widget.parent();
        }
        (HTCLIENT, None)
    }

    /// GTK would show the window where Windows had it first, with half the
    /// screen it had taken back from it. Shown before GTK gets to that, it's
    /// as it was.
    fn place_to_show(&self, window: HWND, to: &mut WINDOWPOS) {
        if self.shown.replace(true) {
            // SAFETY: the window is there, and this its thread.
            unsafe { ShowWindow(window, SW_SHOW) };
            to.flags |= SWP_NOMOVE;
            self.has_place.set(true);
        } else if let Some((x, y)) = self.opens_at.take() {
            (to.x, to.y) = (x, y);
            self.has_place.set(true);
        }
        let (gtk, has_place, refuses) = (self.window.clone(), self.has_place.clone(), !self.refuses.get().is_null());
        glib::idle_add_local_once(move || {
            has_place.set(false);
            // It keeps the whole screen: that's refused. But GTK would go on
            // taking it for the smallest the window can be.
            if let Some(window) = gtk.upgrade().filter(|window| refuses && window.is_maximized()) {
                window.unmaximize();
            }
        });
    }

    fn point_at(&self, button: Option<gtk::Widget>) {
        if *self.under.borrow() == button {
            return;
        }
        if let Some(button) = &button {
            button.set_state_flags(gtk::StateFlags::PRELIGHT, false);
        }
        if let Some(before) = self.under.replace(button) {
            before.unset_state_flags(gtk::StateFlags::PRELIGHT | gtk::StateFlags::ACTIVE);
        }
    }

    /// Tells GTK where on the screen the pointer is now, or that it isn't on
    /// anything. In a title bar Windows doesn't, and GTK would go on taking it
    /// for where it was before: Close stayed red.
    fn tell(&self, window: HWND, at: Option<POINT>) {
        // SAFETY: the window is there, and GTK has the message like any other.
        unsafe {
            let mut place = POINT { x: -1, y: -1 };
            if let Some(at) = at {
                place = at;
                ScreenToClient(window, &mut place);
            }
            let place = u32::from(place.x as u16) | u32::from(place.y as u16) << 16;
            CallWindowProcW(self.gtk.get(), window, WM_MOUSEMOVE, 0, place as LPARAM);
        }
    }
}

/// Asks Windows to say when the pointer leaves the window's inside, or its
/// title bar. It says that once.
fn ask_for_leave(window: HWND, title_bar: bool) {
    let mut ask = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: if title_bar { TME_LEAVE | TME_NONCLIENT } else { TME_LEAVE },
        hwndTrack: window,
        dwHoverTime: 0,
    };
    // SAFETY: it's only read.
    unsafe { TrackMouseEvent(&mut ask) };
}

/// Whenever GTK puts the window on the whole screen, back from there, or shows
/// it, it first takes what Windows had given it: all of the screen, or half.
/// Windows asks this before it does that.
unsafe extern "system" fn refuse(what: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: Windows says which window it is, and its frame is there as long
    // as it has the name.
    unsafe {
        if what == HCBT_MINMAX as i32 && lparam as u16 == SW_RESTORE as u16 {
            let window = wparam as HWND;
            let frame: *const Frame = GetPropW(window, FRAME).cast();
            // People ask for it with the mouse or keys: a message before.
            if frame.as_ref().is_some_and(|frame| frame.sized.get() || !framed(window)) && IsIconic(window) == 0 {
                return 1;
            }
        }
        CallNextHookEx(null_mut(), what, wparam, lparam)
    }
}

unsafe extern "system" fn messages(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY (all of it): Windows calls this on the window's thread with what
    // belongs to the message, and the frame is there until the last of them.
    unsafe {
        let kept: *mut Frame = GetPropW(window, FRAME).cast();
        let Some(frame) = kept.as_ref() else { return DefWindowProcW(window, message, wparam, lparam) };
        let before = frame.gtk.get();
        let gtk = || CallWindowProcW(before, window, message, wparam, lparam);
        frame.sized.set(false);
        if message == WM_NCDESTROY {
            RemovePropW(window, FRAME);
            UnhookWindowsHookEx(frame.refuses.get());
            let result = gtk();
            drop(Box::from_raw(kept));
            return result;
        }
        if !framed(window) {
            return gtk();
        }
        match message {
            WM_NCCALCSIZE if wparam != 0 && IsIconic(window) == 0 => {
                let rect = &mut (*(lparam as *mut NCCALCSIZE_PARAMS)).rgrc[0];
                let (left, top) = (rect.left, rect.top);
                DefWindowProcW(window, message, wparam, lparam);
                let edge = rect.left - left;
                frame.edge.set(edge);
                // On the whole screen the frame is outside of it, all around.
                rect.top = top;
                if fills_screen(window) {
                    rect.top += edge;
                    leave_taskbar(window, rect);
                }
                0
            }
            WM_GETMINMAXINFO => {
                let sizes = &mut *(lparam as *mut MINMAXINFO);
                let windows = *sizes;
                let result = gtk();
                let (width, height) = frame.too_much(window);
                sizes.ptMinTrackSize.x -= width;
                sizes.ptMinTrackSize.y -= height;
                sizes.ptMaxTrackSize = windows.ptMaxTrackSize;
                sizes.ptMaxPosition = windows.ptMaxPosition;
                sizes.ptMaxSize = windows.ptMaxSize;
                result
            }
            WM_WINDOWPOSCHANGING => {
                let to = &mut *(lparam as *mut WINDOWPOS);
                let (cx, cy) = (to.cx, to.cy);
                let result = gtk();
                (to.cx, to.cy) = (cx, cy);
                const GTK: u32 = SWP_NOZORDER | SWP_NOACTIVATE;
                match to.flags & (GTK | SWP_NOMOVE | SWP_NOSIZE) {
                    // GTK giving the window a size.
                    flags if flags == GTK | SWP_NOMOVE => {
                        if fills_screen(window) || arranged(window) {
                            to.flags |= SWP_NOSIZE;
                        } else {
                            let (width, height) = frame.too_much(window);
                            to.cx -= width;
                            to.cy -= height;
                        }
                        frame.sized.set(true);
                    }
                    // GTK giving it a place, to show it.
                    flags if flags == GTK | SWP_NOSIZE => {
                        if frame.has_place.get() {
                            to.flags |= SWP_NOMOVE;
                        } else if IsWindowVisible(window) == 0 {
                            frame.place_to_show(window, to);
                        }
                    }
                    _ => {}
                }
                result
            }
            WM_NCHITTEST => {
                let hit = DefWindowProcW(window, message, wparam, lparam);
                if hit != HTCLIENT as LRESULT {
                    return hit;
                }
                let at = point(lparam);
                let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                GetWindowRect(window, &mut rect);
                let edge = frame.edge.get();
                if at.y < rect.top + edge && !fills_screen(window) {
                    return match at.x {
                        x if x < rect.left + 2 * edge => HTTOPLEFT,
                        x if x >= rect.right - 2 * edge => HTTOPRIGHT,
                        _ => HTTOP,
                    } as LRESULT;
                }
                frame.at(window, at).0 as LRESULT
            }
            WM_NCMOUSEMOVE if wparam == HTMAXBUTTON as WPARAM => {
                let at = point(lparam);
                let (_, button) = frame.at(window, at);
                if button.is_some() && *frame.under.borrow() != button {
                    frame.inside.set(false);
                    frame.tell(window, Some(at));
                    ask_for_leave(window, true);
                }
                frame.point_at(button);
                // Windows shows the layouts to choose from.
                DefWindowProcW(window, message, wparam, lparam)
            }
            // It may have left for the inside, which Windows tells first.
            WM_NCMOUSEMOVE | WM_NCMOUSELEAVE => {
                if frame.under.borrow().is_some() || (message == WM_NCMOUSEMOVE && frame.inside.replace(false)) {
                    frame.point_at(None);
                    frame.tell(window, None);
                }
                gtk()
            }
            WM_MOUSEMOVE => {
                frame.point_at(None);
                // GTK asks for that when the pointer comes into the window,
                // but no more once it has been in the title bar.
                if !frame.inside.replace(true) {
                    ask_for_leave(window, false);
                }
                gtk()
            }
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if wparam == HTMAXBUTTON as WPARAM => {
                if let Some(button) = frame.under.borrow().as_ref() {
                    button.set_state_flags(gtk::StateFlags::ACTIVE, false);
                }
                0
            }
            WM_NCLBUTTONUP if wparam == HTMAXBUTTON as WPARAM => {
                let pressed = frame
                    .under
                    .borrow()
                    .as_ref()
                    .is_some_and(|button| button.state_flags().contains(gtk::StateFlags::ACTIVE));
                frame.point_at(None);
                if pressed {
                    let to = if fills_screen(window) { SC_RESTORE } else { SC_MAXIMIZE };
                    PostMessageW(window, WM_SYSCOMMAND, to as WPARAM, 0);
                }
                0
            }
            WM_NCRBUTTONUP if wparam == HTCAPTION as WPARAM => {
                /// The window's menu, at the pointer.
                const WM_SYSMENU: u32 = 0x0313;
                PostMessageW(window, WM_SYSMENU, 0, lparam);
                0
            }
            _ => gtk(),
        }
    }
}
