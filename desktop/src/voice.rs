//! Voice messages: recording from the microphone and playing back, with
//! GStreamer. Recordings are Ogg Opus and stay in memory; nothing is written
//! to disk unencrypted.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use gst::prelude::*;
use gtk::glib;

/// Recordings shorter than this are taken as a slip and dropped.
pub const SHORTEST: Duration = Duration::from_millis(700);

pub struct Recorder {
    pipeline: gst::Pipeline,
    bytes: Arc<Mutex<Vec<u8>>>,
    started: Instant,
}

impl Recorder {
    /// Start recording from the default microphone. Test rigs (with
    /// `TETHER_TEST_AUDIO`) record a tone instead.
    pub fn start() -> anyhow::Result<Self> {
        gst::init()?;
        let source = if std::env::var_os("TETHER_TEST_AUDIO").is_some() {
            "audiotestsrc is-live=true wave=sine freq=523 volume=0.3"
        } else {
            "autoaudiosrc"
        };
        let pipeline = gst::parse::launch(&format!(
            "{source} ! audioconvert ! audioresample ! audio/x-raw,rate=48000,channels=1 ! \
             opusenc bitrate=32000 ! oggmux ! appsink name=sink sync=false"
        ))?
        .downcast::<gst::Pipeline>()
        .map_err(|_| anyhow::anyhow!("not a pipeline"))?;
        let sink = pipeline
            .by_name("sink")
            .and_then(|sink| sink.downcast::<gst_app::AppSink>().ok())
            .ok_or_else(|| anyhow::anyhow!("no sink"))?;
        let bytes = Arc::new(Mutex::new(Vec::new()));
        let collected = bytes.clone();
        sink.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample(move |sink| {
                    let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    if let Some(buffer) = sample.buffer()
                        && let Ok(map) = buffer.map_readable()
                    {
                        collected.lock().unwrap().extend_from_slice(&map);
                    }
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );
        pipeline.set_state(gst::State::Playing)?;
        Ok(Self { pipeline, bytes, started: Instant::now() })
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// Stop and hand back the Ogg Opus bytes and how long they last. Waits
    /// briefly for the encoder to finish, so call it off the main thread.
    pub fn finish(self) -> anyhow::Result<(Vec<u8>, Duration)> {
        let duration = self.elapsed();
        self.pipeline.send_event(gst::event::Eos::new());
        if let Some(bus) = self.pipeline.bus() {
            let message = bus
                .timed_pop_filtered(gst::ClockTime::from_seconds(3), &[gst::MessageType::Eos, gst::MessageType::Error]);
            if let Some(message) = message
                && let gst::MessageView::Error(error) = message.view()
            {
                anyhow::bail!("recording failed: {}", error.error());
            }
        }
        let _ = self.pipeline.set_state(gst::State::Null);
        let bytes = std::mem::take(&mut *self.bytes.lock().unwrap());
        if bytes.is_empty() {
            anyhow::bail!("nothing was recorded; is there a microphone?");
        }
        Ok((bytes, duration))
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

/// Plays one recording from memory.
pub struct Player {
    playbin: gst::Element,
    _bus_watch: Option<gst::bus::BusWatchGuard>,
}

impl Player {
    /// Ready to play `bytes`; `on_end` runs (on the main thread) when it
    /// finishes or fails.
    pub fn new(bytes: glib::Bytes, on_end: impl Fn() + 'static) -> anyhow::Result<Self> {
        gst::init()?;
        let playbin = gst::ElementFactory::make("playbin").property("uri", "appsrc://").build()?;
        if std::env::var_os("TETHER_TEST_AUDIO").is_some() {
            // Test rigs: keep time without touching real speakers.
            let silent = gst::ElementFactory::make("fakesink").property("sync", true).build()?;
            playbin.set_property("audio-sink", &silent);
        }
        // playbin asks for its source once it's playing: feed it everything.
        playbin.connect("source-setup", false, move |values| {
            let source = values[1].get::<gst::Element>().ok()?;
            let source = source.downcast::<gst_app::AppSrc>().ok()?;
            source.set_format(gst::Format::Bytes);
            source.set_size(bytes.len() as i64);
            let _ = source.push_buffer(gst::Buffer::from_slice(bytes.clone()));
            let _ = source.end_of_stream();
            None
        });
        let bus_watch = playbin.bus().and_then(|bus| {
            bus.add_watch_local(move |_, message| {
                match message.view() {
                    gst::MessageView::Eos(_) => on_end(),
                    gst::MessageView::Error(error) => {
                        tracing::warn!("couldn't play a voice message: {}", error.error());
                        on_end();
                    }
                    _ => {}
                }
                glib::ControlFlow::Continue
            })
            .ok()
        });
        Ok(Self { playbin, _bus_watch: bus_watch })
    }

    pub fn play(&self) {
        let _ = self.playbin.set_state(gst::State::Playing);
    }

    pub fn pause(&self) {
        let _ = self.playbin.set_state(gst::State::Paused);
    }

    /// Back to the start, stopped.
    pub fn rewind(&self) {
        let _ = self.playbin.set_state(gst::State::Paused);
        let _ = self.playbin.seek_simple(gst::SeekFlags::FLUSH, gst::ClockTime::ZERO);
    }

    pub fn position(&self) -> Duration {
        self.playbin
            .query_position::<gst::ClockTime>()
            .map(|position| Duration::from_nanos(position.nseconds()))
            .unwrap_or_default()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.playbin.set_state(gst::State::Null);
    }
}
