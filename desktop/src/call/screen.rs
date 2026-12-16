//! What a screen share captures, per platform. On Linux the ScreenCast
//! portal asks which screen or window and hands over a PipeWire stream, and
//! the tether-sound helper records the sound. On Windows Tether asks itself,
//! captures with Direct3D 11, and records sound with WASAPI.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod owner;
#[cfg(windows)]
mod win32;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::{Choice, Session, pick, sound, start};
#[cfg(target_os = "linux")]
pub use owner::App;
#[cfg(windows)]
pub use windows::{App, Choice, Session, pick, sound, start};

/// Samples per chunk of screen sound: 10 ms of 48 kHz stereo.
pub const SOUND_RATE: u32 = 48_000;
pub const SOUND_CHUNK: usize = (SOUND_RATE / 100 * 2) as usize;

/// The sound of a screen share, in chunks of [`SOUND_CHUNK`] interleaved
/// stereo samples. Capturing stops when this is dropped.
pub struct Sound {
    pub _keep: Box<dyn Send>,
    pub chunks: tokio::sync::mpsc::Receiver<Vec<i16>>,
}
