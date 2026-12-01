//! tether-sound: the sound of a screen share.
//!
//! Captures what every app on this computer plays, except Tether itself (so
//! the call's own voices never echo back to the others), and writes it to
//! stdout as 48 kHz stereo signed 16-bit samples. Tether runs this as a
//! separate process because WebRTC, inside Tether, carries its own copy of
//! PipeWire's symbols.
//!
//! It links each app's output straight into its own input, so nothing about
//! where those apps play changes. It exits when its stdin closes.
//!
//! Only Linux needs it: on Windows, Tether captures screen-share sound itself.

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    linux::main()
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("tether-sound is only used on Linux.");
    std::process::exit(2);
}
