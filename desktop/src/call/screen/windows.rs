use std::{cell::RefCell, rc::Rc};

use adw::prelude::*;
use anyhow::Context;
use gst::prelude::*;

use super::{SOUND_CHUNK, SOUND_RATE, Sound, win32};
use crate::{
    call::capture::{Capture, Outputs, WindowSize},
    zoom::px,
};

/// What the person picked to share.
#[derive(Clone)]
pub enum Choice {
    Monitor(u64),
    Window(u64),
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
        choices.push(Choice::Monitor(monitor.handle));
    }
    for window in win32::windows() {
        let row =
            adw::ActionRow::builder().title(gtk::glib::markup_escape_text(&window.title)).activatable(true).build();
        row.add_prefix(&gtk::Image::from_icon_name("focus-windows-symbolic"));
        list.append(&row);
        choices.push(Choice::Window(window.handle));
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
    usize::try_from(index).ok().and_then(|index| choices.into_iter().nth(index))
}

/// Whose sound a window share carries: the window's process and the ones
/// it started (browsers play sound from a child).
#[derive(Clone, Debug)]
pub struct App {
    pub pid: u32,
}

/// Nothing to hold open on Windows; only whose window it is.
pub struct Session {
    app: Option<App>,
}

impl Session {
    pub async fn close(self) {}

    /// Whose sound to share: a window's app, or with `None`, every app.
    pub fn app(&self) -> Option<App> {
        self.app.clone()
    }

    /// A capture that stops here stopped for good: the window was closed.
    pub fn again(&self) -> Option<Choice> {
        None
    }
}

pub async fn start(choice: Choice, mut outputs: Outputs) -> anyhow::Result<(Capture, Session)> {
    // Windows Graphics Capture can follow a single window; whole screens use
    // the default (DXGI desktop duplication), which works on more machines.
    let direct3d12 = match choice {
        Choice::Monitor(handle) => tokio::task::spawn_blocking(move || direct3d12_works(handle)).await?,
        Choice::Window(_) => false,
    };
    let (source, app) = match choice {
        Choice::Monitor(handle) if direct3d12 => (
            // An HDR screen comes as HDR, made SDR at the brightness Windows
            // shows ordinary windows at; then 8 bits, before leaving the GPU.
            format!(
                "d3d12screencapturesrc monitor-handle={handle} show-cursor=true ! d3d12convert ! \
                 video/x-raw(memory:D3D12Memory),format=BGRA"
            ),
            None,
        ),
        Choice::Monitor(handle) => (format!("d3d11screencapturesrc monitor-handle={handle} show-cursor=true"), None),
        Choice::Window(handle) => (
            format!("d3d11screencapturesrc name=screen capture-api=wgc window-handle={handle} show-cursor=true"),
            win32::window_process(handle).map(|pid| App { pid }),
        ),
    };
    tracing::info!(?app, "sharing");
    let size: Option<WindowSize> = match choice {
        Choice::Window(handle) => Some(Box::new(move || win32::window_size(handle))),
        Choice::Monitor(_) => None,
    };
    // There's no portal here to be careful with: the same capture starts over.
    outputs.on_stall = None;
    let capture = tokio::task::spawn_blocking(move || Capture::screen_from(&source, false, size, outputs)).await??;
    Ok((capture, Session { app }))
}

/// Whether the Direct3D 12 capture can share this screen. Unlike the
/// Direct3D 11 one, it handles HDR: that one's screens come out far too
/// bright, Windows' own conversion to 8 bits taking the HDR values as SDR.
fn direct3d12_works(monitor: u64) -> bool {
    if gst::init().is_err() || gst::ElementFactory::find("d3d12screencapturesrc").is_none() {
        return false;
    }
    let description = format!("d3d12screencapturesrc monitor-handle={monitor} ! fakesink");
    let Ok(pipeline) = gst::parse::launch(&description) else { return false };
    let works =
        pipeline.set_state(gst::State::Paused).is_ok() && pipeline.state(gst::ClockTime::from_seconds(3)).0.is_ok();
    let _ = pipeline.set_state(gst::State::Null);
    if !works {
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
