//! Recording voice messages from the microphone, with GStreamer. Recordings
//! are Ogg Opus and stay in memory; nothing is written to disk unencrypted.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use gst::prelude::*;
use gtk::glib;

/// Recordings shorter than this are taken as a slip and dropped.
pub const SHORTEST: Duration = Duration::from_millis(700);

/// How fast voice messages play: the last one chosen, for the next ones too.
const SPEEDS: [f64; 3] = [1.0, 1.5, 2.0];

fn path() -> std::path::PathBuf {
    glib::user_data_dir().join("tether").join("voice.ini")
}

pub fn speed() -> f64 {
    let file = glib::KeyFile::new();
    let _ = file.load_from_file(path(), glib::KeyFileFlags::NONE);
    file.double("Voice", "speed").ok().filter(|speed| SPEEDS.contains(speed)).unwrap_or(1.0)
}

/// The next speed after `speed`, kept from now on.
pub fn next_speed(speed: f64) -> f64 {
    let at = SPEEDS.iter().position(|one| *one == speed).unwrap_or(0);
    let next = SPEEDS[(at + 1) % SPEEDS.len()];
    let file = glib::KeyFile::new();
    file.set_double("Voice", "speed", next);
    if let Err(error) = file.save_to_file(path()) {
        tracing::warn!("saving the speed: {error}");
    }
    next
}

pub struct Recorder {
    pipeline: gst::Pipeline,
    bytes: Arc<Mutex<Vec<u8>>>,
    started: Instant,
}

impl Recorder {
    /// Start recording from the chosen microphone.
    pub fn start() -> anyhow::Result<Self> {
        let pipeline = crate::microphone::pipeline(
            "audioconvert ! audioresample ! audio/x-raw,rate=48000,channels=1 ! \
             opusenc bitrate=32000 ! oggmux ! appsink name=sink sync=false",
        )?;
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
