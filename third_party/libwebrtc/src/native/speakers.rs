//! Tether: the speakers, for every call in this process.

use webrtc_sys::peer_connection_factory::ffi;

/// Play on the system's default speakers, now and from now on.
pub fn use_default() -> bool {
    ffi::use_default_speakers()
}

/// Play on the ones with that id or name whenever they're there, and on the
/// default ones while they aren't. That's only known on Windows; false
/// elsewhere.
pub fn choose(device: &str) -> bool {
    ffi::choose_speakers(device)
}
