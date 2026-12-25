//! Tether: the threads a voice goes through on its way out or in.

use webrtc_sys::peer_connection_factory::ffi;

/// From now on, `start` is called once by each of them: those that record and
/// play, encode, encrypt and decrypt, and send and receive.
pub fn set_start(start: fn()) {
    ffi::set_sound_thread_start(start);
}
