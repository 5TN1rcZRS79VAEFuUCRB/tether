//! What text looks like on Windows.

use std::sync::OnceLock;

use gtk::{glib::translate::ToGlibPtr, pango, pango::ffi, prelude::*};

/// Windows' usual text is 9 points, as in its old programs: small beside what
/// Tether is drawn for (11, on Linux). Its own new ones have 10.5.
pub fn larger_text() {
    let Some(settings) = gtk::Settings::default() else { return };
    let Some(font) = settings.gtk_font_name() else { return };
    let mut font = pango::FontDescription::from_string(&font);
    font.set_size(font.size() * 7 / 6);
    settings.set_gtk_font_name(Some(&font.to_str()));
}

type LoadFontset = unsafe extern "C" fn(
    *mut ffi::PangoFontMap,
    *mut ffi::PangoContext,
    *const ffi::PangoFontDescription,
    *mut ffi::PangoLanguage,
) -> *mut ffi::PangoFontset;

/// Pango's own.
static LOAD_FONTSET: OnceLock<LoadFontset> = OnceLock::new();

/// For emoji that can also be plain signs (❤️, ☀️), and those after them,
/// Pango 1.58 wants a font with colours. But on Windows it doesn't know which
/// have any, finds none, and shows boxes. So here it's not to ask for that.
pub fn mend_emoji() {
    let Some(map) = gtk::Label::new(None).pango_context().font_map() else { return };
    // SAFETY: a font map's class begins with this, and stays where it is.
    // Nobody else uses it yet.
    unsafe {
        let map: *mut ffi::PangoFontMap = map.to_glib_none().0;
        let class = *map.cast::<*mut ffi::PangoFontMapClass>();
        if let Some(load) = (*class).load_fontset
            && LOAD_FONTSET.set(load).is_ok()
        {
            (*class).load_fontset = Some(load_fontset);
        }
    }
}

unsafe extern "C" fn load_fontset(
    map: *mut ffi::PangoFontMap,
    context: *mut ffi::PangoContext,
    wanted: *const ffi::PangoFontDescription,
    language: *mut ffi::PangoLanguage,
) -> *mut ffi::PangoFontset {
    let Some(load) = LOAD_FONTSET.get() else { return std::ptr::null_mut() };
    // SAFETY: Pango gives what its own function takes; the copy is only
    // needed until that's done.
    unsafe {
        let copy = ffi::pango_font_description_copy_static(wanted);
        if ffi::pango_font_description_get_color(copy) == ffi::PANGO_FONT_COLOR_FORBIDDEN {
            ffi::pango_font_description_set_family_static(copy, c"Segoe UI Symbol".as_ptr());
        }
        ffi::pango_font_description_unset_fields(copy, ffi::PANGO_FONT_MASK_COLOR);
        let found = load(map, context, copy, language);
        ffi::pango_font_description_free(copy);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxes(text: &str) -> i32 {
        gtk::Label::new(None).create_pango_layout(Some(text)).unknown_glyphs_count()
    }

    #[test]
    fn no_emoji_is_a_box() {
        gtk::init().expect("a display");
        let emoji = ["👍", "❤️", "❤️ 👍", "☀️ ⚠️ ✅ ⭐", "👍🏽", "1️⃣", "❤", "☺\u{FE0E}", "♫"];
        assert!(emoji.map(boxes).iter().any(|boxes| *boxes > 0), "Pango needs no mending any more");
        mend_emoji();
        assert_eq!(emoji.map(boxes), [0; 9]);
    }
}
