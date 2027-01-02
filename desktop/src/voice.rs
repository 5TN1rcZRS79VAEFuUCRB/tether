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

/// How loud it was is known for each moment of a recording, so many a second.
const MOMENTS: usize = 20;
const RATE: usize = 48_000;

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
    moments: Arc<Mutex<Moments>>,
    started: Instant,
}

/// How loud a recording is.
#[derive(Default)]
struct Moments {
    /// All that are over, as amplitudes of 1.
    done: Vec<f32>,
    /// What has been heard of the one that's on: how much, and its power.
    heard: usize,
    power: f32,
}

impl Moments {
    fn hear(&mut self, samples: &[[u8; 2]]) {
        for sample in samples {
            let sample = f32::from(i16::from_le_bytes(*sample)) / 32768.0;
            self.power += sample * sample;
            self.heard += 1;
            if self.heard == RATE / MOMENTS {
                self.done.push((self.power / self.heard as f32).sqrt());
                (self.heard, self.power) = (0, 0.0);
            }
        }
    }

    /// How many there were, two by two, and the last of them, from 0 to 1 as
    /// ears have it: `most` at most.
    fn lately(&self, most: usize) -> (usize, Vec<f64>) {
        let (pairs, _) = self.done.as_chunks::<2>();
        let last = pairs[pairs.len().saturating_sub(most)..].iter().map(|[one, two]| level(one.max(*two)));
        (pairs.len(), last.collect())
    }
}

impl Recorder {
    /// Start recording from the chosen microphone.
    pub fn start() -> anyhow::Result<Self> {
        let pipeline = crate::microphone::pipeline(&format!(
            "audioconvert ! audioresample ! audio/x-raw,format=S16LE,rate={RATE},channels=1 ! \
             opusenc name=encoder bitrate=32000 ! oggmux ! appsink name=sink sync=false"
        ))?;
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
        let moments = Arc::new(Mutex::new(Moments::default()));
        let heard = moments.clone();
        let raw = pipeline.by_name("encoder").and_then(|encoder| encoder.static_pad("sink"));
        raw.ok_or_else(|| anyhow::anyhow!("no encoder"))?.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
            if let Some(map) = info.buffer().and_then(|buffer| buffer.map_readable().ok()) {
                heard.lock().unwrap().hear(map.as_chunks().0);
            }
            gst::PadProbeReturn::Ok
        });
        pipeline.set_state(gst::State::Playing)?;
        Ok(Self { pipeline, bytes, moments, started: Instant::now() })
    }

    /// How loud it was, from 0 to 1, ten times a second: how many of them
    /// there are, and the last ones, `most` at most, with the newest at the end.
    pub fn levels(&self, most: usize) -> (usize, Vec<f64>) {
        self.moments.lock().unwrap().lately(most)
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// Stop and hand back the Ogg Opus bytes, how long they last and how loud
    /// all moments were. Waits briefly for the encoder to finish, so call it
    /// off the main thread.
    pub fn finish(self) -> anyhow::Result<(Vec<u8>, Duration, Vec<f32>)> {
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
        let moments = std::mem::take(&mut self.moments.lock().unwrap().done);
        Ok((bytes, duration, moments))
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        crate::media::end(&self.pipeline);
    }
}

/// A quiet room is around -50 decibels, and somebody who talks at -30 to -10.
fn level(amplitude: f32) -> f64 {
    ((20.0 * f64::from(amplitude.max(1e-5)).log10() + 50.0) / 45.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moments_are_equally_long() {
        let loud: Vec<[u8; 2]> = [16384i16, -16384].map(i16::to_le_bytes).repeat(RATE / 2);
        let mut moments = Moments::default();
        // A second of it comes in pieces of any size, and then half a moment of nothing.
        loud.chunks(777).for_each(|part| moments.hear(part));
        moments.hear(&vec![[0; 2]; RATE / MOMENTS / 2]);
        assert_eq!(moments.done, [0.5; MOMENTS]);
        moments.hear(&loud[..RATE / MOMENTS / 2]);
        assert_eq!((moments.done.len(), moments.done[MOMENTS]), (MOMENTS + 1, 0.125f32.sqrt()));
    }

    #[test]
    fn the_last_ones_stay_the_same() {
        // While the second of two is still to come, nothing changes.
        let mut moments = Moments { done: vec![0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0], ..Moments::default() };
        assert_eq!(moments.lately(2), (3, vec![0.0, 1.0]));
        assert_eq!(moments.lately(9), (3, vec![1.0, 0.0, 1.0]));
        moments.done.push(0.0);
        assert_eq!(moments.lately(2), (4, vec![1.0, 1.0]));
        assert_eq!(Moments::default().lately(5), (0, vec![]));
    }

    #[test]
    fn levels_are_as_ears_have_them() {
        assert_eq!([0.0, 0.003, 1.0].map(level), [0.0, 0.0, 1.0]);
        assert!((level(0.1) - 0.667).abs() < 0.001);
        assert!((level(0.05) - 0.533).abs() < 0.001);
    }
}
