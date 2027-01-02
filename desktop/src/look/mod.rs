//! How Tether looks: dark, with two medium colours for everybody, and one line
//! that ties them all together.

mod air;
mod colour;
mod coming;
mod eased;
mod gliding;
mod head;
mod knot;
mod line;
mod melts;
mod moving;
mod name;
mod pages;
mod places;
mod pops;
mod ring;
mod rope;
mod settings;
mod thread;
mod tips;
mod turns;
mod was;
mod wave;
mod wheel;

use std::cell::{Cell, RefCell};

use gtk::{gdk, glib, gsk, pango, prelude::*};

pub use air::{Air, PHOTO, PICKED, Small, Stands, Start, Tile, What, Words, looks_of};
pub use colour::{Hue, Shade, Spot, dye, hue_of, know, way};
pub use coming::{arrive, fade, swaps};
pub use eased::{Eased, GENTLY, PULL, Since, Way, come_up};
pub use gliding::Gliding;
pub use head::Head;
pub use line::{Line, Rows, Seat, Tied};
pub use melts::{GoesOn, Melts, is_stretched, shows, stretch, turn};
pub use moving::{Ink, Moving, around, part_around};
pub use name::name;
pub use pages::{Flight, Landing, Pages, Turn, Whereabouts};
pub use places::{PlacedRow, Places};
pub use pops::{pops, pops_in};
pub use ring::{Ring, SHINE, edge, frame};
pub use rope::{Mate, Rope};
pub use settings::page as settings_page;
pub use thread::{Bead, LINE, Piece, Reader, Strung, Thread};
pub use tips::{is_covered, tip};
pub use turns::Kind;
pub use was::over;
pub use wave::{Levels, Wave};
pub use wheel::{Wheel, glide_in, scrolls_past};

/// Bricolage Grotesque, by Mathieu Triay and others (SIL Open Font License,
/// `data/fonts/OFL.txt`), as Google Fonts has it: all weights in one file.
#[cfg(not(windows))]
const FONTS: [(&str, &[u8]); 1] = [("all", include_bytes!("../../data/fonts/bricolage-grotesque.ttf"))];
/// Pango can't take one weight out of such a file on Windows, so it gets those
/// that were made of it for the iPhone (`design/fonts/cut.py`).
#[cfg(windows)]
const FONTS: [(&str, &[u8]); 7] = [
    ("regular", include_bytes!("../../../ios/Tether/Look/Fonts/BricolageGrotesque-Regular.ttf")),
    ("italic", include_bytes!("../../../ios/Tether/Look/Fonts/BricolageGrotesque-Italic.ttf")),
    ("medium", include_bytes!("../../../ios/Tether/Look/Fonts/BricolageGrotesque-Medium.ttf")),
    ("semibold", include_bytes!("../../../ios/Tether/Look/Fonts/BricolageGrotesque-SemiBold.ttf")),
    ("bold", include_bytes!("../../../ios/Tether/Look/Fonts/BricolageGrotesque-Bold.ttf")),
    ("bold-italic", include_bytes!("../../../ios/Tether/Look/Fonts/BricolageGrotesque-BoldItalic.ttf")),
    ("title", include_bytes!("../../../ios/Tether/Look/Fonts/BricolageGrotesque-Title.ttf")),
];
const FAMILY: &str = "Bricolage Grotesque";

/// In points. Whoever has larger text everywhere has it here, too.
const TEXT: i32 = 11;

/// While nothing moves fast, the line is drawn this often at most, in
/// microseconds: nobody sees more than that then, and Tether shouldn't take the
/// computer from a game.
pub const STEP: i64 = 12_000;

thread_local! {
    static COLOURS: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
    static MINE: Cell<Option<Hue>> = const { Cell::new(None) };
    static MOVES: Cell<bool> = const { Cell::new(true) };
    static LINES: Cell<bool> = const { Cell::new(true) };
    /// How big the words are where nobody changed that here (in Pango's units).
    static USUAL_TEXT: Cell<i32> = const { Cell::new(TEXT * pango::SCALE) };
}

/// Before the first window.
pub fn start(display: &gdk::Display) {
    settings::load();
    let style = adw::StyleManager::for_display(display);
    style.set_color_scheme(adw::ColorScheme::ForceDark);
    if let Err(error) = font(display) {
        tracing::warn!("couldn't get the font ready: {error}");
    }
    let colours = gtk::CssProvider::new();
    // Over the rest: a few of the rules here are for what the other sheet styles.
    gtk::style_context_add_provider_for_display(display, &colours, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    COLOURS.set(Some(colours));
    show();
    style.connect_high_contrast_notify(|_| show());
}

/// Whose Tether this is: buttons and switches wear their colour.
pub fn belongs_to(hue: Hue) {
    if MINE.replace(Some(hue)) != Some(hue) {
        show();
    }
}

/// The colour of whoever's Tether this is.
pub fn mine() -> Hue {
    MINE.get().unwrap_or_else(|| hue_of(""))
}

/// How a line this thick is drawn. GTK 4.18 (Debian 13) knows no line without
/// any thickness, as when somebody only starts growing: the program would end.
#[expect(clippy::disallowed_methods)]
pub fn stroke(thick: f32) -> gsk::Stroke {
    gsk::Stroke::new(thick.max(0.01))
}

/// Whether things may move here: not where the computer is set to that, nor
/// where Tether is.
pub fn moves(widget: &impl IsA<gtk::Widget>) -> bool {
    MOVES.get() && widget.settings().is_gtk_enable_animations()
}

/// Whether a window that gets another size does that gradually: then what's in
/// it is stretched on the way there.
pub fn windows_stretch() -> bool {
    desktop_is(&["KDE", "GNOME"])
}

/// Whether it's one of these desktops.
pub fn desktop_is(any: &[&str]) -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|all| all.split(':').any(|one| any.contains(&one)))
}

/// Whether a line joins the pictures in chats.
pub fn has_lines() -> bool {
    LINES.get()
}

/// This widget is somebody's (or a group's), and all in it.
pub fn wear(widget: &impl IsA<gtk::Widget>, hue: Hue) {
    let classes = widget.css_classes();
    for other in classes.iter().filter(|class| class.starts_with(Hue::CLASS) && *class != hue.class()) {
        widget.remove_css_class(other);
    }
    widget.add_css_class(hue.class());
}

fn show() {
    let contrast = adw::StyleManager::default().is_high_contrast();
    let mine = mine();
    COLOURS.with_borrow(|colours| {
        if let Some(colours) = colours {
            colours.load_from_string(&palette(mine, contrast));
        }
    });
}

/// GTK only finds fonts in files.
fn font(display: &gdk::Display) -> Result<(), glib::Error> {
    let folder = glib::user_cache_dir().join("tether").join("fonts");
    let failed = |error: std::io::Error| glib::Error::new(glib::FileError::Failed, &error.to_string());
    std::fs::create_dir_all(&folder).map_err(failed)?;
    let Some(map) = gtk::Label::new(None).pango_context().font_map() else { return Ok(()) };
    for (name, font) in FONTS {
        // With its size, so a newer one doesn't replace what another copy of
        // Tether has open.
        let path = folder.join(format!("bricolage-{name}-{}.ttf", font.len()));
        if std::fs::read(&path).ok().as_deref() != Some(font) {
            std::fs::write(&path, font).map_err(failed)?;
        }
        map.add_font_file(&path)?;
    }
    let settings = gtk::Settings::for_display(display);
    whole_letters(&settings);
    let before = settings.gtk_font_name().map(|name| pango::FontDescription::from_string(&name).size());
    USUAL_TEXT.set(before.unwrap_or_default().max(TEXT * pango::SCALE));
    resize_text();
    Ok(())
}

/// The words in the size that was chosen.
fn resize_text() {
    let Some(settings) = gtk::Settings::default() else { return };
    let size = f64::from(USUAL_TEXT.get()) / f64::from(pango::SCALE) * settings::text();
    settings.set_gtk_font_name(Some(&format!("{FAMILY} {size:.1}")));
}

/// Left to itself, GTK cuts the top row off of capitals and digits at about
/// every third size (4.24, measured; it takes the letters to be a little
/// lower than it draws them). Not like this, whatever the screen's scale.
fn whole_letters(settings: &gtk::Settings) {
    // Since GTK 4.16.
    let rendering = settings.find_property("gtk-font-rendering");
    let manual =
        rendering.and_then(|rendering| glib::EnumClass::with_type(rendering.value_type())?.to_value_by_nick("manual"));
    let Some(manual) = manual else { return };
    settings.set_gtk_xft_antialias(1);
    settings.set_gtk_xft_hinting(0);
    settings.set_gtk_xft_rgba(Some("none"));
    settings.set_gtk_hint_font_metrics(true);
    settings.set_property_from_value("gtk-font-rendering", &manual);
}

/// A colour the way stylesheets and Pango's markup write it, if it's a full one.
pub fn hex(colour: gdk::RGBA) -> String {
    let part = |part: f32| (part * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", part(colour.red()), part(colour.green()), part(colour.blue()))
}

fn css(colour: gdk::RGBA) -> String {
    let part = |part: f32| (part * 255.0).round() as u8;
    if colour.alpha() >= 1.0 {
        hex(colour)
    } else {
        let (red, green, blue) = (part(colour.red()), part(colour.green()), part(colour.blue()));
        format!("rgba({red}, {green}, {blue}, {:.3})", colour.alpha())
    }
}

/// Our names for the colours, and GTK's with them.
fn palette(mine: Hue, contrast: bool) -> String {
    use Shade::{Bad, Dim, Faint, Ground, Higher, Highest, Ink, Leave, Link, On, Paper, Print, Rule, Side, Up, Warned};
    use std::fmt::Write;

    let nothing = gdk::RGBA::new(0.0, 0.0, 0.0, 0.0);
    let ink = Ink.rgba();
    let (dim, faint) = if contrast { (ink, ink) } else { (Dim.rgba(), Faint.rgba()) };
    let rule = if contrast { ink.with_alpha(0.5) } else { Rule.rgba() };
    let own = |name: &str| mine.shades().into_iter().find(|shade| shade.0 == name).map_or(ink, |shade| shade.1);
    let mut sheet = String::from(":root {\n");
    for (name, colour) in [
        ("side", Side.rgba()),
        ("ground", Ground.rgba()),
        ("up", Up.rgba()),
        ("up2", Higher.rgba()),
        ("up3", Highest.rgba()),
        ("ink", ink),
        ("dim", dim),
        ("faint", faint),
        ("rule", rule),
        ("bad", Bad.rgba()),
        ("leave", Leave.rgba()),
        ("lit", On.rgba()),
        ("paper", Paper.rgba()),
        ("print", Print.rgba()),
        ("link", Link.rgba()),
        // Whoever's Tether this is, also inside of what's somebody else's.
        ("me", own("c")),
        ("mine-ground", own("t2")),
        // What GTK and libadwaita have.
        ("window-bg-color", Ground.rgba()),
        ("window-fg-color", ink),
        ("view-bg-color", Up.rgba()),
        ("view-fg-color", ink),
        ("headerbar-bg-color", Ground.rgba()),
        ("headerbar-fg-color", ink),
        ("headerbar-backdrop-color", Ground.rgba()),
        ("headerbar-border-color", ink),
        ("headerbar-shade-color", nothing),
        ("headerbar-darker-shade-color", nothing),
        ("sidebar-bg-color", Side.rgba()),
        ("sidebar-fg-color", ink),
        ("sidebar-backdrop-color", Side.rgba()),
        ("sidebar-border-color", nothing),
        ("sidebar-shade-color", nothing),
        ("secondary-sidebar-bg-color", Side.rgba()),
        ("secondary-sidebar-fg-color", ink),
        ("secondary-sidebar-backdrop-color", Side.rgba()),
        ("secondary-sidebar-border-color", nothing),
        ("secondary-sidebar-shade-color", nothing),
        ("card-bg-color", Up.rgba()),
        ("card-fg-color", ink),
        ("card-shade-color", rule),
        ("dialog-bg-color", Up.rgba()),
        ("dialog-fg-color", ink),
        ("popover-bg-color", Higher.rgba()),
        ("popover-fg-color", ink),
        ("popover-shade-color", nothing),
        ("shade-color", nothing),
        ("scrollbar-outline-color", nothing),
        ("active-toggle-bg-color", Highest.rgba()),
        ("active-toggle-fg-color", ink),
        ("accent-bg-color", own("c")),
        ("accent-fg-color", own("on")),
        ("accent-color", own("c")),
        ("destructive-bg-color", Leave.rgba()),
        ("destructive-fg-color", Paper.rgba()),
        ("destructive-color", Bad.rgba()),
        ("error-bg-color", Leave.rgba()),
        ("error-fg-color", Paper.rgba()),
        ("error-color", Bad.rgba()),
        ("success-bg-color", On.rgba()),
        ("success-fg-color", Print.rgba()),
        ("success-color", On.rgba()),
        ("warning-bg-color", Warned.rgba()),
        ("warning-fg-color", Print.rgba()),
        ("warning-color", Warned.rgba()),
    ] {
        let _ = writeln!(sheet, "    --{name}: {};", css(colour));
    }
    let _ = writeln!(sheet, "    --dim-opacity: {}%;", if contrast { 100 } else { 70 });
    for (name, colour) in mine.shades() {
        let _ = writeln!(sheet, "    --{name}: {};", css(colour));
    }
    sheet.push_str("}\n");
    for hue in Hue::all() {
        let _ = write!(sheet, ".{} {{", hue.class());
        for (name, colour) in hue.shades() {
            let _ = write!(sheet, " --{name}: {};", css(colour));
        }
        sheet.push_str(" }\n");
    }
    sheet
}
