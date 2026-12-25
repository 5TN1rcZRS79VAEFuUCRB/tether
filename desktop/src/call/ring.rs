//! Tether's sounds: the ringtone, what the caller hears while it rings,
//! someone coming or going, muting and deafening, a new message, and one to try
//! the speakers with. All made in code and played through GStreamer.

use gst::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    /// Someone is calling you.
    Ring,
    /// You're calling, and it rings at the other end.
    Ringback,
    Joined,
    Left,
    /// You muted yourself out of sight of the button. The four only you hear.
    Muted,
    Unmuted,
    Deafened,
    Undeafened,
    /// A message came.
    Message,
    /// To hear which speakers it comes from.
    Test,
}

/// A sound that repeats until it's dropped.
pub struct Ringer {
    pipeline: gst::Element,
    _bus_watch: Option<gst::bus::BusWatchGuard>,
}

impl Ringer {
    /// Start ringing; it stops when this is dropped.
    pub fn start(sound: Sound) -> Option<Self> {
        let pipeline = player(sound)?;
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
        let ringer = Self { pipeline, _bus_watch: bus_watch };
        if ringer.pipeline.set_state(gst::State::Playing).is_err() {
            tracing::warn!("couldn't play the ringtone");
            return None;
        }
        Some(ringer)
    }
}

/// Play a sound once.
pub fn play(sound: Sound) {
    let Some(ringer) = Ringer::start(sound) else { return };
    // The repeat comes after this.
    gst::glib::timeout_add_local_once(std::time::Duration::from_millis(900), move || drop(ringer));
}

pub fn player(sound: Sound) -> Option<gst::Element> {
    if let Err(error) = gst::init() {
        tracing::warn!("no GStreamer for the ringtone: {error}");
        return None;
    }
    let uri = gst::glib::filename_to_uri(sound_file(sound)?, None).ok()?;
    gst::ElementFactory::make("playbin").property("uri", uri.as_str()).build().ok()
}

impl Drop for Ringer {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

/// Write the sound (a WAV file) to the cache once.
fn sound_file(sound: Sound) -> Option<std::path::PathBuf> {
    let name = match sound {
        Sound::Ring => "ring-v1.wav",
        Sound::Ringback => "ringback-v1.wav",
        Sound::Joined => "joined-v1.wav",
        Sound::Left => "left-v1.wav",
        Sound::Muted => "muted-v1.wav",
        Sound::Unmuted => "unmuted-v1.wav",
        Sound::Deafened => "deafened-v1.wav",
        Sound::Undeafened => "undeafened-v1.wav",
        Sound::Message => "message-v1.wav",
        Sound::Test => "test-v1.wav",
    };
    let path = gst::glib::user_cache_dir().join("tether").join(name);
    if path.exists() {
        return Some(path);
    }
    std::fs::create_dir_all(path.parent()?).ok()?;
    std::fs::write(&path, wav(sound)).ok()?;
    Some(path)
}

/// One stretch of a sound: from when to when, in seconds, which tones (in
/// Hz) and how loud.
type Note = (f32, f32, &'static [f32], f32);

/// 16-bit mono at 24 kHz.
fn wav(sound: Sound) -> Vec<u8> {
    const RATE: u32 = 24_000;
    let (length, notes): (f32, &[Note]) = match sound {
        // Two short rings and a pause.
        Sound::Ring => (3.0, &[(0.0, 0.4, &[440.0, 480.0], 9000.0), (0.6, 1.0, &[440.0, 480.0], 9000.0)]),
        // As phones have it, but quieter and with less of a wait.
        Sound::Ringback => (4.5, &[(0.0, 1.5, &[440.0, 480.0], 3000.0)]),
        Sound::Joined => (1.0, &[(0.0, 0.12, &[523.0], 4000.0), (0.12, 0.32, &[784.0], 4000.0)]),
        Sound::Left => (1.0, &[(0.0, 0.12, &[523.0], 4000.0), (0.12, 0.32, &[349.0], 4000.0)]),
        // Down is off and up is on, shorter than someone coming or going.
        Sound::Muted => (1.0, &[(0.0, 0.07, &[660.0], 3500.0), (0.08, 0.17, &[440.0], 3500.0)]),
        Sound::Unmuted => (1.0, &[(0.0, 0.07, &[440.0], 3500.0), (0.08, 0.17, &[660.0], 3500.0)]),
        Sound::Deafened => {
            (1.0, &[(0.0, 0.07, &[660.0], 3500.0), (0.08, 0.15, &[440.0], 3500.0), (0.16, 0.25, &[294.0], 3500.0)])
        }
        Sound::Undeafened => {
            (1.0, &[(0.0, 0.07, &[294.0], 3500.0), (0.08, 0.15, &[440.0], 3500.0), (0.16, 0.25, &[660.0], 3500.0)])
        }
        // Short, soft and higher than what calls make.
        Sound::Message => (1.0, &[(0.0, 0.07, &[1047.0], 3500.0), (0.09, 0.24, &[1568.0], 3000.0)]),
        // Long enough for speakers that take a moment to wake up.
        Sound::Test => {
            (1.6, &[(0.0, 0.3, &[523.0], 3500.0), (0.35, 0.65, &[659.0], 3500.0), (0.7, 1.3, &[784.0], 3500.0)])
        }
    };
    let samples: Vec<i16> = (0..(RATE as f32 * length) as usize)
        .map(|index| {
            let time = index as f32 / RATE as f32;
            let Some((from, to, tones, loud)) = notes.iter().find(|(from, to, ..)| (*from..*to).contains(&time)) else {
                return 0;
            };
            // Fade in and out over 20 ms so it doesn't click.
            let fade = ((time - from) / 0.02).min((to - time) / 0.02).clamp(0.0, 1.0);
            let tone: f32 = tones.iter().map(|tone| (time * tone * std::f32::consts::TAU).sin()).sum();
            (tone / tones.len() as f32 * fade * loud) as i16
        })
        .collect();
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
