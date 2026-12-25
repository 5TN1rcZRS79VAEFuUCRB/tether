//! Tether: the speakers, for every call in this process.

use webrtc_sys::peer_connection_factory::ffi;

/// Play on the system's default speakers, now and from now on.
pub fn use_default() -> bool {
    ffi::use_default_speakers()
}
