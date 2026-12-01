//! Video capture for calls: the camera and the screen. GStreamer captures,
//! converts each frame to I420 and hands it to WebRTC; a share of the frames
//! also goes to your own tile.

use std::{
    os::fd::RawFd,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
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

/// The camera to use: the system's first one, or a moving test pattern for
/// test rigs without one.
fn camera_source() -> anyhow::Result<gst::Element> {
    // Test rigs never reach a real camera, whichever switch they set.
    if std::env::var_os("TETHER_TEST_VIDEO").is_some() || std::env::var_os("TETHER_TEST_AUDIO").is_some() {
        return gst::ElementFactory::make("videotestsrc")
            .property("is-live", true)
            .property_from_str("pattern", "ball")
            .build()
            .context("no videotestsrc");
    }
    let monitor = gst::DeviceMonitor::new();
    monitor.add_filter(Some("Video/Source"), None);
    monitor.start().context("couldn't look for cameras")?;
    let devices = monitor.devices();
    monitor.stop();
    let device = devices.into_iter().next().ok_or_else(|| anyhow!("No camera found."))?;
    tracing::info!(camera = %device.display_name(), "starting the camera");
    device.create_element(None).context("couldn't open the camera")
}

impl Capture {
    pub fn camera(outputs: Outputs) -> anyhow::Result<Self> {
        gst::init()?;
        // decodebin only links up reliably at the top level, so the camera
        // joins the parsed pipeline rather than the other way round.
        let pipeline = parse(&format!(
            "decodebin name=decode ! videoconvert ! videoscale add-borders=true ! \
             video/x-raw,format=I420,width={CAMERA_WIDTH},height={CAMERA_HEIGHT},pixel-aspect-ratio=1/1 ! \
             appsink name=sink sync=false max-buffers=1 drop=true"
        ))?;
        let source = camera_source()?;
        pipeline.add(&source)?;
        source.link(&pipeline.by_name("decode").ok_or_else(|| anyhow!("no decodebin"))?)?;
        Self::run(pipeline, outputs, 2, "camera")
    }

    /// A screen (or window) from the ScreenCast portal: `fd` is the portal's
    /// PipeWire connection and `node` the stream on it.
    pub fn screen(fd: RawFd, node: u32, outputs: Outputs) -> anyhow::Result<Self> {
        gst::init()?;
        // Keep the screen's shape, at most 1080p, at most 30 frames a second.
        let pipeline = parse(&format!(
            "pipewiresrc fd={fd} path={node} do-timestamp=true keepalive-time=1000 resend-last=true \
             always-copy=true ! videorate max-rate=30 drop-only=true ! videoconvert ! videoscale ! \
             video/x-raw,format=I420,width=[16,{SCREEN_WIDTH}],height=[16,{SCREEN_HEIGHT}],pixel-aspect-ratio=1/1 ! \
             appsink name=sink sync=false max-buffers=1 drop=true"
        ))?;
        // A preview of your own screen is only a reminder; keep it cheap.
        Self::run(pipeline, outputs, 6, "screen")
    }

    fn run(pipeline: gst::Pipeline, outputs: Outputs, preview_every: u64, what: &str) -> anyhow::Result<Self> {
        let Outputs { video, preview, on_preview, on_end } = outputs;
        let sink = pipeline
            .by_name("sink")
            .and_then(|sink| sink.downcast::<gst_app::AppSink>().ok())
            .ok_or_else(|| anyhow!("no appsink"))?;
        let mut count = 0u64;
        sink.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample(move |sink| {
                    let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    let (Some(buffer), Some(caps)) = (sample.buffer(), sample.caps()) else {
                        return Ok(gst::FlowSuccess::Ok);
                    };
                    let Ok(info) = gst_video::VideoInfo::from_caps(caps) else { return Ok(gst::FlowSuccess::Ok) };
                    let Ok(frame) = gst_video::VideoFrameRef::from_buffer_ref_readable(buffer, &info) else {
                        return Ok(gst::FlowSuccess::Ok);
                    };
                    let i420 = to_i420(&frame);
                    count += 1;
                    if count.is_multiple_of(preview_every) {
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
                    let timestamp_us = buffer.pts().map_or(0, |pts| pts.useconds() as i64);
                    video.capture_frame(&VideoFrame {
                        rotation: VideoRotation::VideoRotation0,
                        timestamp_us,
                        frame_metadata: None,
                        buffer: i420,
                    });
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );

        pipeline.set_state(gst::State::Playing).with_context(|| format!("couldn't start the {what}"))?;
        // Fail now, not silently later, when the device is busy or missing.
        let bus = pipeline.bus().ok_or_else(|| anyhow!("no bus"))?;
        let (result, state, _) = pipeline.state(gst::ClockTime::from_seconds(5));
        if let Some(message) = bus.pop_filtered(&[gst::MessageType::Error]) {
            let _ = pipeline.set_state(gst::State::Null);
            if let gst::MessageView::Error(error) = message.view() {
                return Err(anyhow!("The {what} couldn't start: {}", error.error()));
            }
        }
        if result.is_err() || state != gst::State::Playing {
            let _ = pipeline.set_state(gst::State::Null);
            tracing::warn!(?result, ?state, "{what} pipeline");
            return Err(anyhow!("The {what} didn't start."));
        }

        // Notice when it stops by itself.
        let stopping = Arc::new(AtomicBool::new(false));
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
