//! Tether: the microphone's settings, for every call in this process.

use webrtc_sys::peer_connection_factory::ffi;

/// Takes hold when the microphone's track is next enabled. What isn't a `voice`
/// from a microphone, but music through a virtual cable, say, keeps both
/// channels and its deepest tones, if neither its noise is taken out nor its
/// volume evened out.
pub fn set_processing(
    echo_cancellation: bool,
    noise_suppression: bool,
    auto_gain_control: bool,
    voice: bool,
) {
    ffi::set_microphone_processing(echo_cancellation, noise_suppression, auto_gain_control, voice);
}

/// 1 is as recorded.
pub fn set_volume(volume: f32) {
    ffi::set_microphone_volume(volume);
}

/// Record from the system's default microphone, now and from now on.
pub fn use_default() -> bool {
    ffi::use_default_microphone()
}

/// Record from the one with that id or name whenever it's there, and from the
/// default one while it isn't. That's only known on Windows; false elsewhere.
pub fn choose(device: &str) -> bool {
    ffi::choose_microphone(device)
}

/// Why there's nothing to record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// The system's privacy settings don't let this app have a microphone.
    Refused,
    Missing,
    /// Another app has it to itself.
    Busy,
    Broken,
}

/// None while all's well, and where it isn't known: that's only on Windows.
pub fn trouble() -> Option<Trouble> {
    match ffi::microphone_trouble() {
        0 => None,
        1 => Some(Trouble::Refused),
        2 => Some(Trouble::Missing),
        3 => Some(Trouble::Busy),
        _ => Some(Trouble::Broken),
    }
}

/// What takes the noise out of the microphone's sound from now on: 10 ms of
/// it (mono, from -1 to 1) at the given rate, in place. When it returns false,
/// WebRTC's own noise suppression does the work on what it left.
pub fn set_cleaner(clean: fn(&mut [f32], u32) -> bool) {
    ffi::set_microphone_cleaner(clean);
}

/// What listens for an echo from now on: `played` gets 10 ms of what the
/// speakers play, `heard` 10 ms of what the microphone hears, both mono, from
/// -1 to 1, at the given rate. While `heard` says there's no echo, WebRTC's
/// echo removal doesn't touch the voice.
pub fn set_echo_finder(played: fn(&[f32], u32), heard: fn(&[f32], u32) -> bool) {
    ffi::set_echo_finder(played, heard);
}

/// What gets the microphone's sound from now on as it's sent: 10 ms of it (mono,
/// from -1 to 1) at the given rate. Nothing comes while it's muted.
pub fn set_listener(sent: fn(&[f32], u32)) {
    ffi::set_microphone_listener(sent);
}

/// How many dB louder the automatic volume makes a voice, if that's known. It
/// finds out by itself, which takes a few seconds, and the next call starts
/// with what it found in the last.
pub fn gain() -> Option<f32> {
    Some(ffi::microphone_gain()).filter(|db| db.is_finite())
}

/// What the next call starts with, or none to find out afresh.
pub fn set_gain(db: Option<f32>) {
    ffi::set_microphone_gain(db.unwrap_or(f32::NAN));
}
