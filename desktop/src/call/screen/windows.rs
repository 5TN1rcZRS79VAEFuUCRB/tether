use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use adw::prelude::*;
use anyhow::Context;
use gst::prelude::*;

use super::{SOUND_CHUNK, SOUND_RATE, Sound, win32};
use crate::{
    call::{
        capture::{Capture, Care, Going, Lookout, Outputs},
        engine::{Cancelled, Frame},
    },
    zoom::px,
};

/// What the person picked to share.
#[derive(Clone)]
pub struct Choice {
    what: What,
    /// How often in a row its capture was started over because its picture
    /// held still, though it may well be meant to.
    doubts: Arc<AtomicU32>,
}

#[derive(Clone, Copy)]
enum What {
    Monitor(u64),
    Window(u64),
}

impl Choice {
    pub fn monitor(handle: u64) -> Self {
        Self { what: What::Monitor(handle), doubts: Arc::default() }
    }

    pub fn window(handle: u64) -> Self {
        Self { what: What::Window(handle), doubts: Arc::default() }
    }
}

/// Ask what to share. `None` if they cancel.
pub async fn pick(parent: &impl IsA<gtk::Widget>) -> Option<Choice> {
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::Single).css_classes(["boxed-list"]).build();
    let mut choices = Vec::new();
    let monitors = win32::monitors();
    let several = monitors.len() > 1;
    for (number, monitor) in monitors.iter().enumerate() {
        let title = if several { format!("Screen {}", number + 1) } else { "Entire screen".to_owned() };
        let subtitle = format!(
            "{} × {}{}",
            monitor.width,
            monitor.height,
            if monitor.primary && several { ", main screen" } else { "" }
        );
        let row = adw::ActionRow::builder().title(title).subtitle(subtitle).activatable(true).build();
        row.add_prefix(&gtk::Image::from_icon_name("video-display-symbolic"));
        list.append(&row);
        choices.push(Choice::monitor(monitor.handle));
    }
    for window in win32::windows() {
        let row =
            adw::ActionRow::builder().title(gtk::glib::markup_escape_text(&window.title)).activatable(true).build();
        row.add_prefix(&gtk::Image::from_icon_name("focus-windows-symbolic"));
        list.append(&row);
        choices.push(Choice::window(window.handle));
    }
    list.select_row(list.row_at_index(0).as_ref());
    let scroller = gtk::ScrolledWindow::builder()
        .child(&list)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .min_content_height(px(320))
        .max_content_height(px(480))
        .propagate_natural_height(true)
        .build();

    let dialog =
        adw::AlertDialog::new(Some("Share Your Screen"), Some("Others in the call will see it and hear its sound."));
    dialog.add_responses(&[("cancel", "Cancel"), ("share", "Share")]);
    dialog.set_response_appearance("share", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("share"));
    dialog.set_close_response("cancel");
    dialog.set_extra_child(Some(&scroller));
    // One click only picks a row, so that a slip doesn't show everyone the
    // wrong window. Double-click (or Enter) shares it straight away.
    list.set_activate_on_single_click(false);
    let activated = Rc::new(RefCell::new(None));
    list.connect_row_activated({
        let activated = activated.clone();
        let dialog = dialog.clone();
        move |_, row| {
            activated.replace(Some(row.index()));
            dialog.close();
        }
    });
    let response = dialog.choose_future(Some(parent)).await;
    let index = match (response.as_str(), activated.take()) {
        (_, Some(index)) => index,
        ("share", None) => list.selected_row()?.index(),
        _ => return None,
    };
    let choice = usize::try_from(index).ok().and_then(|index| choices.into_iter().nth(index))?;
    // Nobody can see it in the taskbar.
    if let What::Window(window) = choice.what
        && win32::is_minimised(window)
    {
        win32::bring_back(window);
    }
    Some(choice)
}

/// Whose sound a window share carries: the window's process and the ones
/// it started (browsers play sound from a child).
#[derive(Clone, Debug)]
pub struct App {
    pub pid: u32,
}

/// Nothing to hold open on Windows; only what it is and whose.
pub struct Session {
    choice: Choice,
    app: Option<App>,
}

impl Session {
    pub async fn close(self) {}

    /// Whose sound to share: a window's app, or with `None`, every app.
    pub fn app(&self) -> Option<App> {
        self.app.clone()
    }

    /// The same once more, in the way that's right then.
    pub fn again(&self) -> Option<Choice> {
        Some(self.choice.clone())
    }
}

/// How something shared can be captured just now.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    /// Windows' pictures of the window, whatever else lies over it.
    Window(u64),
    /// Everything on a screen.
    Screen(u64),
    /// Everything on the screen that a game has to itself: Windows has no
    /// pictures of its window then, and nothing else can be seen there.
    Alone { window: u64, screen: u64 },
    /// Not at all: a game has the screen to itself and lets nobody at its
    /// pictures. With the `window` if it's what's shared.
    Hidden { window: Option<u64>, screen: u64 },
    /// Not until the window is back from the taskbar.
    Minimised(u64),
}

impl Way {
    /// `None` if it's gone. Can take a moment.
    fn of(what: What) -> Option<Self> {
        let window = match what {
            What::Monitor(screen) if win32::is_taken(screen) && win32::is_hidden(screen) => {
                return Some(Self::Hidden { window: None, screen });
            }
            What::Monitor(screen) => return Some(Self::Screen(screen)),
            What::Window(window) => window,
        };
        Some(match win32::filled_by(window) {
            _ if !win32::exists(window) => return None,
            _ if win32::is_minimised(window) => Self::Minimised(window),
            Some(screen) if win32::is_hidden(screen) => Self::Hidden { window: Some(window), screen },
            Some(screen) if win32::is_taken(screen) => Self::Alone { window, screen },
            _ => Self::Window(window),
        })
    }

    /// Tells, asked again and again, when it isn't right any more.
    fn over(self, doubts: Arc<AtomicU32>) -> impl FnMut(Going) -> bool + Send + 'static {
        let mut since = None;
        let mut looked = None::<Instant>;
        let was_taken = matches!(self, Self::Screen(screen) if win32::is_taken(screen));
        move |going: Going| {
            let over = match self {
                Self::Window(window) => win32::filled_by(window).is_some_and(win32::is_taken),
                Self::Alone { window, screen } => !is_alone(window, screen),
                Self::Minimised(window) => !win32::is_minimised(window),
                Self::Hidden { window: Some(window), screen } => win32::filled_by(window) != Some(screen),
                Self::Hidden { window: None, screen } => !win32::is_taken(screen),
                // It may be hidden now.
                Self::Screen(screen) => !was_taken && win32::windows_hides() && win32::is_taken(screen),
            };
            if !over {
                since = None;
            } else if since.get_or_insert_with(Instant::now).elapsed() >= SETTLED {
                return true;
            }
            if !win32::windows_hides() {
                return false;
            }
            // Nothing says for certain that a game's pictures can't be had.
            // Where none come, look again: less and less often, as there may
            // be none.
            match self {
                Self::Window(window)
                    if going.still >= STILL && looked.is_none_or(|looked| looked.elapsed() >= 10 * STILL) =>
                {
                    let hidden = win32::filled_by(window).is_some_and(win32::is_hidden);
                    looked = Some(Instant::now());
                    hidden
                }
                Self::Alone { .. } | Self::Screen(_) => {
                    let doubtful = matches!(self, Self::Alone { .. }) || was_taken;
                    let patience = STILL * (1 << doubts.load(Ordering::Relaxed).min(5));
                    let doubt = doubtful && going.pictures < ENOUGH && going.still >= patience;
                    doubts.fetch_add(u32::from(doubt), Ordering::Relaxed);
                    doubt
                }
                Self::Hidden { screen, .. }
                    if going.still >= 3 * STILL && looked.is_none_or(|looked| looked.elapsed() >= going.still / 2) =>
                {
                    let shows = !win32::is_hidden(screen);
                    looked = Some(Instant::now());
                    shows
                }
                _ => false,
            }
        }
    }
}

/// Something has to have changed for this long, not just for a moment.
const SETTLED: Duration = Duration::from_millis(300);
/// No game holds still for longer than this, if it isn't stopped.
const STILL: Duration = Duration::from_secs(3);
/// Where that many different pictures came, more will.
const ENOUGH: u32 = 20;

/// Whether this window's program has the screen to itself.
fn is_alone(window: u64, screen: u64) -> bool {
    win32::filled_by(window) == Some(screen) && win32::is_taken(screen)
}

/// What everyone sees instead of a game that nothing can capture.
fn excuse() -> Option<Frame> {
    let picture = image::load_from_memory(include_bytes!("../../../data/hidden-game.webp")).ok()?.into_rgba8();
    Some(Frame { width: picture.width(), height: picture.height(), rgba: picture.into_raw().into() })
}

pub async fn start(choice: Choice, mut outputs: Outputs) -> anyhow::Result<(Capture, Session)> {
    let what = choice.what;
    let way = tokio::task::spawn_blocking(move || Way::of(what)).await?.ok_or(Cancelled)?;
    let app = match what {
        What::Window(handle) => win32::window_process(handle).map(|pid| App { pid }),
        What::Monitor(_) => None,
    };
    tracing::info!(?app, ?way, windows = crate::style::windows_build(), "sharing");
    let mut care = Care::default();
    // There's no portal here to be careful with: a capture that stalls starts
    // over itself. It's replaced when another way is right.
    if let Some(replace) = outputs.on_stall.take() {
        care.lookout = Some(Lookout { wrong: Box::new(way.over(choice.doubts.clone())), replace });
    }
    let capture = tokio::task::spawn_blocking(move || {
        let source = match way {
            Way::Hidden { .. } | Way::Minimised(_) => {
                let hidden = matches!(way, Way::Hidden { .. });
                if hidden {
                    (outputs.on_hidden)();
                }
                let lookout = care.lookout.context("nobody to replace it")?;
                return Capture::nothing(hidden.then(excuse).flatten(), lookout, outputs);
            }
            // Windows Graphics Capture can follow a single window; whole
            // screens use the default (DXGI desktop duplication), which works
            // on more machines.
            Way::Window(window) => {
                care.size = Some(Box::new(move || win32::window_size(window)));
                format!("d3d11screencapturesrc name=screen capture-api=wgc window-handle={window} show-cursor=true")
            }
            Way::Alone { window, screen } => {
                // What's there when the game lets go of the screen is nobody's
                // business.
                let mut not = Instant::now();
                care.shows = Some(Box::new(move || {
                    if !is_alone(window, screen) {
                        not = Instant::now();
                    }
                    not.elapsed() >= SETTLED
                }));
                whole(screen)
            }
            Way::Screen(screen) => whole(screen),
        };
        Capture::screen_from(&source, false, care, outputs)
    });
    Ok((capture.await??, Session { choice, app }))
}

/// The source for everything on a screen.
fn whole(screen: u64) -> String {
    if direct3d12_works(screen) {
        // An HDR screen comes as HDR, made SDR at the brightness Windows
        // shows ordinary windows at; then 8 bits, before leaving the GPU.
        format!(
            "d3d12screencapturesrc monitor-handle={screen} show-cursor=true ! d3d12convert ! \
             video/x-raw(memory:D3D12Memory),format=BGRA"
        )
    } else {
        format!("d3d11screencapturesrc monitor-handle={screen} show-cursor=true")
    }
}

/// Whether the Direct3D 12 capture can share this screen. Unlike the
/// Direct3D 11 one, it handles HDR: that one's screens come out far too
/// bright, Windows' own conversion to 8 bits taking the HDR values as SDR.
fn direct3d12_works(monitor: u64) -> bool {
    static WORKED: AtomicU64 = AtomicU64::new(0);
    if WORKED.load(Ordering::Relaxed) == monitor {
        return true;
    }
    if gst::init().is_err() || gst::ElementFactory::find("d3d12screencapturesrc").is_none() {
        return false;
    }
    let description = format!("d3d12screencapturesrc monitor-handle={monitor} ! fakesink");
    let Ok(pipeline) = gst::parse::launch(&description) else { return false };
    let works =
        pipeline.set_state(gst::State::Paused).is_ok() && pipeline.state(gst::ClockTime::from_seconds(3)).0.is_ok();
    let _ = pipeline.set_state(gst::State::Null);
    if works {
        WORKED.store(monitor, Ordering::Relaxed);
    } else {
        tracing::info!("Direct3D 12 capture unavailable; sharing through Direct3D 11");
    }
    works
}

/// A shared window's app (`app`), or everything this computer plays except
/// Tether itself (and anything it starts), so the call's own voices never
/// echo back to the others.
pub async fn sound(app: Option<&App>) -> anyhow::Result<Sound> {
    gst::init()?;
    let (mode, pid) = match app {
        Some(app) => ("include-process-tree", app.pid),
        None => ("exclude-process-tree", std::process::id()),
    };
    let pipeline = gst::parse::launch(&format!(
        "wasapi2src loopback=true loopback-mode={mode} loopback-target-pid={pid} low-latency=true ! \
         audioconvert ! audioresample ! \
         audio/x-raw,format=S16LE,rate={SOUND_RATE},channels=2,layout=interleaved ! \
         appsink name=sink sync=false"
    ))?
    .downcast::<gst::Pipeline>()
    .map_err(|_| anyhow::anyhow!("not a pipeline"))?;
    let sink =
        pipeline.by_name("sink").and_then(|sink| sink.downcast::<gst_app::AppSink>().ok()).context("no appsink")?;
    let (sender, chunks) = tokio::sync::mpsc::channel(50);
    let mut pending: Vec<i16> = Vec::with_capacity(SOUND_CHUNK * 4);
    sink.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_sample(move |sink| {
                let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                let Some(buffer) = sample.buffer() else { return Ok(gst::FlowSuccess::Ok) };
                let map = buffer.map_readable().map_err(|_| gst::FlowError::Error)?;
                pending.extend(map.as_slice().as_chunks::<2>().0.iter().map(|pair| i16::from_le_bytes(*pair)));
                while pending.len() >= SOUND_CHUNK {
                    let rest = pending.split_off(SOUND_CHUNK);
                    let chunk = std::mem::replace(&mut pending, rest);
                    // A full queue means the call fell behind: drop rather than lag.
                    if let Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) = sender.try_send(chunk) {
                        return Err(gst::FlowError::Eos);
                    }
                }
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );
    pipeline.set_state(gst::State::Playing).context("couldn't start recording the computer's sound")?;
    Ok(Sound { _keep: Box::new(Recording(pipeline)), chunks })
}

/// Stops the recording when dropped.
struct Recording(gst::Pipeline);

impl Drop for Recording {
    fn drop(&mut self) {
        let _ = self.0.set_state(gst::State::Null);
    }
}
