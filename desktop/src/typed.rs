//! Text on Windows that isn't typed with keys: from the emoji panel (Win+.),
//! voice typing, input methods for Chinese and Japanese, Alt codes, and
//! programs that type for you. It comes as characters. GTK only reads keys as
//! long as its own input method for Windows can't be used (see main.rs).

use std::cell::Cell;

use gtk::{gio, graphene, prelude::*};
use windows_sys::Win32::{
    Foundation::{POINT, RECT},
    UI::{
        Input::{
            Ime::{CFS_POINT, COMPOSITIONFORM, ImmGetContext, ImmReleaseContext, ImmSetCompositionWindow},
            KeyboardAndMouse::{VK_LWIN, VK_MENU, VK_PACKET, VK_RWIN},
        },
        WindowsAndMessaging::{
            CreateCaret, DefWindowProcW, DestroyCaret, MSG, PM_REMOVE, PeekMessageW, SetCaretPos, WM_CHAR,
            WM_IME_COMPOSITION, WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_SYSKEYUP,
        },
    },
};

use crate::messages;

pub fn start() {
    let characters = Characters::default();
    messages::listen(move |message| {
        let key = (message.wParam & 0xffff) as u16;
        match message.message {
            // Its character comes next. GTK would take it and lose it.
            WM_KEYDOWN | WM_KEYUP if key == VK_PACKET => Some(0),
            // The character of an Alt code comes with letting go of Alt.
            WM_KEYUP | WM_SYSKEYUP if key == VK_MENU => {
                let mut next: MSG = unsafe { std::mem::zeroed() };
                // SAFETY: there's a place for the message.
                while unsafe { PeekMessageW(&mut next, message.hwnd, WM_CHAR, WM_CHAR, PM_REMOVE) } != 0 {
                    characters.take(next.wParam as u16);
                }
                None
            }
            // The emoji panel, voice typing or the clipboard's history may be
            // next.
            WM_KEYDOWN if key == VK_LWIN || key == VK_RWIN => {
                point_out(message);
                None
            }
            WM_KILLFOCUS => {
                // SAFETY: nothing happens without one.
                unsafe { DestroyCaret() };
                None
            }
            WM_IME_STARTCOMPOSITION => {
                place(message);
                None
            }
            // Windows sends what was composed as characters. GTK would make
            // keys of them, which there aren't for emoji.
            WM_IME_COMPOSITION => {
                // SAFETY: as it came.
                Some(unsafe { DefWindowProcW(message.hwnd, message.message, message.wParam, message.lParam) })
            }
            WM_CHAR => {
                characters.take(message.wParam as u16);
                Some(0)
            }
            _ => None,
        }
    });
}

/// Windows' characters are UTF-16: an emoji is two of them.
#[derive(Default)]
struct Characters {
    first: Cell<Option<u16>>,
}

impl Characters {
    fn take(&self, unit: u16) {
        if let Some(character) = self.whole(unit) {
            insert(character.encode_utf8(&mut [0; 4]));
        }
    }

    /// The character, once there's all of it. Not what isn't text, like
    /// Backspace.
    fn whole(&self, unit: u16) -> Option<char> {
        let units = self.first.take().into_iter().chain([unit]);
        let character = char::decode_utf16(units).last()?;
        match character {
            Ok(character) => Some(character).filter(|character| !character.is_control()),
            Err(_) => {
                self.first.set(Some(unit).filter(|unit| (0xd800..0xdc00).contains(unit)));
                None
            }
        }
    }
}

/// What has the keyboard.
fn focus() -> Option<(gtk::Window, gtk::Widget)> {
    let window = gio::Application::default().and_downcast::<gtk::Application>()?.active_window()?;
    let focus = gtk::prelude::GtkWindowExt::focus(&window)?;
    Some((window, focus))
}

/// Where the cursor is, in place of what's selected, as with a key.
fn insert(text: &str) {
    let Some((_, focus)) = focus() else { return };
    if let Some(view) = focus.downcast_ref::<gtk::TextView>() {
        let buffer = view.buffer();
        buffer.begin_user_action();
        buffer.delete_selection(true, view.is_editable());
        buffer.insert_interactive_at_cursor(text, view.is_editable());
        buffer.end_user_action();
        view.scroll_mark_onscreen(&buffer.get_insert());
    } else if let Some(entry) = focus.downcast_ref::<gtk::Text>() {
        entry.emit_insert_at_cursor(text);
    }
}

/// Windows' own cursor goes where GTK's is, though nobody sees it: that's
/// where its panels open.
fn point_out(message: &MSG) {
    let Some(cursor) = cursor() else { return };
    // SAFETY: the window is there: it's just been told something.
    unsafe {
        if CreateCaret(message.hwnd, std::ptr::null_mut(), 1, cursor.bottom - cursor.top) != 0 {
            SetCaretPos(cursor.left, cursor.top);
        }
    }
}

/// An input method shows what's being composed where the cursor is.
fn place(message: &MSG) {
    let Some(cursor) = cursor() else { return };
    let place =
        COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: POINT { x: cursor.left, y: cursor.top }, rcArea: cursor };
    // SAFETY: the window is there: it's just been told something.
    unsafe {
        let input = ImmGetContext(message.hwnd);
        if !input.is_null() {
            ImmSetCompositionWindow(input, &place);
            ImmReleaseContext(message.hwnd, input);
        }
    }
}

/// Where the cursor is, in the window's pixels.
fn cursor() -> Option<RECT> {
    let (window, focus) = focus()?;
    let (x, y, height) = if let Some(view) = focus.downcast_ref::<gtk::TextView>() {
        let buffer = view.buffer();
        let (cursor, _) = view.cursor_locations(Some(&buffer.iter_at_mark(&buffer.get_insert())));
        let (x, y) = view.buffer_to_window_coords(gtk::TextWindowType::Widget, cursor.x(), cursor.y());
        (x as f32, y as f32, cursor.height() as f32)
    } else {
        let entry = focus.downcast_ref::<gtk::Text>()?;
        let (cursor, _) = entry.compute_cursor_extents(entry.position().max(0) as usize);
        (cursor.x(), cursor.y(), cursor.height())
    };
    let place = focus.compute_point(&window, &graphene::Point::new(x, y))?;
    let (left, top) = window.surface_transform();
    let scale = window.surface()?.scale();
    let pixels = |of: f64| (of * scale).round() as i32;
    let (left, top) = (left + f64::from(place.x()), top + f64::from(place.y()));
    Some(RECT {
        left: pixels(left),
        top: pixels(top),
        right: pixels(left) + 1,
        bottom: pixels(top + f64::from(height)),
    })
}

#[cfg(test)]
mod tests {
    use super::Characters;

    fn text(units: impl IntoIterator<Item = u16>) -> String {
        let characters = Characters::default();
        units.into_iter().filter_map(|unit| characters.whole(unit)).collect()
    }

    #[test]
    fn characters_of_one_and_two_parts() {
        let said = "né 日本 😀👍🏽 🇩🇪";
        assert_eq!(text(said.encode_utf16()), said);
    }

    #[test]
    fn nothing_that_isnt_text() {
        // Backspace, Return, Escape, and halves of emoji without the other.
        assert_eq!(text([8, 13, 27, 0xd83d, 65, 0xde00, 66]), "AB");
    }
}
