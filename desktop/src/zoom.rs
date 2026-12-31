//! Windows shows things at 125, 150 or 175 % on many laptops. GTK does that
//! to text only; everything else it draws at 100, 200 or 300 %. So the rest is
//! made bigger here: the sizes in the stylesheets, libadwaita's and Tether's,
//! and those in the code.

#[cfg(windows)]
use gtk::{gdk, gio, glib};

/// How many pixels something is here that's `size` at 100 %. For all sizes in
/// the code, but those of clamps and sidebars: libadwaita has them grow with
/// the text.
pub fn px(size: i32) -> i32 {
    (f64::from(size) * zoom()).round() as i32
}

/// The same for what has to be as large as the letters around it: people can
/// have those larger without anything else, on Linux, too.
pub fn among_letters(size: i32) -> i32 {
    let dots = gtk::Settings::default().map_or(-1, |settings| settings.gtk_xft_dpi());
    as_letters(size, dots).unwrap_or_else(|| px(size))
}

/// `dots`: so many 1024ths of one are in an inch, of which there are 96 at
/// 100 %. Below 0 nobody said.
fn as_letters(size: i32, dots: i32) -> Option<i32> {
    (dots > 0).then(|| (f64::from(size) * f64::from(dots) / (96.0 * 1024.0)).round() as i32)
}

/// How much bigger things have to be than what they're drawn for.
#[cfg(not(windows))]
pub fn zoom() -> f64 {
    1.0
}

/// How much bigger things have to be than what they're drawn for: what's left
/// of Windows' scale after GTK's own. (Asked before GTK is there, Windows
/// would say 100 %.)
#[cfg(windows)]
pub fn zoom() -> f64 {
    static ZOOM: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    *ZOOM.get_or_init(|| {
        // SAFETY: it only asks.
        let scale = f64::from(unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForSystem() }) / 96.0;
        scale / scale.floor().max(1.0)
    })
}

/// libadwaita's buttons, rows and so on: its stylesheet once more, over the
/// first, with bigger sizes.
#[cfg(windows)]
pub fn enlarge_libadwaita(display: &gdk::Display) {
    const STYLES: &str = "/org/gnome/Adwaita/styles/";
    let css = match gio::resources_lookup_data(&format!("{STYLES}gtk.css"), gio::ResourceLookupFlags::NONE) {
        Ok(css) => String::from_utf8_lossy(&css).replace("url(\"assets/", &format!("url(\"resource://{STYLES}assets/")),
        Err(error) => {
            tracing::warn!("no libadwaita stylesheet to make bigger: {error}");
            return;
        }
    };
    let provider = gtk::CssProvider::new();
    let manager = adw::StyleManager::for_display(display);
    let follow = glib::clone!(
        #[strong]
        provider,
        move |manager: &adw::StyleManager| {
            let contrast = if manager.is_high_contrast() {
                gtk::InterfaceContrast::More
            } else {
                gtk::InterfaceContrast::NoPreference
            };
            provider.set_prefers_contrast(contrast);
        }
    );
    follow(&manager);
    manager.connect_high_contrast_notify(follow);
    // Icons no rule says a size for are 16 pixels.
    let css = format!(":root {{ -gtk-icon-size: 16px; }}\n{}", without_colours(&css));
    provider.load_from_string(&bigger(&css, zoom()));
    gtk::style_context_add_provider_for_display(display, &provider, gtk::STYLE_PROVIDER_PRIORITY_THEME + 1);
}

/// A stylesheet with everything given in pixels that much bigger, but for
/// lines of one pixel.
#[cfg(any(windows, test))]
pub fn bigger(css: &str, zoom: f64) -> String {
    let mut out = String::with_capacity(css.len() + css.len() / 16);
    let mut pieces = css.split("px").peekable();
    while let Some(piece) = pieces.next() {
        if pieces.peek().is_none() {
            out += piece;
            break;
        }
        let text = piece.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
        let number = &piece[text.len()..];
        out += text;
        match number.parse::<f64>() {
            Ok(size) if size > 1.0 => out += &(size * zoom).round().to_string(),
            _ => out += number,
        }
        out += "px";
    }
    out
}

/// A stylesheet without its comments and the colours it names: libadwaita
/// changes those (dark, or the accent), so there should only be its own.
#[cfg(any(windows, test))]
fn without_colours(css: &str) -> String {
    let code: String = css.split("/*").map(|part| part.split_once("*/").map_or(part, |(_, code)| code)).collect();
    let mut out = String::with_capacity(code.len());
    for piece in code.split_inclusive(['{', '}', ';']) {
        let said = piece.trim_start();
        if !said.starts_with("@define-color") && (!said.starts_with("--") || said.contains("px")) {
            out += piece;
        } else if piece.ends_with('}') {
            out.push('}');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn some_things_grow_with_the_letters() {
        assert_eq!(as_letters(24, 96 * 1024), Some(24));
        assert_eq!(as_letters(24, 144 * 1024), Some(36));
        assert_eq!(as_letters(19, 120 * 1024), Some(24));
        assert_eq!(as_letters(24, -1), None);
    }

    #[test]
    fn sizes_grow_but_not_lines() {
        assert_eq!(
            bigger("button { min-height: 34px; padding: 5px -10px; border: 1px solid; font-size: 1.2em; }", 1.5),
            "button { min-height: 51px; padding: 8px -15px; border: 1px solid; font-size: 1.2em; }"
        );
        assert_eq!(bigger("a { margin: 0; }", 1.25), "a { margin: 0; }");
        assert_eq!(bigger("a{width:2.5px}", 2.0), "a{width:5px}");
    }

    #[test]
    fn colours_stay_libadwaitas() {
        let css = "/* Colours; */ @define-color red #f00;\n:root { --accent: red; --radius: 15px }\n\
                   @media (prefers-color-scheme: dark) { :root { --accent: blue } }\na { color: var(--accent); }";
        assert_eq!(
            without_colours(css),
            "\n:root { --radius: 15px }\n\
             @media (prefers-color-scheme: dark) { :root {} }\na { color: var(--accent); }"
        );
    }
}
