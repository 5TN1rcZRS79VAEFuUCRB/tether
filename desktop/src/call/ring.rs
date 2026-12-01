//! The ringtone for incoming calls: a soft two-tone ring made in code and
//! played through GStreamer.

use gst::prelude::*;

pub struct Ringer {
    pipeline: gst::Element,
    _bus_watch: Option<gst::bus::BusWatchGuard>,
}

impl Ringer {
    /// Start ringing; it stops when this is dropped.
    pub fn start() -> Option<Self> {
        if let Err(error) = gst::init() {
            tracing::warn!("no GStreamer for the ringtone: {error}");
            return None;
        }
        let path = ring_file()?;
        let uri = gst::glib::filename_to_uri(&path, None).ok()?;
        let pipeline = gst::ElementFactory::make("playbin").property("uri", uri.as_str()).build().ok()?;
        let looping = pipeline.downgrade();
        let bus_watch = pipeline.bus().and_then(|bus| {
            bus.add_watch_local(move |_, message| {
                if let (gst::MessageView::Eos(_), Some(pipeline)) = (message.view(), looping.upgrade()) {
                    let _ = pipeline.seek_simple(gst::SeekFlags::FLUSH, gst::ClockTime::ZERO);
                }
                gst::glib::ControlFlow::Continue
            })
            .ok()
        });
        if pipeline.set_state(gst::State::Playing).is_err() {
            tracing::warn!("couldn't play the ringtone");
            return None;
        }
        Some(Self { pipeline, _bus_watch: bus_watch })
    }
}

impl Drop for Ringer {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

/// Write the ringtone (a WAV file) to the cache once.
fn ring_file() -> Option<std::path::PathBuf> {
    let path = gst::glib::user_cache_dir().join("tether").join("ring-v1.wav");
    if path.exists() {
        return Some(path);
    }
    std::fs::create_dir_all(path.parent()?).ok()?;
    std::fs::write(&path, ring_wav()).ok()?;
    Some(path)
}

/// Two short rings and a pause, 3 seconds in all, 16-bit mono at 24 kHz.
fn ring_wav() -> Vec<u8> {
    const RATE: u32 = 24_000;
    let total = RATE as usize * 3;
    let mut samples = Vec::with_capacity(total);
    for index in 0..total {
        let time = index as f32 / RATE as f32;
        // On for 0.4 s, off 0.2 s, on 0.4 s, then quiet.
        let on = (0.0..0.4).contains(&time) || (0.6..1.0).contains(&time);
        let local = if time < 0.6 { time } else { time - 0.6 };
        // Fade each ring in and out over 20 ms so it doesn't click.
        let fade = (local / 0.02).min((0.4 - local) / 0.02).clamp(0.0, 1.0);
        let tone = (time * 440.0 * std::f32::consts::TAU).sin() + (time * 480.0 * std::f32::consts::TAU).sin();
        let value = if on { tone * 0.5 * fade * 9000.0 } else { 0.0 };
        samples.push(value as i16);
    }
    let data_len = (samples.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for sample in samples {
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    wav
}
