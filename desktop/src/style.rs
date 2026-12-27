use gtk::{gdk, glib};

use crate::look;

#[cfg(windows)]
use crate::zoom::{bigger, enlarge_libadwaita, px, zoom};

/// What everything looks like. The colours it names are in `look`.
const CSS: &str = include_str!("../data/style.css");

pub fn load() {
    let provider = gtk::CssProvider::new();
    #[cfg(windows)]
    let css = &bigger(&CSS.replace("font-family: monospace", "font-family: Consolas, monospace"), zoom());
    #[cfg(not(windows))]
    let css = CSS;
    provider.load_from_string(css);
    if let Some(display) = gdk::Display::default() {
        #[cfg(windows)]
        if zoom() > 1.0 {
            enlarge_libadwaita(&display);
        }
        look::start(&display);
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        icons(&display);
        #[cfg(windows)]
        window_buttons(&display);
    }
}

/// The window's buttons as Windows 11 has them: flat, side by side, up to the
/// corner, with thin shapes, and Close red under the pointer.
#[cfg(windows)]
const WINDOW_BUTTONS: &str = r#"
windowcontrols.end {
    border-spacing: 0;
    /* Out of the room around everything in a title bar, up to its top. */
    margin: -6px -7px 8px 0;
}
.chats headerbar windowcontrols.end {
    margin: -6px -14px 27px 0;
}
.people-top windowcontrols.end,
.chat-top windowcontrols.end,
.call-top windowcontrols.end {
    margin: 0 -8px 0 0;
}
windowcontrols > button {
    min-width: 46px;
    min-height: 32px;
    padding: 0;
    border-radius: 0;
}
windowcontrols > button.image-button:hover {
    background: alpha(currentColor, 0.1);
}
windowcontrols > button.image-button:active {
    background: alpha(currentColor, 0.06);
}
windowcontrols > button.image-button.close:hover {
    background: #c42b1c;
    color: white;
}
windowcontrols > button.image-button.close:active {
    background: alpha(#c42b1c, 0.9);
    color: rgba(255, 255, 255, 0.7);
}
windowcontrols > button > image,
windowcontrols > button:hover > image,
windowcontrols > button:active > image {
    margin: MIDDLE;
    padding: 0;
    border-radius: 0;
    box-shadow: none;
    background-color: transparent;
    background-repeat: no-repeat;
    background-position: center;
    background-size: 10px 10px;
    -gtk-icon-size: 10px;
    -gtk-icon-filter: opacity(0);
}
windowcontrols > button.minimize > image {
    background-image: -gtk-recolor(url("ICONS/windows-minimize-symbolic.svg"));
}
windowcontrols > button.maximize > image {
    background-image: -gtk-recolor(url("ICONS/windows-maximize-symbolic.svg"));
}
window.maximized windowcontrols > button.maximize > image {
    background-image: -gtk-recolor(url("ICONS/windows-restore-symbolic.svg"));
}
windowcontrols > button.close > image {
    background-image: -gtk-recolor(url("ICONS/windows-close-symbolic.svg"));
}
window.csd:not(.maximized):not(.fullscreen) {
    --window-radius: RADIUS;
}
/* Windows rounds it off. */
window.windows-frame.csd:not(.maximized):not(.fullscreen),
window.windows-frame {
    --window-radius: 0px;
}
"#;

#[cfg(windows)]
fn window_buttons(display: &gdk::Display) {
    use gtk::{gio, prelude::FileExt};

    // Between two pixels, the shapes' lines would blur.
    let (width, height, shape) = (px(46), px(32), px(10));
    let middle = format!("0 {}px {}px 0", (width - shape) % 2, (height - shape) % 2);
    let css = bigger(WINDOW_BUTTONS, zoom())
        .replace("ICONS", &gio::File::for_path(icon_dir()).uri())
        .replace("RADIUS", &format!("{}px", if windows_11() { px(8) } else { 0 }))
        .replace("MIDDLE", &middle);
    let provider = gtk::CssProvider::new();
    provider.load_from_string(&css);
    gtk::style_context_add_provider_for_display(display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
}

/// Windows 10 has no round corners.
#[cfg(windows)]
fn windows_11() -> bool {
    windows_build() >= 22000
}

/// Which Windows this is: 22000 and up are Windows 11, 26100 is its 24H2.
/// 0 if it won't say.
#[cfg(windows)]
pub fn windows_build() -> u32 {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};

    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain([0]).collect() };
    let (key, name) = (wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"), wide("CurrentBuildNumber"));
    let mut build = [0u16; 16];
    let mut size = size_of_val(&build) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            build.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let build = String::from_utf16_lossy(&build);
    if status == 0 { build.trim_end_matches('\0').parse().unwrap_or_default() } else { 0 }
}

/// What else is drawn, kept in the program and written out where GTK looks
/// for it, so it takes the look's colours like the icons do.
const DRAWINGS: &[(&str, &str)] = &[
    ("tether-logo.svg", include_str!("../data/tether-large.svg")),
    ("tether-small.svg", include_str!("../data/tether-small.svg")),
    #[cfg(windows)]
    ("windows-minimize-symbolic.svg", include_str!("../data/icons/windows-minimize-symbolic.svg")),
    #[cfg(windows)]
    ("windows-maximize-symbolic.svg", include_str!("../data/icons/windows-maximize-symbolic.svg")),
    #[cfg(windows)]
    ("windows-restore-symbolic.svg", include_str!("../data/icons/windows-restore-symbolic.svg")),
    #[cfg(windows)]
    ("windows-close-symbolic.svg", include_str!("../data/icons/windows-close-symbolic.svg")),
];

/// The icons: a name, the shape for 16 pixels and the one for anything
/// larger, with finer lines (`design/icons/make.mjs`).
const ICONS: &str = include_str!("../data/icons.txt");

/// The folders of the icon theme, and how large what's in them is. A screen
/// with twice the pixels wants the heavier shapes at the same size, too.
const ICON_FOLDERS: &[(&str, &str)] = &[
    ("16x16", "Size=16\nType=Fixed"),
    ("16x16@2", "Size=16\nScale=2\nType=Fixed"),
    ("scalable", "Size=24\nMinSize=17\nMaxSize=512\nType=Scalable"),
];

fn icon_dir() -> std::path::PathBuf {
    glib::user_cache_dir().join("tether").join("icons")
}

/// Writes the icon theme, unless it's there as it should be.
fn write_icons(theme: &std::path::Path) -> std::io::Result<()> {
    use std::hash::{Hash, Hasher};

    let mut hash = std::hash::DefaultHasher::new();
    (ICONS, ICON_FOLDERS).hash(&mut hash);
    let (mark, version) = (theme.join("version"), format!("{:016x}", hash.finish()));
    if std::fs::read_to_string(&mark).is_ok_and(|written| written == version) {
        return Ok(());
    }
    let mut index = String::from("[Icon Theme]\nName=Tether\nComment=Tether\nInherits=Adwaita,hicolor\nDirectories=");
    index.push_str(&ICON_FOLDERS.iter().map(|(folder, _)| format!("{folder}/actions")).collect::<Vec<_>>().join(","));
    index.push('\n');
    for (folder, about) in ICON_FOLDERS {
        index.push_str(&format!("\n[{folder}/actions]\nContext=Actions\n{about}\n"));
        std::fs::create_dir_all(theme.join(folder).join("actions"))?;
    }
    for line in ICONS.lines() {
        let mut parts = line.split('\t');
        let (Some(name), Some(heavy), Some(fine)) = (parts.next(), parts.next(), parts.next()) else { continue };
        for (folder, _) in ICON_FOLDERS {
            let shape = if *folder == "scalable" { fine } else { heavy };
            let svg = format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"16\" height=\"16\" viewBox=\"0 0 24 24\">\
                 <path fill=\"#2e3436\" d=\"{shape}\"/></svg>"
            );
            std::fs::write(theme.join(folder).join("actions").join(format!("{name}.svg")), svg)?;
        }
    }
    std::fs::write(theme.join("index.theme"), index)?;
    // Last: without it, all of it is written again.
    std::fs::write(mark, version)
}

fn icons(display: &gdk::Display) {
    let dir = icon_dir();
    let theme = std::fs::create_dir_all(&dir).and_then(|()| write_icons(&dir.join("Tether")));
    if let Err(error) = &theme {
        tracing::warn!("couldn't write the icons: {error}");
    }
    for (name, svg) in DRAWINGS {
        let path = dir.join(name);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(*svg) && std::fs::write(&path, svg).is_err() {
            tracing::warn!("couldn't write the icon {name}");
        }
    }
    gtk::IconTheme::for_display(display).add_search_path(&dir);
    // Another desktop's own (KDE's Breeze) have other shapes under the same
    // names, or lack some.
    let name = if theme.is_ok() { "Tether" } else { "Adwaita" };
    gtk::Settings::for_display(display).set_gtk_icon_theme_name(Some(name));
}
