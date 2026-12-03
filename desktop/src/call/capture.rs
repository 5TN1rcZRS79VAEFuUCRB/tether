//! Video capture for calls: the camera and the screen. GStreamer captures,
//! converts each frame to I420 and hands it to WebRTC; a share of the frames
//! also goes to your own tile.

#[cfg(target_os = "linux")]
use std::os::fd::RawFd;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, anyhow};
use gst::prelude::*;
use gst_video::prelude::*;
use livekit::webrtc::{
    prelude::{I420Buffer, VideoBuffer, VideoFormatType, VideoFrame, VideoRotation},
    video_source::native::NativeVideoSource,
};

use super::engine::{Frame, FrameSlot};

pub const CAMERA_WIDTH: u32 = 1280;
pub const CAMERA_HEIGHT: u32 = 720;
pub const SCREEN_WIDTH: u32 = 1920;
pub const SCREEN_HEIGHT: u32 = 1080;
/// Send the last frame again when nothing new has come for this long.
const REPEAT_AFTER: Duration = Duration::from_secs(1);

/// Where frames go.
pub struct Outputs {
    pub video: NativeVideoSource,
    pub preview: FrameSlot,
    /// A preview frame is waiting.
    pub on_preview: Box<dyn Fn() + Send + Sync>,
    /// The capture stopped by itself: the camera went away, or the screen
    /// share was ended from outside the app.
    pub on_end: Box<dyn Fn() + Send + Sync>,
}

pub struct Capture {
    pipeline: gst::Pipeline,
    stopping: Arc<AtomicBool>,
}

/// The cameras to try, likeliest first, or a moving test pattern for test
/// rigs.
fn camera_sources() -> anyhow::Result<Vec<(String, gst::Element)>> {
    // Test rigs never reach a real camera, whichever switch they set.
    if std::env::var_os("TETHER_TEST_VIDEO").is_some() || std::env::var_os("TETHER_TEST_AUDIO").is_some() {
        let pattern = gst::ElementFactory::make("videotestsrc")
            .property("is-live", true)
            .property_from_str("pattern", "ball")
            .build()
            .context("no videotestsrc")?;
        return Ok(vec![("test pattern".into(), pattern)]);
    }
    let monitor = gst::DeviceMonitor::new();
    monitor.add_filter(Some("Video/Source"), None);
    // PipeWire's camera entries hide the direct ones by default; those can
    // fail ("target not found") where opening the device directly works.
    monitor.set_show_all_devices(true);
    monitor.start().context("couldn't look for cameras")?;
    let devices: Vec<gst::Device> = monitor.devices().into_iter().collect();
    monitor.stop();
    let mut cameras: Vec<(u32, String, gst::Element)> = devices
        .into_iter()
        .filter_map(|device| {
            let element = match device.create_element(None) {
                Ok(element) => element,
                Err(error) => {
                    tracing::warn!(camera = %device.display_name(), "couldn't open: {error}");
                    return None;
                }
            };
            let kind = element.factory().map(|factory| factory.name().to_string()).unwrap_or_default();
            let rank = camera_rank(&device, &kind);
            let name = format!("{} ({kind})", device.display_name());
            tracing::info!(camera = name, rank, "found a camera");
            Some((rank, name, element))
        })
        .collect();
    // The same camera often shows up more than once (directly and through
    // PipeWire), alongside infrared ones for face login: try the likeliest
    // first and move on when one won't start.
    cameras.sort_by_key(|(rank, _, _)| *rank);
    if cameras.is_empty() {
        anyhow::bail!("No camera found.");
    }
    Ok(cameras.into_iter().map(|(_, name, element)| (name, element)).collect())
}

/// Lower is better: ordinary cameras before infrared-only ones, and opened
/// directly (Video4Linux, Media Foundation) before through PipeWire.
fn camera_rank(device: &gst::Device, element: &str) -> u32 {
    let infrared = device.caps().is_some_and(|caps| {
        !caps.is_empty()
            && caps.iter().all(|structure| {
                structure.name() == "video/x-raw"
                    && structure.get::<&str>("format").is_ok_and(|format| format.starts_with("GRAY"))
            })
    });
    let way = match element {
        "pipewiresrc" => 1,
        _ => 0,
    };
    u32::from(infrared) * 10 + way
}

/// Screens have square pixels, whatever the source says: wlroots' portal
/// on a scaled screen reports 1/2147483647, which makes scaling overflow.
/// Only the format passed on is changed; asking the source for square
/// pixels instead makes it fail.
fn square_pixels(pipeline: &gst::Pipeline) {
    for source in pipeline.iterate_sources().into_iter().flatten() {
        let Some(pad) = source.static_pad("src") else { continue };
        pad.add_probe(gst::PadProbeType::EVENT_DOWNSTREAM, |_, info| {
            if let Some(gst::PadProbeData::Event(event)) = &mut info.data
                && let gst::EventView::Caps(caps) = event.view()
            {
                let mut caps = caps.caps_owned();
                for structure in caps.make_mut().iter_mut() {
                    structure.set("pixel-aspect-ratio", gst::Fraction::new(1, 1));
                }
                *event = gst::event::Caps::new(&caps);
            }
            gst::PadProbeReturn::Ok
        });
    }
}

/// When a shared window changes size the portal switches the stream to the
/// new size, and GStreamer's PipeWire source never delivers another frame
/// after that. Starting the pipeline over (on the same portal stream)
/// picks up the new size cleanly. Only the Linux screen source is named
/// "screen".
fn restart_on_resize(pipeline: &gst::Pipeline) {
    let Some(pad) = pipeline.by_name("screen").and_then(|source| source.static_pad("src")) else { return };
    let size = Mutex::new(None::<(i32, i32)>);
    let pipeline = pipeline.downgrade();
    pad.add_probe(gst::PadProbeType::EVENT_DOWNSTREAM, move |_, info| {
        if let Some(gst::PadProbeData::Event(event)) = &info.data
            && let gst::EventView::Caps(caps) = event.view()
            && let Some(structure) = caps.caps().structure(0)
            && let (Ok(width), Ok(height)) = (structure.get::<i32>("width"), structure.get::<i32>("height"))
        {
            let mut size = size.lock().unwrap();
            match *size {
                Some(old) if old != (width, height) => {
                    // The restart negotiates afresh and reports the size again.
                    *size = None;
                    if let Some(pipeline) = pipeline.upgrade() {
                        tracing::info!(width, height, "the shared window changed size; restarting the capture");
                        std::thread::spawn(move || {
                            let _ = pipeline.set_state(gst::State::Null);
                            let _ = pipeline.set_state(gst::State::Playing);
                        });
                    }
                }
                _ => *size = Some((width, height)),
            }
        }
        gst::PadProbeReturn::Ok
    });
}

/// What went wrong, from the pipeline's bus: GStreamer's message and its
/// details, which name the actual cause (busy, unsupported format, ...).
fn bus_error(pipeline: &gst::Pipeline) -> Option<String> {
    let bus = pipeline.bus()?;
    let message = bus.pop_filtered(&[gst::MessageType::Error])?;
    let gst::MessageView::Error(error) = message.view() else { return None };
    Some(match error.debug() {
        Some(debug) => format!("{} ({debug})", error.error()),
        None => error.error().to_string(),
    })
}

impl Capture {
    pub fn camera(outputs: Outputs) -> anyhow::Result<Self> {
        gst::init()?;
        // decodebin only links up reliably at the top level, so the camera
        // joins the parsed pipeline rather than the other way round.
        // Each camera in turn, until one gets as far as delivering a picture.
        let mut failures = Vec::new();
        for (name, source) in camera_sources()? {
            let pipeline = parse(&format!(
                "decodebin name=decode ! videoconvert ! videoscale add-borders=true ! \
                 video/x-raw,format=I420,width={CAMERA_WIDTH},height={CAMERA_HEIGHT},pixel-aspect-ratio=1/1 ! \
                 appsink name=sink sync=false max-buffers=1 drop=true"
            ))?;
            pipeline.add(&source)?;
            let decode = pipeline.by_name("decode").ok_or_else(|| anyhow!("no decodebin"))?;
            // Left to itself a camera picks its largest picture (5 megapixels
            // on some laptops), too much to decode 30 times a second only to
            // shrink it: ask for one no bigger than what's sent, compressed
            // first, any as a last resort.
            let size = format!("width=[1,{CAMERA_WIDTH}],height=[1,{CAMERA_HEIGHT}],framerate=[15/1,60/1]");
            let preferred: gst::Caps =
                format!("image/jpeg,{size}; video/x-raw,{size}; image/jpeg; video/x-raw").parse()?;
            source.link_filtered(&decode, &preferred)?;
            match Self::check_camera(&pipeline) {
                Ok(()) => {
                    tracing::info!(camera = name, "starting the camera");
                    return Self::run(pipeline, outputs, 2, "camera");
                }
                Err(error) => {
                    tracing::warn!(camera = name, "camera won't start: {error}");
                    failures.push(error);
                }
            }
        }
        Err(anyhow!("Couldn't start the camera: {}", failures.join("; ")))
    }

    /// Start a camera's pipeline briefly, frames going nowhere, to see that it
    /// works; it's left stopped either way.
    fn check_camera(pipeline: &gst::Pipeline) -> Result<(), String> {
        let started = pipeline.set_state(gst::State::Paused);
        let (result, _, _) = pipeline.state(gst::ClockTime::from_seconds(5));
        let error = bus_error(pipeline);
        let _ = pipeline.set_state(gst::State::Null);
        match (error, started.and(result)) {
            (Some(error), _) => Err(error),
            (None, Err(_)) => Err("it wouldn't open".into()),
            (None, Ok(_)) => Ok(()),
        }
    }

    /// A screen (or window) from the ScreenCast portal: `fd` is the portal's
    /// PipeWire connection and `node` the stream on it.
    #[cfg(target_os = "linux")]
    pub fn screen(fd: RawFd, node: u32, outputs: Outputs) -> anyhow::Result<Self> {
        Self::screen_from(
            &format!(
                "pipewiresrc name=screen fd={fd} path={node} do-timestamp=true keepalive-time=1000 \
                 resend-last=true always-copy=true"
            ),
            outputs,
        )
    }

    /// A screen from any GStreamer source `description`.
    pub fn screen_from(description: &str, outputs: Outputs) -> anyhow::Result<Self> {
        gst::init()?;
        // Windows captures into GPU memory; bring it back for converting.
        let download = if cfg!(windows) { "d3d11download ! " } else { "" };
        // Keep the screen's shape, at most 1080p, at most 30 frames a second.
        let pipeline = parse(&format!(
            "{description} ! videorate max-rate=30 drop-only=true ! {download}videoconvert ! videoscale ! \
             video/x-raw,format=I420,width=[16,{SCREEN_WIDTH}],height=[16,{SCREEN_HEIGHT}],pixel-aspect-ratio=1/1 ! \
             appsink name=sink sync=false max-buffers=1 drop=true"
        ))?;
        square_pixels(&pipeline);
        restart_on_resize(&pipeline);
        // A preview of your own screen is only a reminder; keep it cheap.
        Self::run(pipeline, outputs, 6, "screen")
    }

    fn run(pipeline: gst::Pipeline, outputs: Outputs, preview_every: u64, what: &str) -> anyhow::Result<Self> {
        let Outputs { video, preview, on_preview, on_end } = outputs;
        let sink = pipeline
            .by_name("sink")
            .and_then(|sink| sink.downcast::<gst_app::AppSink>().ok())
            .ok_or_else(|| anyhow!("no appsink"))?;
        // The newest frame, so it can be sent again while the picture holds
        // still: a window that isn't changing yields no frames at all, and
        // someone joining late would otherwise see nothing.
        let latest: Arc<Mutex<Option<(gst::Sample, Instant)>>> = Arc::default();
        let mut count = 0u64;
        sink.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample({
                    let (video, latest) = (video.clone(), latest.clone());
                    move |sink| {
                        let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                        let Some(i420) = sample_to_i420(&sample) else { return Ok(gst::FlowSuccess::Ok) };
                        count += 1;
                        if count == 1 || count.is_multiple_of(preview_every) {
                            let (width, height) = (i420.width(), i420.height());
                            let mut rgba = vec![0u8; (width * height * 4) as usize];
                            (&i420 as &dyn VideoBuffer).to_argb(
                                VideoFormatType::ABGR,
                                &mut rgba,
                                width * 4,
                                width as i32,
                                height as i32,
                            );
                            if preview.put(Frame { width, height, rgba }) {
                                on_preview();
                            }
                        }
                        send(&video, i420);
                        *latest.lock().unwrap() = Some((sample, Instant::now()));
                        Ok(gst::FlowSuccess::Ok)
                    }
                })
                .build(),
        );

        if pipeline.set_state(gst::State::Playing).is_err() {
            let error = bus_error(&pipeline);
            let _ = pipeline.set_state(gst::State::Null);
            return Err(anyhow!("The {what} couldn't start: {}", error.as_deref().unwrap_or("it wouldn't open")));
        }
        // Fail now, not silently later, when the device is busy or missing.
        let bus = pipeline.bus().ok_or_else(|| anyhow!("no bus"))?;
        let (result, state, _) = pipeline.state(gst::ClockTime::from_seconds(5));
        if let Some(error) = bus_error(&pipeline) {
            // What the source offered, to see why it didn't fit.
            for element in pipeline.iterate_elements().into_iter().flatten() {
                if let Some(caps) = element.static_pad("sink").and_then(|pad| pad.current_caps()) {
                    tracing::warn!(element = %element.name(), %caps, "{what}: format in");
                }
            }
            let _ = pipeline.set_state(gst::State::Null);
            return Err(anyhow!("The {what} couldn't start: {error}"));
        }
        // A window that isn't changing gives no frames at all, not even a
        // first one, so a screen still waiting for its first is fine.
        let waiting = what == "screen" && result == Ok(gst::StateChangeSuccess::Async);
        if result.is_err() || (state != gst::State::Playing && !waiting) {
            let _ = pipeline.set_state(gst::State::Null);
            tracing::warn!(?result, ?state, "{what} pipeline");
            return Err(anyhow!("The {what} didn't start."));
        }

        // Notice when it stops by itself.
        let stopping = Arc::new(AtomicBool::new(false));
        std::thread::spawn({
            let stopping = stopping.clone();
            move || {
                while !stopping.load(Ordering::Relaxed) {
                    std::thread::sleep(REPEAT_AFTER / 4);
                    let mut latest = latest.lock().unwrap();
                    let Some((sample, at)) = latest.as_mut() else { continue };
                    if at.elapsed() < REPEAT_AFTER {
                        continue;
                    }
                    *at = Instant::now();
                    if let Some(i420) = sample_to_i420(sample) {
                        send(&video, i420);
                    }
                }
            }
        });
        std::thread::spawn({
            let stopping = stopping.clone();
            let what = what.to_owned();
            move || {
                while !stopping.load(Ordering::Relaxed) {
                    let Some(message) = bus.timed_pop_filtered(
                        gst::ClockTime::from_mseconds(250),
                        &[gst::MessageType::Error, gst::MessageType::Eos],
                    ) else {
                        continue;
                    };
                    if stopping.load(Ordering::Relaxed) {
                        break;
                    }
                    if let gst::MessageView::Error(error) = message.view() {
                        tracing::warn!("{what} stopped: {}", error.error());
                    }
                    on_end();
                    break;
                }
            }
        });
        Ok(Self { pipeline, stopping })
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Relaxed);
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

fn parse(description: &str) -> anyhow::Result<gst::Pipeline> {
    gst::parse::launch(description)?.downcast::<gst::Pipeline>().map_err(|_| anyhow!("not a pipeline"))
}

/// Copy a GStreamer I420 frame into a WebRTC one, row by row (the strides
/// can differ).
fn sample_to_i420(sample: &gst::Sample) -> Option<I420Buffer> {
    let (buffer, caps) = (sample.buffer()?, sample.caps()?);
    let info = gst_video::VideoInfo::from_caps(caps).ok()?;
    let frame = gst_video::VideoFrameRef::from_buffer_ref_readable(buffer, &info).ok()?;
    Some(to_i420(&frame))
}

/// Hand a frame to WebRTC, stamped now: it's a live picture, even when it's
/// the same one again.
fn send(video: &NativeVideoSource, buffer: I420Buffer) {
    video.capture_frame(&VideoFrame {
        rotation: VideoRotation::VideoRotation0,
        timestamp_us: 0,
        frame_metadata: None,
        buffer,
    });
}

fn to_i420(frame: &gst_video::VideoFrameRef<&gst::BufferRef>) -> I420Buffer {
    let (width, height) = (frame.width(), frame.height());
    let mut i420 = I420Buffer::new(width, height);
    let (stride_y, stride_u, stride_v) = i420.strides();
    let strides = [stride_y as usize, stride_u as usize, stride_v as usize];
    let (y, u, v) = i420.data_mut();
    for (plane, target) in [y, u, v].into_iter().enumerate() {
        let Ok(source) = frame.plane_data(plane as u32) else { continue };
        let source_stride = frame.plane_stride()[plane] as usize;
        let rows = if plane == 0 { height } else { height.div_ceil(2) } as usize;
        let row_bytes = if plane == 0 { width } else { width.div_ceil(2) } as usize;
        for row in 0..rows {
            let from = &source[row * source_stride..row * source_stride + row_bytes];
            target[row * strides[plane]..row * strides[plane] + row_bytes].copy_from_slice(from);
        }
    }
    i420
}
