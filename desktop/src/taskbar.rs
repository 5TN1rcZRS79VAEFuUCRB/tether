//! The number of unread messages on Tether's button in the Windows taskbar.

use std::{cell::Cell, rc::Rc};

use gtk::{gdk, glib, prelude::*};
use windows::{
    Win32::{
        Foundation::HWND,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        UI::{
            Shell::{ITaskbarList3, TaskbarList},
            WindowsAndMessaging::{
                CreateIconFromResourceEx, DestroyIcon, HICON, LR_DEFAULTCOLOR, RegisterWindowMessageW,
            },
        },
    },
    core::{HSTRING, w},
};

use crate::{messages, pictures};

/// A picture as Windows' icons want it.
pub struct Icon(HICON);

impl Icon {
    pub fn new(picture: &gdk::Texture) -> Option<Self> {
        /// The only version there is.
        const VERSION: u32 = 0x0003_0000;
        let (width, height) = (picture.width(), picture.height());
        let png = picture.save_to_png_bytes();
        // SAFETY: Windows only reads the picture, which it understands as PNG.
        let icon = unsafe { CreateIconFromResourceEx(&png, true, VERSION, width, height, LR_DEFAULTCOLOR) };
        icon.inspect_err(|error| tracing::info!("couldn't make an icon: {error}")).ok().map(Self)
    }

    pub fn handle(&self) -> *mut core::ffi::c_void {
        self.0.0
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: it's ours, and whoever showed it has a copy.
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

unsafe extern "C" {
    /// In GTK itself.
    fn gdk_win32_surface_get_handle(surface: *mut gdk::ffi::GdkSurface) -> *mut core::ffi::c_void;
}

/// Puts the number on the window's button, again each time it gets one.
pub struct Taskbar {
    window: glib::WeakRef<gtk::Window>,
    unread: Cell<u32>,
}

impl Taskbar {
    pub fn new(window: &impl IsA<gtk::Window>) -> Rc<Self> {
        let window: &gtk::Window = window.upcast_ref();
        let this = Rc::new(Self { window: window.downgrade(), unread: Cell::new(0) });
        let weak = Rc::downgrade(&this);
        // The button comes a moment after its window, and again when Explorer
        // restarts.
        // SAFETY: it only reads the name.
        let there = unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) };
        messages::listen(move |message| {
            if message.message == there {
                let weak = weak.clone();
                glib::idle_add_local_once(move || {
                    if let Some(this) = weak.upgrade() {
                        this.mark();
                    }
                });
            }
            None
        });
        this
    }

    pub fn set_unread(&self, unread: u32) {
        self.unread.set(unread);
        self.mark();
    }

    fn mark(&self) {
        let Some(surface) =
            self.window.upgrade().filter(|window| window.is_mapped()).and_then(|window| window.surface())
        else {
            return;
        };
        let unread = self.unread.get();
        let icon = (unread > 0).then(|| pictures::count(32, unread)).flatten().and_then(|badge| Icon::new(&badge));
        // SAFETY: the window is there, and this is the thread it's on (GTK
        // has set up COM on it).
        let marked = unsafe {
            let window = HWND(gdk_win32_surface_get_handle(surface.as_ptr()));
            CoCreateInstance::<_, ITaskbarList3>(&TaskbarList, None, CLSCTX_INPROC_SERVER).and_then(|taskbar| {
                taskbar.HrInit()?;
                let icon = icon.as_ref().map_or(HICON::default(), |icon| icon.0);
                taskbar.SetOverlayIcon(window, icon, &HSTRING::from(crate::tray::said(unread)))
            })
        };
        if let Err(error) = marked {
            tracing::info!("couldn't put the count in the taskbar: {error}");
        }
    }
}
