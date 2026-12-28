//! What comes in during a call, and what to ask LiveKit's server for: the same
//! on computers and phones. A connection that can't take everything gets
//! smaller pictures, so that the voices come through, and then smaller voices;
//! what has stopped for good is asked for anew; and it's noticed when nothing
//! can be decrypted.

use std::time::Duration;

pub mod line;
pub mod panes;
pub mod readable;
pub mod sizes;
pub mod stuck;
pub mod voices;

/// What someone sends, and for a video whether it's from a computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Voice,
    Camera { computer: bool },
    Screen { computer: bool },
    ScreenSound,
}

/// Phones send VP8 and computers VP9.
pub fn from_computer(mime_type: &str) -> bool {
    mime_type.eq_ignore_ascii_case("video/vp9")
}

impl Source {
    /// How long nothing may come of it before it's asked for anew.
    pub fn patience(self) -> Duration {
        Duration::from_millis(match self {
            // A phone's screen sends nothing while it's still.
            Self::Screen { computer: false } => 30_000,
            // A computer's sends its last picture again every second.
            Self::Screen { .. } | Self::Camera { .. } => 3_500,
            Self::Voice | Self::ScreenSound => 6_000,
        })
    }
}
