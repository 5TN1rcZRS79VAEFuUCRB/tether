//! Video capture for calls: the camera and the screen. GStreamer captures,
//! and each frame goes to WebRTC as I420; a share of the frames also goes to
//! your own tile.

#[cfg(target_os = "linux")]
use std::os::fd::RawFd;
use std::{
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, anyhow};
use gst::prelude::*;
use gst_video::prelude::*;
use livekit::webrtc::{
    native::yuv_helper,
    prelude::{I420Buffer, VideoBuffer, VideoFormatType, VideoFrame, VideoRotation},
    video_source::native::NativeVideoSource,
};

use super::{
    engine::{Frame, FrameSlot},
    pixels::Spare,
};

pub const CAMERA_WIDTH: u32 = 1280;
pub const CAMERA_HEIGHT: u32 = 720;
pub const SCREEN_WIDTH: u32 = 1920;
pub const SCREEN_HEIGHT: u32 = 1080;
/// A window smaller than this is enlarged: WebRTC would send it in one size
/// only, which the server takes for a weak connection. And the encoder can't
/// make pictures under 48 pixels wide or high, also not of a quarter of it.
const SCREEN_LEAST_WIDTH: u32 = 512;
const SCREEN_LEAST_HEIGHT: u32 = 288;
/// The colours everyone's WebRTC takes a video to be in. GStreamer's own choice
/// for anything as big as this is another one, with which reds arrived too dark
/// and greens too yellow.
const COLORS: &str = "bt601";
/// What [`screen_to_i420`] reads. A screen in any other format is converted to
/// one of these first.
const SCREEN_FORMATS: &str = "{BGRx,BGRA,RGBx,RGBA}";
/// Send the last frame again when nothing new has come for this long.
const REPEAT_AFTER: Duration = Duration::from_secs(1);
/// A screen that holds still gets sharper with every frame, so the first ones
/// come sooner.
const REPEAT_SOON: Duration = Duration::from_millis(130);
const REPEATS_SOON: u32 = 12;

/// The newest frame, when it came, when it was last sent, and how often again.
pub struct Newest {
    picture: I420Buffer,
    came: Instant,
    sent: Instant,
    again: u32,
}

impl Newest {
    fn new(picture: I420Buffer) -> Self {
        Self { picture, came: Instant::now(), sent: Instant::now(), again: 0 }
    }

    /// Whether this other one looks the same.
    fn is(&self, other: &I420Buffer) -> bool {
        (self.picture.width(), self.picture.height()) == (other.width(), other.height())
            && self.picture.data() == other.data()
    }
}

pub type Latest = Arc<Mutex<Option<Newest>>>;

/// Asks how big the shared window is now; `None` while it can't be seen.
pub type WindowSize = Box<dyn Fn() -> Option<(u32, u32)> + Send>;

/// What the capture has to see to itself where the desktop doesn't: on Windows.
#[derive(Default)]
pub struct Care {
    /// How big the window is.
    pub size: Option<WindowSize>,
    /// Asked when a picture comes: whether it may be shown to the others.
    pub shows: Option<Box<dyn FnMut() -> bool + Send>>,
    pub lookout: Option<Lookout>,
}

/// Sees when what's shared has to be captured in another way.
pub struct Lookout {
    /// Asked several times a second.
    pub wrong: Box<dyn FnMut(Going) -> bool + Send>,
    /// Told once that it is, when this capture has stopped. Another takes its
    /// place.
    pub replace: Box<dyn Fn() + Send + Sync>,
}

/// How a capture goes.
#[derive(Clone, Copy)]
#[cfg_attr(not(any(windows, test)), expect(dead_code, reason = "nobody looks out for anything on Linux"))]
pub struct Going {
    /// The picture hasn't changed for this long.
    pub still: Duration,
    /// How many different pictures there were.
    pub pictures: u32,
}

/// Where frames go.
pub struct Outputs {
    pub video: NativeVideoSource,
    pub preview: FrameSlot,
    /// Sent again while the picture holds still: a window that isn't
    /// changing yields no frames at all, and someone joining late would
    /// otherwise see nothing. A capture that replaces another starts with
    /// the other's, as its own first frame may be a while.
    pub latest: Latest,
    /// A preview frame is waiting.
    pub on_preview: Box<dyn Fn() + Send + Sync>,
    /// The capture stopped by itself: the camera went away, or the screen
    /// share was ended from outside the app.
    pub on_end: Box<dyn Fn() + Send + Sync>,
    /// A shared window's picture stopped after a size change, and it should
    /// be captured afresh. Without this, the same stream is started over,
    /// which can crash xdg-desktop-portal-wlr before 0.9: when it resumes
    /// with a frame still on order it orders another, and the compositor
    /// throws it out ("session already has a frame object").
    pub on_stall: Option<Box<dyn Fn() + Send + Sync>>,
    /// What's shared is a game that nothing can capture as it is now. The
    /// others are told so instead.
    #[cfg_attr(not(windows), expect(dead_code, reason = "Linux desktops show every game"))]
    pub on_hidden: Box<dyn Fn() + Send + Sync>,
    /// Gone when the capture isn't wanted any more, even before it started:
    /// a window that isn't changing can keep a start waiting for seconds.
    pub wanted: Weak<()>,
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
    let monitor = crate::media::device_monitor(&["Video/Source"]);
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
            if kind == "v4l2src" {
                keep_pace(&element);
            }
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
        if cfg!(target_os = "linux") && gst::ElementFactory::find("v4l2src").is_none() {
            anyhow::bail!("Cameras need the GStreamer good plugins (gst-plugins-good). Install them and try again.");
        }
        anyhow::bail!("No camera found.");
    }
    Ok(cameras.into_iter().map(|(_, name, element)| (name, element)).collect())
}

/// Many cameras take twice as long for each picture when it's dim, and come
/// down to 15 a second or fewer. For a call that's worse than a darker
/// picture: have this one keep its pace, as browsers do.
fn keep_pace(camera: &gst::Element) {
    let controls = gst::Structure::builder("controls")
        .field("exposure_dynamic_framerate", 0)
        // As older versions of Linux call it.
        .field("exposure_auto_priority", 0)
        .build();
    camera.set_property("extra-controls", controls);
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

/// Recover from a stream that stopped. When a shared window changes size, the
/// portal switches the stream to the new size, and with
/// xdg-desktop-portal-wlr before 0.9 no frame comes after that: it runs out
/// of buffers. Capturing afresh (see [`Outputs::on_stall`]) picks up the new
/// size cleanly. Some windows wobble in size by a pixel or two
/// many times a second (LibreWolf moves a hidden helper surface back and
/// forth), so restart only when frames really stopped after a change, and
/// at most once a second; a portal that copes gets no restarts at all.
///
/// Windows' capture throws away the frame that a new size comes with. A window
/// that holds still after that would go on looking as it did before, so there
/// `size` tells how big it is (see [`Watch::looks_old`]).
///
/// Whatever else may stop one shows where the source repeats itself: then even
/// a window that holds still gives a frame now and again (see
/// [`Watch::repeats`]).
/// Only sources that need any of this are named "screen".
fn watch_stream(
    pipeline: &gst::Pipeline,
    trim: Option<gst::Element>,
    size: Option<WindowSize>,
) -> Option<Arc<Mutex<Watch>>> {
    let source = pipeline.by_name("screen")?;
    let repeats =
        source.has_property_with_type(REPEATS_ITSELF, i32::static_type()) && source.property::<i32>(REPEATS_ITSELF) > 0;
    // With a trim, what reaches it: by then it's in a format that can be measured.
    let pad = trim.as_ref().and_then(|trim| trim.static_pad("sink")).or(source.static_pad("src"))?;
    let watch = Arc::new(Mutex::new(Watch { repeats, size, ..Default::default() }));
    pad.add_probe(gst::PadProbeType::EVENT_DOWNSTREAM | gst::PadProbeType::BUFFER, {
        let watch = watch.clone();
        move |_, info| {
            let mut watch = watch.lock().unwrap();
            match &info.data {
                Some(gst::PadProbeData::Event(event)) => {
                    if let gst::EventView::Caps(caps) = event.view()
                        && let Ok(video) = gst_video::VideoInfo::from_caps(caps.caps())
                    {
                        let size = (video.width(), video.height());
                        if watch.info.as_ref().is_some_and(|old| (old.width(), old.height()) != size) {
                            watch.size_changed();
                        }
                        watch.info = Some(video);
                        // A new size: the window's own area within it may have moved.
                        watch.measured = 0;
                        watch.area = None;
                    }
                }
                Some(gst::PadProbeData::Buffer(buffer)) => {
                    watch.frame_came();
                    if let Some(trim) = &trim {
                        let measured = watch.measured;
                        watch.measured += 1;
                        if measured < TRIM_MEASURE_FRAMES || measured.is_multiple_of(TRIM_RECHECK_EVERY) {
                            watch.trim(trim, buffer);
                        }
                    }
                }
                _ => {}
            }
            gst::PadProbeReturn::Ok
        }
    });
    Some(watch)
}

/// Frames measured for the window's area after the stream starts or
/// changes size, and then one in this many: anything drawn where the trim
/// cuts brings it back.
const TRIM_MEASURE_FRAMES: u32 = 8;
const TRIM_RECHECK_EVERY: u32 = 10;
/// What the trim can measure. Which format a window comes in depends on the
/// graphics driver (NVIDIA's gives RGB); any other is converted to one of these.
const TRIM_FORMATS: &str = "{BGRx,RGBx,xRGB,xBGR,BGRA,RGBA,ARGB,ABGR,RGB,BGR}";
/// Frames stopped after a size change for this long: start over.
const STALLED_AFTER: Duration = Duration::from_millis(400);
/// So do a source's repeats, which come every second.
const SILENT_AFTER: Duration = Duration::from_secs(3);
/// Never start over more often than this.
const RESTART_AT_MOST_EVERY: Duration = Duration::from_secs(1);
/// A stream that broke off is given up after so many without a frame.
const RESTARTS_IN_VAIN: u32 = 5;
/// After how many milliseconds without a new frame PipeWire's source sends the
/// last one again.
const REPEATS_ITSELF: &str = "keepalive-time";

#[derive(Default)]
struct Watch {
    info: Option<gst_video::VideoInfo>,
    /// The source sends the last frame again and again while nothing changes.
    repeats: bool,
    /// The size changed then and hasn't been followed by frames yet.
    resized: Option<Instant>,
    since_resize: u32,
    /// Asks how big the window is, where a new size may come without a frame.
    size: Option<WindowSize>,
    /// The size it had when that was last a reason to start over.
    tried: Option<(u32, u32)>,
    last_frame: Option<Instant>,
    last_restart: Option<Instant>,
    /// Restarts since the last frame.
    in_vain: u32,
    /// The stream broke off (see [`Watch::broke`]).
    broken: bool,
    /// Frames since the stream started or changed size.
    measured: u32,
    /// The drawn area so far: left, top, right, bottom (exclusive).
    area: Option<(u32, u32, u32, u32)>,
    /// What the trim cuts from each edge: left, top, right, bottom.
    cut: Option<(u32, u32, u32, u32)>,
}

impl Watch {
    fn size_changed(&mut self) {
        self.resized = Some(Instant::now());
        self.since_resize = 0;
    }

    fn frame_came(&mut self) {
        self.last_frame = Some(Instant::now());
        self.in_vain = 0;
        if self.resized.is_some() {
            self.since_resize += 1;
            // Frames keep coming at the new size: no restart needed.
            if self.since_resize >= 3 {
                self.resized = None;
            }
        }
    }

    /// Why it's time to start over, if it is.
    fn should_restart(&mut self) -> Option<&'static str> {
        if self.last_restart.is_some_and(|last| last.elapsed() < RESTART_AT_MOST_EVERY) {
            return None;
        }
        let quiet = self.last_frame.is_none_or(|last| last.elapsed() >= STALLED_AFTER);
        let changed = quiet && self.resized.is_some_and(|resized| resized.elapsed() >= STALLED_AFTER);
        let why = if changed || quiet && self.looks_old() {
            "the shared window changed size"
        } else if self.broken {
            "the shared window's stream broke off"
        } else if self.is_silent() {
            "nothing comes from the shared window"
        } else {
            return None;
        };
        self.resized = None;
        self.broken = false;
        // The restart negotiates afresh and reports the size again.
        self.info = None;
        self.last_restart = Some(Instant::now());
        self.in_vain += 1;
        Some(why)
    }

    /// The source gave up. Whether starting over may help.
    fn broke(&mut self) -> bool {
        self.broken = true;
        self.in_vain < RESTARTS_IN_VAIN
    }

    /// Whether not even repeats come any more. When starting over didn't help,
    /// it's given ever longer, up to 48 seconds.
    fn is_silent(&self) -> bool {
        let last = self.last_frame.max(self.last_restart);
        self.repeats
            && self.last_frame.is_some()
            && last.is_some_and(|last| last.elapsed() >= SILENT_AFTER * (1 << self.in_vain.min(4)))
    }

    /// Whether the last frame has another size than the window. Starting over
    /// for the same size a second time wouldn't change that.
    fn looks_old(&mut self) -> bool {
        let Some(info) = &self.info else { return false };
        let Some(size) = self.size.as_ref().and_then(|size| size()) else { return false };
        size != (info.width(), info.height()) && self.tried.replace(size) != Some(size)
    }

    /// Cut off the empty border some windows come with. wlroots desktops
    /// capture a window as everything it has drawn, so a window with
    /// surfaces outside its own area (LibreWolf keeps a hidden one 200
    /// pixels up and to the left; programs drawing their own shadows) comes
    /// padded with pixels that were never drawn, which arrive black.
    fn trim(&mut self, trim: &gst::Element, buffer: &gst::BufferRef) {
        let Some(info) = &self.info else { return };
        // Where a pixel's colour bytes are, in the formats of TRIM_FORMATS.
        let (size, color): (usize, [usize; 3]) = match info.format() {
            gst_video::VideoFormat::Rgb | gst_video::VideoFormat::Bgr => (3, [0, 1, 2]),
            gst_video::VideoFormat::Bgrx
            | gst_video::VideoFormat::Rgbx
            | gst_video::VideoFormat::Bgra
            | gst_video::VideoFormat::Rgba => (4, [0, 1, 2]),
            gst_video::VideoFormat::Xrgb
            | gst_video::VideoFormat::Xbgr
            | gst_video::VideoFormat::Argb
            | gst_video::VideoFormat::Abgr => (4, [1, 2, 3]),
            _ => return,
        };
        let Ok(frame) = gst_video::VideoFrameRef::from_buffer_ref_readable(buffer, info) else { return };
        let Ok(data) = frame.plane_data(0) else { return };
        let (width, height) = (info.width(), info.height());
        let stride = frame.plane_stride()[0] as usize;
        let Some(found) = drawn_area(data, stride, width, height, size, color) else { return };
        // A nearly blank frame says nothing.
        if found.2 - found.0 < 64 || found.3 - found.1 < 64 {
            return;
        }
        // Everything seen so far stays in.
        let area = match self.area {
            Some(old) => (old.0.min(found.0), old.1.min(found.1), old.2.max(found.2), old.3.max(found.3)),
            None => found,
        };
        self.area = Some(area);
        let cut = empty_edges(area, width, height);
        if self.cut == Some(cut) {
            return;
        }
        self.cut = Some(cut);
        let (left, top, right, bottom) = cut;
        if left + top + right + bottom > 0 {
            tracing::info!(width, height, left, top, right, bottom, "cropping the shared window's empty edges");
        }
        trim.set_property("left", left as i32);
        trim.set_property("top", top as i32);
        trim.set_property("right", right as i32);
        trim.set_property("bottom", bottom as i32);
    }
}

/// How much to cut from each edge (left, top, right, bottom) of a window's
/// picture whose drawn part is `area`. The empty bands come from the
/// window's shadow margins, which it has on every side, and from helper
/// surfaces it places above and to the left of itself, the same distance
/// both ways (LibreWolf: 200 pixels). The compositor fills them with
/// opaque black, exactly like a window's own black, so only cut what fits
/// that shape: as much from the top as from the left, and from the right
/// and bottom no more than from any other side. A black page or terminal
/// then keeps its own black edges.
fn empty_edges(area: (u32, u32, u32, u32), width: u32, height: u32) -> (u32, u32, u32, u32) {
    let near = area.0.min(area.1);
    let far = (width - area.2).min(height - area.3).min(near);
    // Even sizes, for the encoder's half-size colour planes: rather show
    // one empty pixel more than cut a drawn one.
    let even = |size: u32, mut near: u32, mut far: u32| {
        if (size - near - far) % 2 == 1 {
            if far > 0 {
                far -= 1;
            } else {
                near = near.saturating_sub(1);
            }
        }
        (near, far)
    };
    let (left, right) = even(width, near, far);
    let (top, bottom) = even(height, near, far);
    (left, top, right, bottom)
}

/// The part of a frame that isn't black: left, top, right, bottom
/// (exclusive). A pixel has `size` bytes; `color` says which are its colour.
fn drawn_area(
    data: &[u8],
    stride: usize,
    width: u32,
    height: u32,
    size: usize,
    color: [usize; 3],
) -> Option<(u32, u32, u32, u32)> {
    let (width, height) = (width as usize, height as usize);
    let drawn = |row: usize, column: usize| {
        let at = row * stride + column * size;
        data.get(at..at + size).is_some_and(|pixel| color.iter().any(|&byte| pixel[byte] != 0))
    };
    let row_drawn = |row: usize| (0..width).any(|column| drawn(row, column));
    let top = (0..height).find(|&row| row_drawn(row))?;
    let bottom = (top..height).rev().find(|&row| row_drawn(row))? + 1;
    let mut left = width;
    let mut right = 0;
    for row in top..bottom {
        if let Some(first) = (0..left).find(|&column| drawn(row, column)) {
            left = first;
        }
        if let Some(last) = (right..width).rev().find(|&column| drawn(row, column)) {
            right = last + 1;
        }
    }
    (left < right).then_some((left as u32, top as u32, right as u32, bottom as u32))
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

/// Whether a source was asked for its next frame while its format was being
/// changed. PipeWire's gives up then, as when anything makes the sound system
/// start its streams over.
fn is_unsettled(error: &gst::message::Error) -> bool {
    let flow = error.details().and_then(|details| details.get::<i32>("flow-return").ok());
    flow == Some(gst::ffi::GST_FLOW_NOT_NEGOTIATED)
}

impl Capture {
    pub fn camera(outputs: Outputs) -> anyhow::Result<Self> {
        gst::init()?;
        // decodebin only links up reliably at the top level, so the camera
        // joins the parsed pipeline rather than the other way round.
        // Each camera in turn, until one delivers a picture.
        let mut failures = Vec::new();
        for (name, source) in camera_sources()? {
            let pipeline = parse(&format!(
                "decodebin name=decode ! videoconvert ! videoscale add-borders=true ! \
                 video/x-raw,format=I420,colorimetry={COLORS},width={CAMERA_WIDTH},height={CAMERA_HEIGHT},\
                 pixel-aspect-ratio=1/1 ! \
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
            match Self::try_camera(&pipeline, &outputs.wanted) {
                Ok(()) => {
                    tracing::info!(camera = name, "starting the camera");
                    return Self::run(pipeline, outputs, 2, "camera", None, Care::default());
                }
                Err(error) => {
                    let _ = pipeline.set_state(gst::State::Null);
                    if outputs.wanted.strong_count() == 0 {
                        return Err(anyhow!("The camera isn't wanted any more."));
                    }
                    tracing::warn!(camera = name, "camera won't start: {error}");
                    failures.push(error);
                }
            }
        }
        if gst::ElementFactory::find("jpegdec").is_none() {
            failures.push("the GStreamer good plugins (gst-plugins-good) aren't installed".into());
        }
        Err(anyhow!("Couldn't start the camera: {}", failures.join("; ")))
    }

    /// Start a camera and wait for its first picture. It goes on running then:
    /// started a second time, one that sends its pictures uncompressed isn't
    /// linked to the rest any more ("not-linked"), as the pipeline's
    /// description only does that once.
    fn try_camera(pipeline: &gst::Pipeline, wanted: &Weak<()>) -> Result<(), String> {
        let sink =
            pipeline.by_name("sink").and_then(|sink| sink.downcast::<gst_app::AppSink>().ok()).ok_or("no appsink")?;
        let started = pipeline.set_state(gst::State::Playing);
        let asked = Instant::now();
        loop {
            if sink.try_pull_sample(gst::ClockTime::from_mseconds(100)).is_some() {
                return Ok(());
            }
            if let Some(error) = bus_error(pipeline) {
                return Err(error);
            }
            if started.is_err() || sink.is_eos() {
                return Err("it wouldn't open".into());
            }
            if wanted.strong_count() == 0 || asked.elapsed() >= Duration::from_secs(5) {
                return Err("it sends no pictures".into());
            }
        }
    }

    /// A screen (or window) from the ScreenCast portal: `fd` is the portal's
    /// PipeWire connection and `node` the stream on it.
    /// `window`: a single window rather than a whole screen.
    ///
    /// The desktop is asked for no more pictures than are sent: reading each
    /// one back from the graphics card costs a game dearly. One that can't
    /// do that sends them all.
    #[cfg(target_os = "linux")]
    pub fn screen(fd: RawFd, node: u32, window: bool, outputs: Outputs) -> anyhow::Result<Self> {
        Self::screen_from(
            &format!(
                "pipewiresrc name=screen fd={fd} path={node} do-timestamp=true keepalive-time=1000 \
                 resend-last=true always-copy=true ! \
                 capsfilter caps=\"video/x-raw,framerate=0/1,max-framerate=30/1;video/x-raw\""
            ),
            window,
            Care::default(),
            outputs,
        )
    }

    /// A screen from any GStreamer source `description`.
    pub fn screen_from(description: &str, window: bool, mut care: Care, outputs: Outputs) -> anyhow::Result<Self> {
        gst::init()?;
        // Windows captures into GPU memory; bring it back for converting.
        let download = if !cfg!(windows) {
            ""
        } else if description.starts_with("d3d12") {
            "d3d12download ! "
        } else {
            "d3d11download ! "
        };
        // A window may come with an empty border to cut off (Linux only).
        // Without the plugin for that, share it border and all.
        let crop = window && cfg!(target_os = "linux") && gst::ElementFactory::find("videocrop").is_some();
        let trim = if crop {
            format!("videoconvert dither=none ! video/x-raw,format={TRIM_FORMATS} ! videocrop name=trim ! ")
        } else {
            String::new()
        };
        // At most 30 frames a second. `screen_to_i420` does the rest: it takes a
        // quarter of the time videoconvert and videoscale need.
        let pipeline = parse(&format!(
            "{description} ! {trim}videorate max-rate=30 drop-only=true ! {download}videoconvert dither=none ! \
             video/x-raw,format={SCREEN_FORMATS} ! \
             appsink name=sink sync=false max-buffers=1 drop=true"
        ))?;
        square_pixels(&pipeline);
        let watch = watch_stream(&pipeline, pipeline.by_name("trim"), care.size.take());
        // A preview of your own screen is only a reminder; keep it cheap.
        Self::run(pipeline, outputs, 6, "screen", watch, care)
    }

    /// Nothing is captured for now. What came last stays, or `picture` takes
    /// its place, until the `lookout` says that there's something.
    #[cfg(any(windows, test))]
    pub fn nothing(picture: Option<Frame>, lookout: Lookout, outputs: Outputs) -> anyhow::Result<Self> {
        gst::init()?;
        let Outputs { video, preview, latest, on_preview, .. } = outputs;
        if let Some(picture) = picture {
            let i420 = rgba_to_i420(&picture);
            if preview.put(picture) {
                on_preview();
            }
            let mut latest = latest.lock().unwrap();
            send(&video, &i420);
            *latest = Some(Newest::new(i420));
        }
        let (pipeline, stopping) = (gst::Pipeline::new(), Arc::new(AtomicBool::new(false)));
        let keeper = Keeper {
            pipeline: pipeline.downgrade(),
            video,
            latest,
            pictures: Arc::default(),
            started: Instant::now(),
            soon: REPEATS_SOON,
            watch: None,
            on_stall: None,
            lookout: Some(lookout),
            stopping: stopping.clone(),
        };
        std::thread::spawn(move || keeper.run());
        Ok(Self { pipeline, stopping })
    }

    fn run(
        pipeline: gst::Pipeline,
        outputs: Outputs,
        preview_every: u64,
        what: &str,
        watch: Option<Arc<Mutex<Watch>>>,
        care: Care,
    ) -> anyhow::Result<Self> {
        let Outputs { video, preview, latest, on_preview, on_end, on_stall, wanted, .. } = outputs;
        let Care { mut shows, lookout, .. } = care;
        let sink = pipeline
            .by_name("sink")
            .and_then(|sink| sink.downcast::<gst_app::AppSink>().ok())
            .ok_or_else(|| anyhow!("no appsink"))?;
        let (mut count, spare, mut full) = (0u64, Spare::default(), None);
        let pictures = Arc::new(AtomicU32::new(0));
        sink.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample({
                    let (video, latest, pictures) = (video.clone(), latest.clone(), pictures.clone());
                    move |sink| {
                        let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                        if shows.as_mut().is_some_and(|shows| !shows()) {
                            return Ok(gst::FlowSuccess::Ok);
                        }
                        let Some(i420) = sample_to_i420(&sample, &mut full) else { return Ok(gst::FlowSuccess::Ok) };
                        // Windows gives a screen that holds still as often as any other.
                        if latest.lock().unwrap().as_ref().is_some_and(|newest| newest.is(&i420)) {
                            return Ok(gst::FlowSuccess::Ok);
                        }
                        pictures.fetch_add(1, Ordering::Relaxed);
                        count += 1;
                        if count == 1 || count.is_multiple_of(preview_every) {
                            let (width, height) = (i420.width(), i420.height());
                            let mut rgba = spare.pixels((width * height * 4) as usize);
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
                        // Locked first, so the one before can't be sent again
                        // after this one.
                        let mut latest = latest.lock().unwrap();
                        send(&video, &i420);
                        *latest = Some(Newest::new(i420));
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
        let asked = Instant::now();
        let (result, state) = loop {
            let (result, state, _) = pipeline.state(gst::ClockTime::from_mseconds(100));
            if wanted.strong_count() == 0 {
                let _ = pipeline.set_state(gst::State::Null);
                return Err(anyhow!("The {what} isn't wanted any more."));
            }
            if result != Ok(gst::StateChangeSuccess::Async) || asked.elapsed() >= Duration::from_secs(5) {
                break (result, state);
            }
        };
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
        let soon = if what == "screen" { REPEATS_SOON } else { 0 };
        // What can start over in its place.
        let mends = watch.clone().filter(|_| on_stall.is_none());
        let keeper = Keeper {
            pipeline: pipeline.downgrade(),
            video,
            latest,
            pictures,
            started: Instant::now(),
            soon,
            watch,
            on_stall,
            lookout,
            stopping: stopping.clone(),
        };
        std::thread::spawn(move || keeper.run());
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
                        if is_unsettled(error)
                            && let Some(watch) = &mends
                            && watch.lock().unwrap().broke()
                        {
                            continue;
                        }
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
        stop(&self.pipeline);
    }
}

/// How long to wait for a capture to stop.
const STOPS_WITHIN: Duration = Duration::from_secs(2);

/// Stops one for good. When a game that had the screen to itself crashes,
/// Windows holds on to whoever copies the screen for up to 20 seconds, for
/// which it stands still itself. Nobody waits for that.
fn stop(pipeline: &gst::Pipeline) {
    let (tell, stopped) = std::sync::mpsc::channel();
    let pipeline = pipeline.clone();
    std::thread::spawn(move || {
        let _ = pipeline.set_state(gst::State::Null);
        let _ = tell.send(());
    });
    if stopped.recv_timeout(STOPS_WITHIN).is_err() {
        tracing::warn!("the system holds on to a capture; not waiting for it");
    }
}

/// Sees to it that pictures go on coming: the newest is sent again while it
/// holds still, and a capture that stopped is started over or replaced.
struct Keeper {
    pipeline: gst::glib::WeakRef<gst::Pipeline>,
    video: NativeVideoSource,
    latest: Latest,
    /// How many different ones came.
    pictures: Arc<AtomicU32>,
    started: Instant,
    /// How many times each is sent again soon.
    soon: u32,
    watch: Option<Arc<Mutex<Watch>>>,
    on_stall: Option<Box<dyn Fn() + Send + Sync>>,
    lookout: Option<Lookout>,
    stopping: Arc<AtomicBool>,
}

impl Keeper {
    fn run(mut self) {
        let mut wait = Duration::ZERO;
        while !self.stopping.load(Ordering::Relaxed) {
            std::thread::sleep(wait.clamp(REPEAT_SOON / 10, REPEAT_AFTER / 4));
            self.mend();
            wait = self.repeat();
        }
    }

    fn mend(&mut self) {
        if self.is_wrong() {
            let (Some(lookout), Some(pipeline)) = (self.lookout.take(), self.pipeline.upgrade()) else { return };
            tracing::info!("what's shared needs another way of capturing it");
            // Now, not when the next one is there: some of what it may be
            // can't be captured twice.
            stop(&pipeline);
            self.watch = None;
            (lookout.replace)();
            return;
        }
        // Let go of before the pipeline stops: its frames want it too.
        let why = self.watch.as_ref().and_then(|watch| watch.lock().unwrap().should_restart());
        if let Some(why) = why
            && let Some(pipeline) = self.pipeline.upgrade()
        {
            tracing::info!("{why}; capturing it afresh");
            if let Some(on_stall) = &self.on_stall {
                // Still connected, so the desktop sees a capture
                // all along, but at rest: one that runs on can
                // crash the portal at the next size change.
                let _ = pipeline.set_state(gst::State::Paused);
                on_stall();
            } else {
                let _ = pipeline.set_state(gst::State::Null);
                let _ = pipeline.set_state(gst::State::Playing);
            }
        }
    }

    fn is_wrong(&mut self) -> bool {
        let Some(lookout) = &mut self.lookout else { return false };
        // The newest may be from the capture before this one.
        let came = self.latest.lock().unwrap().as_ref().map(|newest| newest.came);
        let still = came.map_or(self.started, |came| came.max(self.started)).elapsed();
        (lookout.wrong)(Going { still, pictures: self.pictures.load(Ordering::Relaxed) })
    }

    /// Sends the newest again when it's time, and tells how long until it is.
    fn repeat(&self) -> Duration {
        let mut latest = self.latest.lock().unwrap();
        let Some(newest) = latest.as_mut() else { return REPEAT_AFTER };
        let after = if newest.again < self.soon { REPEAT_SOON } else { REPEAT_AFTER };
        let wait = after.saturating_sub(newest.sent.elapsed());
        if wait.is_zero() {
            newest.sent = Instant::now();
            newest.again += 1;
            send(&self.video, &newest.picture);
        }
        wait
    }
}

/// The pipeline goes by the computer's own clock, not by one that comes with
/// what's captured. PipeWire's source (1.6) offers one that jumps back whenever
/// its stream stops for a moment, on Plasma by as long as the capture has run:
/// that's each time a shared window changes its size. Every picture after that
/// was held back for as long.
fn parse(description: &str) -> anyhow::Result<gst::Pipeline> {
    let pipeline =
        gst::parse::launch(description)?.downcast::<gst::Pipeline>().map_err(|_| anyhow!("not a pipeline"))?;
    pipeline.use_clock(Some(&gst::SystemClock::obtain()));
    Ok(pipeline)
}

/// A frame as WebRTC wants it: a camera's as it is, a screen's (in one of
/// [`SCREEN_FORMATS`]) in the size it's sent in. `full` is for the next one
/// what this one leaves behind.
fn sample_to_i420(sample: &gst::Sample, full: &mut Option<I420Buffer>) -> Option<I420Buffer> {
    let (buffer, caps) = (sample.buffer()?, sample.caps()?);
    let info = gst_video::VideoInfo::from_caps(caps).ok()?;
    let frame = gst_video::VideoFrameRef::from_buffer_ref_readable(buffer, &info).ok()?;
    if frame.format() != gst_video::VideoFormat::I420 {
        return screen_to_i420(&frame, full);
    }
    let mut i420 = I420Buffer::new(frame.width(), frame.height());
    let to = planes(&mut i420);
    for (plane, to) in to.into_iter().enumerate() {
        to.put(frame.plane_data(plane as u32).ok()?, frame.plane_stride()[plane] as usize);
    }
    Some(i420)
}

/// A picture of Tether's own.
#[cfg(any(windows, test))]
fn rgba_to_i420(picture: &Frame) -> I420Buffer {
    let (width, height) = (picture.width, picture.height);
    let mut i420 = I420Buffer::new(width, height);
    let (stride_y, stride_u, stride_v) = i420.strides();
    let (y, u, v) = i420.data_mut();
    yuv_helper::abgr_to_i420(
        &picture.rgba,
        width * 4,
        y,
        stride_y,
        u,
        stride_u,
        v,
        stride_v,
        width as i32,
        height as i32,
    );
    i420
}

/// Hand a frame to WebRTC, stamped now: it's a live picture, even when it's
/// the same one again.
fn send(video: &NativeVideoSource, buffer: &I420Buffer) {
    video.capture_frame(&VideoFrame {
        rotation: VideoRotation::VideoRotation0,
        timestamp_us: 0,
        frame_metadata: None,
        buffer,
    });
}

/// A screen that's sent smaller is first converted in its own size, 12 MB at
/// 4K: each one into `full`, where the one before was.
fn screen_to_i420(
    frame: &gst_video::VideoFrameRef<&gst::BufferRef>,
    full: &mut Option<I420Buffer>,
) -> Option<I420Buffer> {
    use gst_video::VideoFormat::{Bgra, Bgrx, Rgba, Rgbx};
    // libyuv names formats by word order: its "ARGB" is B, G, R, A in memory.
    let convert = match frame.format() {
        Bgrx | Bgra => yuv_helper::argb_to_i420,
        Rgbx | Rgba => yuv_helper::abgr_to_i420,
        _ => return None,
    };
    let Fit { picture, whole } = Fit::new(frame.width(), frame.height());
    // Up to three pixels at the edge are left out rather than blurring it all.
    let as_it_is = (frame.width() & !3, frame.height() & !3) == picture;
    let (width, height) = if as_it_is { picture } else { (frame.width(), frame.height()) };
    let before = full.take().filter(|full| (full.width(), full.height()) == (width, height));
    let mut i420 = before.unwrap_or_else(|| I420Buffer::new(width, height));
    let (stride_y, stride_u, stride_v) = i420.strides();
    let (y, u, v) = i420.data_mut();
    let (from, stride) = (frame.plane_data(0).ok()?, frame.plane_stride()[0] as u32);
    convert(from, stride, y, stride_y, u, stride_u, v, stride_v, width as i32, height as i32);
    if !as_it_is {
        let smaller = i420.scale(picture.0 as i32, picture.1 as i32);
        *full = Some(std::mem::replace(&mut i420, smaller));
    }
    Some(if whole == picture { i420 } else { on_black(&i420, whole) })
}

/// How big a screen or window is sent: in its own shape, at most 1080p, and
/// not too small. All sides can be divided by 4, as the smallest size WebRTC
/// sends is a quarter of it.
#[derive(Debug, PartialEq)]
struct Fit {
    picture: (u32, u32),
    /// With the black edges that something very narrow needs.
    whole: (u32, u32),
}

impl Fit {
    fn new(width: u32, height: u32) -> Self {
        let (across, down) = (f64::from(width), f64::from(height));
        let least = (f64::from(SCREEN_LEAST_WIDTH) / across).max(f64::from(SCREEN_LEAST_HEIGHT) / down);
        let most = (f64::from(SCREEN_WIDTH) / across).min(f64::from(SCREEN_HEIGHT) / down);
        let scale = least.max(1.0).min(most);
        let picture = if scale == 1.0 {
            (width & !3, height & !3)
        } else {
            let side = |side: f64| ((side * scale / 4.0).round() as u32).max(1) * 4;
            (side(across), side(down))
        };
        Self { picture, whole: (picture.0.max(SCREEN_LEAST_WIDTH), picture.1.max(SCREEN_LEAST_HEIGHT)) }
    }
}

/// A picture in the middle of something black.
fn on_black(picture: &I420Buffer, (width, height): (u32, u32)) -> I420Buffer {
    let mut whole = I420Buffer::new(width, height);
    // Even, so that the colours stay where they belong.
    let (left, top) = (((width - picture.width()) / 2) & !1, ((height - picture.height()) / 2) & !1);
    let (y, u, v) = picture.data();
    let (stride_y, stride_u, stride_v) = picture.strides();
    let from = [(y, stride_y, 1, 16), (u, stride_u, 2, 128), (v, stride_v, 2, 128)];
    for (to, (data, stride, part, black)) in planes(&mut whole).into_iter().zip(from) {
        to.data.fill(black);
        let (left, top) = ((left / part) as usize, (top / part) as usize);
        let inside = Plane {
            data: &mut to.data[top * to.stride + left..],
            stride: to.stride,
            across: picture.width().div_ceil(part) as usize,
            rows: picture.height().div_ceil(part) as usize,
        };
        inside.put(data, stride as usize);
    }
    whole
}

/// Brightness or one of the colours of a picture.
struct Plane<'a> {
    data: &'a mut [u8],
    stride: usize,
    across: usize,
    rows: usize,
}

impl Plane<'_> {
    /// Copy it from somewhere with another stride.
    fn put(self, from: &[u8], stride: usize) {
        for (to, from) in self.data.chunks_mut(self.stride).zip(from.chunks(stride)).take(self.rows) {
            to[..self.across].copy_from_slice(&from[..self.across]);
        }
    }
}

fn planes(i420: &mut I420Buffer) -> [Plane<'_>; 3] {
    let (width, height) = (i420.width() as usize, i420.height() as usize);
    let (stride_y, stride_u, stride_v) = i420.strides();
    let (y, u, v) = i420.data_mut();
    let (across, rows) = (width.div_ceil(2), height.div_ceil(2));
    [
        Plane { data: y, stride: stride_y as usize, across: width, rows: height },
        Plane { data: u, stride: stride_u as usize, across, rows },
        Plane { data: v, stride: stride_v as usize, across, rows },
    ]
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            Arc, Mutex,
            atomic::{AtomicBool, Ordering},
        },
        time::{Duration, Instant},
    };

    use livekit::webrtc::{prelude::VideoResolution, video_source::native::NativeVideoSource};

    use super::{
        Capture, Care, Fit, Frame, FrameSlot, Going, Latest, Lookout, Outputs, RESTARTS_IN_VAIN, SILENT_AFTER,
        STALLED_AFTER, STOPS_WITHIN, Watch, drawn_area, empty_edges, screen_to_i420,
    };

    /// Shared windows that keep moving while they change size are left alone.
    #[test]
    fn a_window_that_goes_on_when_resized_is_left_alone() {
        let mut watch = Watch { repeats: true, ..Default::default() };
        watch.frame_came();
        assert_eq!(watch.should_restart(), None, "nothing changed");
        watch.size_changed();
        for _ in 0..3 {
            watch.frame_came();
        }
        std::thread::sleep(STALLED_AFTER + Duration::from_millis(20));
        assert_eq!(watch.should_restart(), None);
    }

    /// No frames at all at the new size: start over, once.
    #[test]
    fn a_window_that_stops_when_resized_is_captured_afresh() {
        let mut watch = Watch::default();
        watch.frame_came();
        watch.size_changed();
        std::thread::sleep(STALLED_AFTER + Duration::from_millis(20));
        assert!(watch.should_restart().is_some());
        assert_eq!(watch.should_restart(), None, "once is enough");
    }

    /// Where the last frame is sent again and again, nothing at all means that
    /// something is wrong. Elsewhere the window may only hold still.
    #[test]
    fn a_stream_that_falls_silent_is_captured_afresh() {
        let ago = |time| Instant::now().checked_sub(time);
        for repeats in [true, false] {
            let mut watch = Watch { repeats, ..Default::default() };
            assert_eq!(watch.should_restart(), None, "it may be a while until the first");
            watch.last_frame = ago(SILENT_AFTER / 2);
            assert_eq!(watch.should_restart(), None);
            watch.last_frame = ago(SILENT_AFTER);
            assert_eq!(watch.should_restart().is_some(), repeats);
        }
        // It's given longer each time, until something comes.
        let mut watch = Watch { repeats: true, last_frame: ago(SILENT_AFTER * 4), ..Default::default() };
        for (after, restarts) in [(3, true), (3, false), (6, true), (6, false), (12, true)] {
            watch.last_restart = ago(Duration::from_secs(after));
            assert_eq!(watch.should_restart().is_some(), restarts, "after {after} s");
        }
        watch.frame_came();
        watch.last_frame = ago(SILENT_AFTER);
        watch.last_restart = watch.last_frame;
        assert!(watch.should_restart().is_some());
    }

    /// A stream that broke off is started over at once, but not for ever.
    #[test]
    fn a_stream_that_broke_off_is_captured_afresh() {
        let mut watch = Watch::default();
        watch.frame_came();
        for _ in 0..RESTARTS_IN_VAIN {
            assert!(watch.broke());
            assert!(watch.should_restart().is_some());
            assert_eq!(watch.should_restart(), None, "once is enough");
            watch.last_restart = None;
        }
        assert!(!watch.broke());
        watch.frame_came();
        assert!(watch.broke());
    }

    /// A clock like the one that PipeWire's source brings along, which jumps
    /// back, and something that offers it to the pipeline.
    mod jumps {
        use std::sync::{
            LazyLock,
            atomic::{AtomicU64, Ordering},
        };

        use gst::{glib, prelude::*, subclass::prelude::*};

        #[derive(Default)]
        pub struct Clock {
            started: AtomicU64,
        }

        #[glib::object_subclass]
        impl ObjectSubclass for Clock {
            const NAME: &'static str = "TetherJumpingClock";
            type Type = super::JumpingClock;
            type ParentType = gst::SystemClock;
        }

        impl ObjectImpl for Clock {}
        impl GstObjectImpl for Clock {}
        impl SystemClockImpl for Clock {}
        impl ClockImpl for Clock {
            fn internal_time(&self) -> gst::ClockTime {
                let now = self.parent_internal_time();
                let _ = self.started.compare_exchange(0, now.nseconds(), Ordering::Relaxed, Ordering::Relaxed);
                let since = now.nseconds() - self.started.load(Ordering::Relaxed);
                now - gst::ClockTime::from_seconds(if since < 500_000_000 { 0 } else { 60 })
            }
        }

        #[derive(Default)]
        pub struct Offers;

        #[glib::object_subclass]
        impl ObjectSubclass for Offers {
            const NAME: &'static str = "TetherOffersClock";
            type Type = super::OffersClock;
            type ParentType = gst::Element;
        }

        impl ObjectImpl for Offers {
            fn constructed(&self) {
                self.parent_constructed();
                self.obj().set_element_flags(gst::ElementFlags::PROVIDE_CLOCK);
            }
        }
        impl GstObjectImpl for Offers {}
        impl ElementImpl for Offers {
            fn metadata() -> Option<&'static gst::subclass::ElementMetadata> {
                static METADATA: LazyLock<gst::subclass::ElementMetadata> =
                    LazyLock::new(|| gst::subclass::ElementMetadata::new("Clock", "Generic", "For a test", "Tether"));
                Some(&METADATA)
            }
            fn provide_clock(&self) -> Option<gst::Clock> {
                Some(glib::Object::new::<super::JumpingClock>().upcast())
            }
        }
    }

    gst::glib::wrapper! {
        pub struct JumpingClock(ObjectSubclass<jumps::Clock>) @extends gst::SystemClock, gst::Clock, gst::Object;
    }

    gst::glib::wrapper! {
        pub struct OffersClock(ObjectSubclass<jumps::Offers>) @extends gst::Element, gst::Object;
    }

    /// Pictures go on coming when a clock that comes with the source jumps back.
    #[test]
    fn a_sources_own_clock_holds_nothing_back() {
        use gst::prelude::*;
        gst::init().unwrap();
        gst::Element::register(None, "offersclock", gst::Rank::NONE, OffersClock::static_type()).unwrap();
        let latest = Latest::default();
        let wanted = Arc::new(());
        let outputs = nowhere(&latest, &wanted);
        let source = "offersclock videotestsrc is-live=true pattern=ball ! identity name=other";
        let _capture = Capture::screen_from(source, false, Care::default(), outputs).unwrap();
        let picture = || latest.lock().unwrap().as_ref().map(|newest| newest.picture.data().0.to_vec());
        std::thread::sleep(Duration::from_secs(1));
        let before = picture();
        assert!(before.is_some());
        std::thread::sleep(Duration::from_millis(300));
        assert!(picture() != before, "it stopped");
    }

    /// Windows gives a screen that holds still again and again. That's no news,
    /// or the picture would never get sharp.
    #[test]
    fn the_same_picture_again_is_not_a_new_one() {
        let (latest, wanted) = (Latest::default(), Arc::new(()));
        let going = Arc::new(Mutex::new(None::<Going>));
        let told = going.clone();
        let wrong = move |going| {
            told.lock().unwrap().replace(going);
            false
        };
        let lookout = Some(Lookout { wrong: Box::new(wrong), replace: Box::new(|| ()) });
        let source = "videotestsrc is-live=true pattern=red ! identity name=other";
        let care = Care { lookout, ..Default::default() };
        let _capture = Capture::screen_from(source, false, care, nowhere(&latest, &wanted)).unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        let latest = latest.lock().unwrap();
        let newest = latest.as_ref().expect("a picture");
        assert!(newest.came.elapsed() > Duration::from_secs(1));
        assert!(newest.again > 3, "sent again {} times", newest.again);
        let going = going.lock().unwrap().expect("asked");
        assert_eq!(going.pictures, 1);
        assert!(going.still > Duration::from_secs(1));
    }

    /// Something else may be on the screen that a game has just let go of.
    #[test]
    fn what_may_not_be_seen_is_not_sent() {
        let (latest, wanted, preview) = (Latest::default(), Arc::new(()), FrameSlot::default());
        let allowed = Arc::new(AtomicBool::new(false));
        let shows = allowed.clone();
        let care = Care { shows: Some(Box::new(move || shows.load(Ordering::Relaxed))), ..Default::default() };
        let outputs = Outputs { preview: preview.clone(), ..nowhere(&latest, &wanted) };
        let source = "videotestsrc is-live=true pattern=ball ! identity name=other";
        let _capture = Capture::screen_from(source, false, care, outputs).unwrap();
        std::thread::sleep(Duration::from_millis(700));
        assert!(latest.lock().unwrap().is_none() && preview.take().is_none());
        allowed.store(true, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(300));
        assert!(latest.lock().unwrap().is_some() && preview.take().is_some());
    }

    /// Where nothing can be captured, a picture says so until something can.
    #[test]
    fn a_picture_stands_in_for_what_is_hidden() {
        use livekit::webrtc::prelude::VideoBuffer as _;
        let (latest, wanted, preview) = (Latest::default(), Arc::new(()), FrameSlot::default());
        let (tell, told) = std::sync::mpsc::channel();
        let lookout = Lookout {
            wrong: Box::new(|going| going.still >= Duration::from_millis(500)),
            replace: Box::new(move || tell.send(()).unwrap()),
        };
        let outputs = Outputs { preview: preview.clone(), ..nowhere(&latest, &wanted) };
        let picture = Frame { width: 640, height: 480, rgba: [200, 90, 40, 255].repeat(640 * 480).into() };
        let _capture = Capture::nothing(Some(picture), lookout, outputs).unwrap();
        assert!(looks(&preview.take().expect("a preview"), 0.5, 0.5, [200, 90, 40]));
        let sent = || latest.lock().unwrap().as_ref().map(|newest| (newest.picture.width(), newest.again)).unwrap();
        assert_eq!(sent(), (640, 0));
        told.recv_timeout(Duration::from_secs(2)).expect("something can be captured");
        let before = sent();
        std::thread::sleep(Duration::from_millis(700));
        assert!(told.try_recv().is_err(), "once is enough");
        assert!(sent().1 > before.1, "it stays until there's something else");
    }

    /// An element that takes long to stop, as Windows' do after a game crashed.
    mod slow {
        use std::{sync::LazyLock, time::Duration};

        use gst::{glib, subclass::prelude::*};

        #[derive(Default)]
        pub struct Stops;

        #[glib::object_subclass]
        impl ObjectSubclass for Stops {
            const NAME: &'static str = "TetherStopsSlowly";
            type Type = super::StopsSlowly;
            type ParentType = gst::Element;
        }

        impl ObjectImpl for Stops {}
        impl GstObjectImpl for Stops {}
        impl ElementImpl for Stops {
            fn metadata() -> Option<&'static gst::subclass::ElementMetadata> {
                static METADATA: LazyLock<gst::subclass::ElementMetadata> =
                    LazyLock::new(|| gst::subclass::ElementMetadata::new("Slow", "Generic", "For a test", "Tether"));
                Some(&METADATA)
            }
            fn change_state(
                &self,
                transition: gst::StateChange,
            ) -> Result<gst::StateChangeSuccess, gst::StateChangeError> {
                if transition == gst::StateChange::ReadyToNull {
                    std::thread::sleep(Duration::from_secs(20));
                }
                self.parent_change_state(transition)
            }
        }
    }

    gst::glib::wrapper! {
        pub struct StopsSlowly(ObjectSubclass<slow::Stops>) @extends gst::Element, gst::Object;
    }

    #[test]
    fn nobody_waits_for_a_capture_that_will_not_stop() {
        use gst::prelude::*;
        gst::init().unwrap();
        gst::Element::register(None, "stopsslowly", gst::Rank::NONE, StopsSlowly::static_type()).unwrap();
        let (latest, wanted) = (Latest::default(), Arc::new(()));
        let source = "stopsslowly videotestsrc is-live=true ! identity name=other";
        let capture = Capture::screen_from(source, false, Care::default(), nowhere(&latest, &wanted)).unwrap();
        let asked = Instant::now();
        drop(capture);
        assert!((STOPS_WITHIN..STOPS_WITHIN * 2).contains(&asked.elapsed()));
    }

    /// Where a new size comes without a frame, a window that holds still is
    /// captured afresh, once for every size.
    #[test]
    fn a_window_whose_new_size_never_came_is_captured_afresh() {
        let window = Arc::new(Mutex::new(Some((640, 480))));
        let size = window.clone();
        let came = |width, height| {
            Some(gst_video::VideoInfo::builder(gst_video::VideoFormat::Bgra, width, height).build().unwrap())
        };
        gst::init().unwrap();
        let mut watch =
            Watch { info: came(640, 480), size: Some(Box::new(move || *size.lock().unwrap())), ..Default::default() };
        watch.frame_came();
        std::thread::sleep(STALLED_AFTER + Duration::from_millis(20));
        assert_eq!(watch.should_restart(), None, "it only holds still");
        *window.lock().unwrap() = None;
        assert_eq!(watch.should_restart(), None, "it's minimised");
        *window.lock().unwrap() = Some((1280, 720));
        assert!(watch.should_restart().is_some());
        assert_eq!(watch.should_restart(), None, "it has just started over");
        watch.last_restart = None;
        watch.info = came(1278, 718);
        assert_eq!(watch.should_restart(), None, "that didn't help, so it wouldn't again");
        *window.lock().unwrap() = Some((640, 480));
        watch.frame_came();
        assert_eq!(watch.should_restart(), None, "frames still come");
        watch.last_frame = None;
        assert!(watch.should_restart().is_some(), "it's back to a size from before");
    }

    /// Outputs that only keep the newest picture.
    fn nowhere(latest: &Latest, wanted: &Arc<()>) -> Outputs {
        let _runtime = crate::rt::runtime().enter();
        Outputs {
            video: NativeVideoSource::new(VideoResolution { width: 640, height: 480 }, true),
            preview: FrameSlot::default(),
            latest: latest.clone(),
            on_preview: Box::new(|| ()),
            on_end: Box::new(|| ()),
            on_stall: None,
            on_hidden: Box::new(|| ()),
            wanted: Arc::downgrade(wanted),
        }
    }

    /// A window shared from `source`, as everyone sees it once it settles.
    fn shared(source: &str) -> Frame {
        let preview = FrameSlot::default();
        let wanted = Arc::new(());
        let outputs = Outputs { preview: preview.clone(), ..nowhere(&Latest::default(), &wanted) };
        let _capture = Capture::screen_from(source, true, Care::default(), outputs).unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        preview.take().expect("a frame")
    }

    /// Whether what's `across` and `down` in it, in parts of its size, looks
    /// like that colour.
    fn looks(frame: &Frame, across: f64, down: f64, color: [u8; 3]) -> bool {
        let (x, y) = ((f64::from(frame.width) * across) as usize, (f64::from(frame.height) * down) as usize);
        let at = (y * frame.width as usize + x) * 4;
        // Every conversion rounds a little, GStreamer's the most.
        frame.rgba[at..at + 3].iter().zip(color).all(|(is, should)| is.abs_diff(should) <= 8)
    }

    #[test]
    fn screens_keep_their_shape() {
        let sent = |width, height| {
            let Fit { picture, whole } = Fit::new(width, height);
            assert!([picture.0, picture.1, whole.0, whole.1].iter().all(|side| side % 4 == 0));
            (picture, whole)
        };
        for same in [(1920, 1080), (1280, 720), (512, 288), (700, 1080)] {
            assert_eq!(sent(same.0, same.1), (same, same));
        }
        // Bigger ones get smaller.
        assert_eq!(sent(2560, 1440).0, (1920, 1080));
        assert_eq!(sent(3840, 2160).0, (1920, 1080));
        assert_eq!(sent(2560, 1600).0, (1728, 1080));
        assert_eq!(sent(3440, 1440).0, (1920, 804));
        // An edge goes, so that the rest stays sharp.
        assert_eq!(sent(1366, 768).0, (1364, 768));
        assert_eq!(sent(1003, 701).0, (1000, 700));
        // Small ones get bigger, up to where they fit.
        assert_eq!(sent(256, 144), ((512, 288), (512, 288)));
        assert_eq!(sent(300, 1080), ((300, 1080), (512, 1080)));
        assert_eq!(sent(100, 900), ((120, 1080), (512, 1080)));
        assert_eq!(sent(3840, 100), ((1920, 52), (1920, 288)));
        assert_eq!(sent(1, 1), ((512, 512), (512, 512)));
    }

    #[test]
    fn screens_keep_their_colors() {
        gst::init().unwrap();
        let screen = |pattern: &str, format: &str, width: u32, height: u32| {
            shared(&format!(
                "videotestsrc is-live=true pattern={pattern} ! \
                 video/x-raw,format={format},width={width},height={height} ! identity name=other"
            ))
        };
        // Seven bars, as big as they come and made smaller.
        for (format, width, height) in [("BGRx", 1920, 1080), ("RGBA", 2560, 1440), ("NV12", 1920, 1080)] {
            let frame = screen("smpte100", format, width, height);
            assert_eq!((frame.width, frame.height), (1920, 1080));
            for (bar, bits) in [7, 6, 3, 2, 5, 4, 1].into_iter().enumerate() {
                let color = [4, 2, 1].map(|bit| if bits & bit == 0 { 0 } else { 255 });
                assert!(looks(&frame, (bar as f64 + 0.5) / 7.0, 0.3, color), "{format}: {color:?}");
            }
        }
        // Something narrow is in the middle, with black beside it.
        let frame = screen("white", "BGRx", 302, 1080);
        assert_eq!((frame.width, frame.height), (512, 1080));
        for (across, color) in [(0.19, 0), (0.22, 255), (0.5, 255), (0.78, 255), (0.81, 0)] {
            for down in [0.01, 0.99] {
                assert!(looks(&frame, across, down, [color; 3]), "{across}");
            }
        }
    }

    /// The place of the picture before is taken, and nothing of that one is
    /// left in it.
    #[test]
    fn a_big_screen_is_made_smaller_in_the_same_place_every_time() {
        use livekit::webrtc::prelude::VideoBuffer as _;
        gst::init().unwrap();
        let mut full = None;
        let mut small = |bright: u8, width: u32, height: u32| {
            let info = gst_video::VideoInfo::builder(gst_video::VideoFormat::Bgrx, width, height).build().unwrap();
            let buffer = gst::Buffer::from_mut_slice(vec![bright; info.size()]);
            let frame = gst_video::VideoFrameRef::from_buffer_ref_readable(&buffer, &info).unwrap();
            let i420 = screen_to_i420(&frame, &mut full).unwrap();
            let (from, to) = i420.data().0.iter().fold((255, 0), |(from, to), y| (from.min(*y), to.max(*y)));
            ((i420.width(), i420.height()), from..=to, full.as_ref().map(|full| full.data().0.as_ptr()))
        };
        let (size, white, place) = small(255, 2560, 1440);
        assert_eq!((size, white), ((1920, 1080), 235..=235));
        assert!(place.is_some());
        let (_, black, same) = small(0, 2560, 1440);
        assert_eq!((black, same), (16..=16, place));
        // The screen changed its size.
        assert_eq!(small(255, 2560, 1600).0, (1728, 1080));
        // What's sent as it is goes out itself, so there's none to keep.
        assert_eq!(small(0, 1280, 720), ((1280, 720), 16..=16, None));
    }

    /// What a real window under a real desktop gives, for a rig to run:
    /// captures PipeWire's `NODE` for `SECONDS` and tells how many different
    /// pictures came in each.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "needs a desktop casting a window"]
    fn rig_counts_pictures() {
        use livekit::webrtc::prelude::VideoBuffer as _;
        use std::{
            hash::{DefaultHasher, Hash, Hasher},
            os::fd::AsRawFd,
            os::unix::net::UnixStream,
        };
        tracing_subscriber::fmt().init();
        let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap();
        let remote = UnixStream::connect(format!("{runtime}/pipewire-0")).unwrap();
        let latest = Latest::default();
        let wanted = Arc::new(());
        let outputs = Outputs { on_end: Box::new(|| println!("ENDED")), ..nowhere(&latest, &wanted) };
        let number = |name: &str| std::env::var(name).unwrap().parse::<u32>().unwrap();
        let _capture = Capture::screen(remote.as_raw_fd(), number("NODE"), true, outputs).unwrap();
        for _ in 0..number("SECONDS") {
            let (second, mut last, mut pictures, mut size) = (Instant::now(), 0, 0, None);
            while second.elapsed() < Duration::from_secs(1) {
                std::thread::sleep(Duration::from_millis(8));
                let latest = latest.lock().unwrap();
                let Some(newest) = latest.as_ref() else { continue };
                let mut hasher = DefaultHasher::new();
                newest.picture.data().hash(&mut hasher);
                let hash = hasher.finish();
                pictures += u32::from(hash != last);
                last = hash;
                size = Some((newest.picture.width(), newest.picture.height()));
            }
            println!("PICTURES {pictures} {size:?}");
        }
    }

    /// What sharing a real window or the main screen gives on Windows, for a
    /// rig to run: shares `WINDOW` (its handle; 0 for the screen) for `SECONDS`,
    /// with captures replaced as in a call, and tells what came in each half:
    /// how many different pictures, their numbers (which the rig's window draws
    /// as sixteen bars, on green), and how much of them wasn't that window at
    /// worst.
    #[cfg(windows)]
    #[test]
    #[ignore = "needs a window that draws the numbers"]
    fn rig_shares() {
        use crate::call::{
            engine::Cancelled,
            screen::{self, Choice},
        };
        use livekit::webrtc::prelude::VideoBuffer as _;
        use windows_sys::Win32::{Foundation::POINT, Graphics::Gdi::MonitorFromPoint};
        let _ = tracing_subscriber::fmt().with_ansi(false).try_init();
        let number = |name: &str| std::env::var(name).unwrap().parse::<u64>().unwrap();
        let mut choice = match number("WINDOW") {
            // SAFETY: a plain query.
            0 => Choice::monitor(unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, 1) } as u64),
            window => Choice::window(window),
        };
        let latest = Latest::default();
        std::thread::spawn({
            let latest = latest.clone();
            move || {
                let wanted = Arc::new(());
                let (events, came) = std::sync::mpsc::channel();
                let mut sharing = None;
                loop {
                    let (stalls, ends) = (events.clone(), events.clone());
                    let outputs = Outputs {
                        on_stall: Some(Box::new(move || stalls.send("stalled").unwrap_or_default())),
                        on_end: Box::new(move || ends.send("ended").unwrap_or_default()),
                        on_hidden: Box::new(|| println!("HIDDEN")),
                        ..nowhere(&latest, &wanted)
                    };
                    match crate::rt::runtime().block_on(screen::start(choice.clone(), outputs)) {
                        Ok(started) => drop(sharing.replace(started)),
                        Err(error) if error.is::<Cancelled>() => return println!("GONE"),
                        Err(error) => {
                            println!("FAILED: {error:#}");
                            std::thread::sleep(Duration::from_millis(500));
                            continue;
                        }
                    }
                    let event = came.recv().unwrap();
                    println!("{event}");
                    choice = sharing.as_ref().and_then(|(_, session)| session.again()).unwrap();
                    if event == "ended" {
                        drop(sharing.take());
                    }
                }
            }
        });
        let start = Instant::now();
        for half in 1..=number("SECONDS") * 2 {
            let (mut last, mut numbers, mut size, mut other) = (None, Vec::new(), None, 0.0f64);
            while start.elapsed() < Duration::from_millis(500) * half as u32 {
                std::thread::sleep(Duration::from_millis(4));
                let latest = latest.lock().unwrap();
                let Some(newest) = latest.as_ref().filter(|newest| last != Some(newest.came)) else { continue };
                last = Some(newest.came);
                let picture = &newest.picture;
                let (width, height) = (picture.width() as usize, picture.height() as usize);
                let (y, stride) = (picture.data().0, picture.strides().0 as usize);
                let at = |x: usize, row: usize| y[row * stride + x];
                let bits = (0..16).filter(|bit| at(width * (bit * 4 + 3) / 68, height / 2) > 128);
                let drawn = bits.map(|bit| 1u32 << bit).sum::<u32>();
                if numbers.last() == Some(&drawn) {
                    continue;
                }
                numbers.push(drawn);
                size = Some((width, height));
                // Around the bars it's green, with little blue and red.
                let (_, u, v) = picture.data();
                let rows = (2..height / 2 - 2).step_by(4);
                let rows = rows.filter(|row| !(height / 6 - 2..height / 3 + 2).contains(row));
                let seen: Vec<_> = rows.flat_map(|row| (2..width / 2 - 2).step_by(4).map(move |x| (x, row))).collect();
                let color = |x: usize, row: usize| u[row * stride / 2 + x].max(v[row * stride / 2 + x]);
                let not = seen.iter().filter(|(x, row)| color(*x, *row) > 105).count();
                other = other.max(not as f64 / seen.len() as f64);
            }
            let (first, last) = (numbers.first(), numbers.last());
            println!(
                "{:4.1} {:3} pictures {first:?}-{last:?} {size:?} other {:.1} %",
                half as f64 / 2.0,
                numbers.len(),
                other * 100.0
            );
        }
    }

    #[test]
    fn crops_in_every_format() {
        gst::init().unwrap();
        if ["videocrop", "videobox"].iter().any(|name| gst::ElementFactory::find(name).is_none()) {
            return;
        }
        // 8 bits in three and four bytes, 10 bits, 16 bits, and not RGB at all.
        for format in ["RGB", "BGR", "BGRx", "xRGB", "RGB10A2_LE", "BGR10A2_LE", "ARGB64", "I420"] {
            let source = format!(
                "videotestsrc is-live=true pattern=solid-color foreground-color=0xffe63c1e ! \
                 video/x-raw,format=BGRx,width=640,height=480 ! \
                 videobox left=-200 top=-200 ! videoconvert ! video/x-raw,format={format} ! identity name=screen"
            );
            let frame = shared(&source);
            assert_eq!((frame.width, frame.height), (640, 480), "{format}");
            assert!(looks(&frame, 0.5, 0.5, [230, 60, 30]), "{format}");
        }
    }

    #[test]
    fn crops_only_what_a_window_adds() {
        // LibreWolf: its helper surface 200 pixels up and left, and 20-pixel shadow margins.
        assert_eq!(empty_edges((218, 218, 1062, 1178), 1082, 1198), (218, 218, 20, 20));
        // A black page in it: its own black reaches the bottom margin but stays.
        assert_eq!(empty_edges((220, 220, 912, 368), 932, 480), (220, 220, 20, 20));
        // A black terminal with a few lines of text: only its few empty pixels go.
        assert_eq!(empty_edges((4, 4, 300, 100), 800, 600), (4, 4, 4, 4));
        // A film with black bars, filling the window's width: nothing goes.
        assert_eq!(empty_edges((0, 100, 800, 500), 800, 600), (0, 0, 0, 0));
        // Odd sizes become even by keeping a pixel more, never cutting one.
        assert_eq!(empty_edges((218, 218, 1063, 1179), 1083, 1199), (218, 218, 19, 19));
        assert_eq!(empty_edges((3, 3, 800, 600), 800, 600), (2, 2, 0, 0));
    }

    #[test]
    fn finds_what_is_drawn() {
        let (width, height, stride) = (8u32, 6u32, 8 * 4 + 4);
        // Opaque black, with alpha last (BGRA) or first (ARGB).
        for (alpha, color) in [(3, [0, 1, 2]), (0, [1, 2, 3])] {
            let mut data = vec![0u8; stride * height as usize];
            for row in data.chunks_mut(stride) {
                for pixel in row[..width as usize * 4].chunks_mut(4) {
                    pixel[alpha] = 255;
                }
            }
            assert_eq!(drawn_area(&data, stride, width, height, 4, color), None);
            data[stride + 2 * 4 + color[0]] = 9;
            data[4 * stride + 5 * 4 + color[2]] = 9;
            assert_eq!(drawn_area(&data, stride, width, height, 4, color), Some((2, 1, 6, 5)));
        }
    }
}
