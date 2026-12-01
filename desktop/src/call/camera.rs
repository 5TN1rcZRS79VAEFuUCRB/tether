//! The camera: GStreamer captures it, converts each frame to I420, and hands
//! it to WebRTC. A smaller copy of every other frame goes to your own tile.

use anyhow::{Context, anyhow};
use gst::prelude::*;
use gst_video::prelude::*;
use livekit::webrtc::{
    prelude::{I420Buffer, VideoBuffer, VideoFormatType, VideoFrame, VideoRotation},
    video_source::native::NativeVideoSource,
};

use super::engine::{Frame, FrameSlot};

pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 720;

pub struct Camera {
    pipeline: gst::Pipeline,
}

/// The camera to use: the system's first one, or a moving test pattern for
/// test rigs without one.
fn source() -> anyhow::Result<gst::Element> {
    if std::env::var_os("TETHER_TEST_VIDEO").is_some() {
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

impl Camera {
    /// Start capturing into `video`; `preview` gets frames for your own tile,
    /// and `on_preview` runs when one is waiting.
    pub fn start(
        video: NativeVideoSource,
        preview: FrameSlot,
        on_preview: impl Fn() + Send + Sync + 'static,
    ) -> anyhow::Result<Self> {
        gst::init()?;
        // decodebin only links up reliably at the top level, so the camera
        // joins the parsed pipeline rather than the other way round.
        let pipeline = gst::parse::launch(&format!(
            "decodebin name=decode ! videoconvert ! videoscale add-borders=true ! \
             video/x-raw,format=I420,width={WIDTH},height={HEIGHT},pixel-aspect-ratio=1/1 ! \
             appsink name=sink sync=false max-buffers=1 drop=true"
        ))?
        .downcast::<gst::Pipeline>()
        .map_err(|_| anyhow!("not a pipeline"))?;
        let source = source()?;
        pipeline.add(&source)?;
        source.link(&pipeline.by_name("decode").ok_or_else(|| anyhow!("no decodebin"))?)?;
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
                    if count.is_multiple_of(2) {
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

        pipeline.set_state(gst::State::Playing).context("couldn't start the camera")?;
        // Fail now, not silently later, when the camera is busy or missing.
        let bus = pipeline.bus().ok_or_else(|| anyhow!("no bus"))?;
        let (result, state, _) = pipeline.state(gst::ClockTime::from_seconds(5));
        if let Some(message) = bus.pop_filtered(&[gst::MessageType::Error]) {
            let _ = pipeline.set_state(gst::State::Null);
            if let gst::MessageView::Error(error) = message.view() {
                return Err(anyhow!("The camera couldn't start: {}", error.error()));
            }
        }
        if result.is_err() || state != gst::State::Playing {
            let _ = pipeline.set_state(gst::State::Null);
            tracing::warn!(?result, ?state, "camera pipeline");
            return Err(anyhow!("The camera didn't start."));
        }
        Ok(Self { pipeline })
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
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
