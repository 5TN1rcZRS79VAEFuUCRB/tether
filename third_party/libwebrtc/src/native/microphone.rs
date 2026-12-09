//! Tether: the microphone's settings, for every call in this process.

use webrtc_sys::peer_connection_factory::ffi;

/// Takes hold when the microphone's track is next enabled.
pub fn set_processing(echo_cancellation: bool, noise_suppression: bool, auto_gain_control: bool) {
    ffi::set_microphone_processing(echo_cancellation, noise_suppression, auto_gain_control);
}

/// 1 is as recorded.
pub fn set_volume(volume: f32) {
    ffi::set_microphone_volume(volume);
}

/// Record from the system's default microphone, now and from now on.
pub fn use_default() -> bool {
    ffi::use_default_microphone()
}
