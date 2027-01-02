//! "Share Your Screen": the picker for wlroots desktops (Mango, Sway, river
//! and others), whose screen-cast portal, xdg-desktop-portal-wlr, has no
//! picker of its own. The portal can run any program as its chooser: it
//! writes the screens and windows on our input, one per line
//! ("Monitor: <description> (<name>)", "Window: <title> (<id>)"), and shares
//! whichever line we print back; printing nothing cancels. Set it up in
//! ~/.config/xdg-desktop-portal-wlr/config:
//!
//! ```text
//! [screencast]
//! chooser_type=dmenu
//! chooser_cmd=tether --share-picker
//! ```
//!
//! Previews come from grim, when it's installed.

use std::{cell::RefCell, io::Read, path::PathBuf, rc::Rc, time::Duration};

use adw::prelude::*;
use gtk::{
    gdk, gio,
    glib::{self, clone},
};

pub const ARGUMENT: &str = "--share-picker";

/// One screen or window the portal offers.
struct Source {
    /// The line to hand back, exactly as it came.
    line: String,
    screen: bool,
    name: String,
    /// The output's name, or the window's foreign-toplevel identifier.
    id: String,
}

fn parse(line: &str) -> Option<Source> {
    let (kind, rest) = line.split_once(": ")?;
    let screen = match kind {
        "Monitor" => true,
        "Window" => false,
        _ => return None,
    };
    let (name, id) = if screen {
        // "<output> <description>": the output's name comes first.
        let (id, description) = rest.trim().split_once(' ').unwrap_or((rest.trim(), ""));
        (description.trim(), id)
    } else {
        // "<title> (<identifier>)"; the title may hold brackets of its own.
        match rest.rfind(" (") {
            Some(open) if rest.ends_with(')') => (rest[..open].trim(), &rest[open + 2..rest.len() - 1]),
            _ => (rest.trim(), ""),
        }
    };
    Some(Source { line: line.to_owned(), screen, name: name.to_owned(), id: id.to_owned() })
}

/// The picker runs on its own, started by the portal, so it and the app
/// leave each other notes in the runtime folder: what was picked last, and
/// what the app wants again without asking.
fn note(name: &str) -> Option<PathBuf> {
    let folder = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").filter(|value| !value.is_empty())?).join("tether");
    std::fs::create_dir_all(&folder).ok()?;
    Some(folder.join(name))
}

const PICKED: &str = "share-picked";
const AGAIN: &str = "share-again";
/// A request to share the same thing again counts only this long, so one
/// that was never used can't answer for some other app later.
const AGAIN_LASTS: Duration = Duration::from_secs(5);

/// Before asking the portal: forget the last pick, and leave word to take
/// `again` (a pick from before) without showing the picker.
pub fn prepare(again: Option<&str>) -> std::io::Result<()> {
    let missing = || std::io::Error::other("no runtime folder");
    let _ = std::fs::remove_file(note(PICKED).ok_or_else(missing)?);
    let request = note(AGAIN).ok_or_else(missing)?;
    match again {
        Some(line) => std::fs::write(request, line),
        None => {
            let _ = std::fs::remove_file(request);
            Ok(())
        }
    }
}

/// After the portal answered: what was picked, when it was this picker that
/// was asked.
pub fn picked() -> Option<String> {
    if let Some(request) = note(AGAIN) {
        let _ = std::fs::remove_file(request);
    }
    let path = note(PICKED)?;
    let line = std::fs::read_to_string(&path).ok()?;
    let _ = std::fs::remove_file(path);
    Some(line)
}

/// A picked window's foreign-toplevel identifier and title; `None` for a
/// screen.
pub fn window(line: &str) -> Option<(String, String)> {
    let source = parse(line).filter(|source| !source.screen)?;
    Some((source.id, source.name))
}

/// What the app wants shared again, used once.
fn wanted_again() -> Option<String> {
    let path = note(AGAIN)?;
    let written = std::fs::metadata(&path).ok()?.modified().ok()?;
    let line = std::fs::read_to_string(&path).ok()?;
    let _ = std::fs::remove_file(path);
    written.elapsed().is_ok_and(|age| age < AGAIN_LASTS).then_some(line)
}

/// The same screen or window as in `line`, from before: a window keeps its
/// identifier, but its title may have changed since.
fn same<'a>(sources: &'a [Source], line: &str) -> Option<&'a Source> {
    let wanted = parse(line)?;
    sources.iter().find(|source| source.screen == wanted.screen && !source.id.is_empty() && source.id == wanted.id)
}

fn answer(line: &str) -> glib::ExitCode {
    if let Some(path) = note(PICKED) {
        let _ = std::fs::write(path, line);
    }
    println!("{line}");
    glib::ExitCode::SUCCESS
}

pub fn run() -> glib::ExitCode {
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    let sources: Rc<Vec<Source>> = Rc::new(input.lines().filter_map(parse).collect());
    if let Some(line) = wanted_again() {
        // Gone means the window was closed: cancel rather than ask.
        return same(&sources, &line).map_or(glib::ExitCode::FAILURE, |source| answer(&source.line));
    }
    if sources.is_empty() {
        return glib::ExitCode::FAILURE;
    }
    let chosen: Rc<RefCell<Option<String>>> = Rc::default();
    let application = adw::Application::builder()
        .application_id(format!("{}.SharePicker", crate::APP_ID))
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    application.connect_startup(|_| crate::style::load());
    application.connect_activate(clone!(
        #[strong]
        sources,
        #[strong]
        chosen,
        move |application| show(application, sources.clone(), chosen.clone())
    ));
    application.run_with_args::<&str>(&[]);
    match chosen.take() {
        Some(line) => answer(&line),
        None => glib::ExitCode::FAILURE,
    }
}

fn show(application: &adw::Application, sources: Rc<Vec<Source>>, chosen: Rc<RefCell<Option<String>>>) {
    let flow = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::Single)
        .homogeneous(true)
        .min_children_per_line(3)
        .max_children_per_line(3)
        .column_spacing(12)
        .row_spacing(12)
        .margin_top(12)
        .margin_bottom(18)
        .margin_start(18)
        .margin_end(18)
        .valign(gtk::Align::Start)
        .activate_on_single_click(false)
        .build();
    for source in sources.iter() {
        flow.append(&card(source));
    }
    let scroller = gtk::ScrolledWindow::builder()
        .child(&flow)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .width_request(720)
        .height_request(440)
        .build();
    crate::look::Wheel::new(&scroller);

    let cancel = gtk::Button::with_label("Cancel");
    let share = gtk::Button::builder().label("Share").sensitive(false).build();
    share.add_css_class("suggested-action");
    let header = adw::HeaderBar::builder().show_start_title_buttons(false).show_end_title_buttons(false).build();
    header.pack_start(&cancel);
    header.pack_end(&share);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&scroller));

    // A fixed size, so tiling desktops float it instead of rearranging the
    // windows (and resizing the very window about to be shared).
    let window = adw::ApplicationWindow::builder()
        .application(application)
        .title("Share Your Screen")
        .resizable(false)
        .content(&toolbar)
        .build();

    let pick = Rc::new(clone!(
        #[weak]
        window,
        #[strong]
        sources,
        #[strong]
        chosen,
        move |index: usize| {
            if let Some(source) = sources.get(index) {
                *chosen.borrow_mut() = Some(source.line.clone());
            }
            window.close();
        }
    ));
    flow.connect_selected_children_changed(clone!(
        #[weak]
        share,
        move |flow| share.set_sensitive(!flow.selected_children().is_empty())
    ));
    flow.connect_child_activated(clone!(
        #[strong]
        pick,
        move |_, child| pick(child.index() as usize)
    ));
    share.connect_clicked(clone!(
        #[weak]
        flow,
        #[strong]
        pick,
        move |_| {
            if let Some(child) = flow.selected_children().first() {
                pick(child.index() as usize);
            }
        }
    ));
    cancel.connect_clicked(clone!(
        #[weak]
        window,
        move |_| window.close()
    ));
    let escape = gtk::ShortcutController::new();
    escape.add_shortcut(gtk::Shortcut::new(
        gtk::ShortcutTrigger::parse_string("Escape"),
        Some(gtk::CallbackAction::new(|widget, _| {
            if let Some(window) = widget.downcast_ref::<gtk::Window>() {
                window.close();
            }
            glib::Propagation::Stop
        })),
    ));
    window.add_controller(escape);

    // The first one (the screen) is ready to share with Enter.
    if let Some(first) = flow.child_at_index(0) {
        flow.select_child(&first);
        first.grab_focus();
    }
    window.present();
}

fn card(source: &Source) -> gtk::Widget {
    let preview = gtk::Picture::builder()
        .content_fit(gtk::ContentFit::Contain)
        .can_shrink(true)
        .width_request(200)
        .height_request(125)
        .build();
    let placeholder = gtk::Image::builder()
        .icon_name(if source.screen { "video-display-symbolic" } else { "window-new-symbolic" })
        .pixel_size(48)
        .build();
    placeholder.add_css_class("dim-label");
    let stack = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).build();
    stack.add_named(&placeholder, Some("icon"));
    stack.add_named(&preview, Some("preview"));
    stack.add_css_class("share-preview");
    stack.set_overflow(gtk::Overflow::Hidden);

    let title = if source.screen { "Entire Screen".to_owned() } else { source.name.clone() };
    let label = gtk::Label::builder()
        .label(&title)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .max_width_chars(26)
        .tooltip_text(&source.name)
        .build();
    let detail = gtk::Label::builder()
        .label(if source.screen { source.id.as_str() } else { "Window" })
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .max_width_chars(26)
        .build();
    detail.add_css_class("dim-label");
    detail.add_css_class("caption");

    let column = gtk::Box::new(gtk::Orientation::Vertical, 6);
    column.append(&stack);
    column.append(&label);
    column.append(&detail);
    column.set_margin_top(6);
    column.set_margin_bottom(6);
    column.update_property(&[gtk::accessible::Property::Label(&if source.screen {
        format!("Entire screen, {}", source.id)
    } else {
        format!("Window: {}", source.name)
    })]);

    let mut arguments = vec!["-s".to_owned(), "0.25".to_owned()];
    match (source.screen, source.id.is_empty()) {
        (_, true) => {}
        (true, false) => arguments.extend(["-o".to_owned(), source.id.clone()]),
        (false, false) => arguments.extend(["-T".to_owned(), source.id.clone()]),
    }
    if !source.id.is_empty() {
        arguments.push("-".to_owned());
        glib::spawn_future_local(clone!(
            #[weak]
            preview,
            #[weak]
            stack,
            async move {
                if let Some(texture) = snapshot(&arguments).await {
                    preview.set_paintable(Some(&texture));
                    stack.set_visible_child_name("preview");
                }
            }
        ));
    }
    column.upcast()
}

/// A small picture of the screen or window, from grim. A window that isn't
/// changing may never give one, so give up after a moment.
async fn snapshot(arguments: &[String]) -> Option<gdk::Texture> {
    let mut command: Vec<&std::ffi::OsStr> = vec!["grim".as_ref()];
    command.extend(arguments.iter().map(|argument| std::ffi::OsStr::new(argument.as_str())));
    let process =
        gio::Subprocess::newv(&command, gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE)
            .ok()?;
    let output = process.communicate_future(None);
    let timeout = glib::timeout_future(Duration::from_secs(3));
    futures_util::pin_mut!(output, timeout);
    match futures_util::future::select(output, timeout).await {
        futures_util::future::Either::Left((Ok((Some(png), _)), _)) => gdk::Texture::from_bytes(&png).ok(),
        futures_util::future::Either::Left(_) => None,
        futures_util::future::Either::Right(_) => {
            process.force_exit();
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Source, parse, same};

    #[test]
    fn finds_the_same_source_again() {
        let sources: Vec<Source> = ["Monitor: DP-1 Some Screen", "Window: New title (a1)", "Window: Other (b2)"]
            .iter()
            .filter_map(|line| parse(line))
            .collect();
        let found = |line| same(&sources, line).map(|source| source.line.as_str());
        assert_eq!(found("Window: Old (title) (a1)"), Some("Window: New title (a1)"));
        assert_eq!(found("Monitor: DP-1 Some Screen"), Some("Monitor: DP-1 Some Screen"));
        // Closed, or never had an identifier: nothing, not some other window.
        assert_eq!(found("Window: Other (c3)"), None);
        assert_eq!(found("Window: Other"), None);
    }
}
