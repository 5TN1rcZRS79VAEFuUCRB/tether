//! Virtual cables: what other apps play into one comes out of it like from a
//! microphone. It's finished already, and may be music in stereo, so nothing is
//! done to it unless that's asked for.

/// Whether a microphone with this name is one, or something else that has its
/// sound from other apps.
pub fn is_one(name: &str) -> bool {
    // As their makers call them, whatever name they've been given.
    const KNOWN: [&str; 6] =
        ["vb-audio", "virtual cable", "virtual audio cable", "voicemod", "stereo mix", "stereomix"];
    let name = name.to_lowercase();
    KNOWN.iter().any(|known| name.contains(known))
}

/// Whether nobody hears what's played on speakers with this name: it only comes
/// out at the cable's other end. Voicemeeter passes it on.
pub fn swallows(name: &str) -> bool {
    is_one(name) && !name.to_lowercase().contains("voicemeeter")
}

/// If its two ends don't fit together, what that does to the sound: how many
/// kHz the one that's played into runs at, and the one that's recorded.
/// Windows converts what goes in and what comes out, and most cables what's in
/// between, but one doesn't.
#[cfg(windows)]
pub fn uneven(name: &str) -> Option<(f64, f64)> {
    use crate::devices::windows::{self, Device};

    const STRICT: &str = "(VB-Audio Hi-Fi Cable)";
    if !name.contains(STRICT) {
        return None;
    }
    let khz = |devices: Vec<Device>| {
        let end = devices.into_iter().find(|device| device.name.contains(STRICT))?;
        Some(f64::from(end.rate?) / 1000.0)
    };
    let (played, recorded) = (khz(windows::speakers())?, khz(windows::microphones())?);
    (played != recorded).then_some((played, recorded))
}

#[cfg(not(windows))]
pub fn uneven(_name: &str) -> Option<(f64, f64)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cable_is_told_from_a_microphone() {
        for cable in [
            "CABLE Output (VB-Audio Virtual Cable)",
            "Hi-Fi Cable Output (VB-Audio Hi-Fi Cable)",
            "Voicemeeter Out B1 (VB-Audio Voicemeeter VAIO)",
            "Line 1 (Virtual Audio Cable)",
            "Microphone (Voicemod Virtual Audio Device (WDM))",
            "Stereo Mix (Realtek(R) Audio)",
        ] {
            assert!(is_one(cable), "{cable}");
        }
        // Some take the noise out of a real microphone and are called virtual.
        for microphone in [
            "Microphone (NVIDIA Broadcast)",
            "SteelSeries Sonar - Microphone (SteelSeries Sonar Virtual Audio Device)",
            "Headset Microphone (USB-C to 3.5mm Cable Adapter)",
            "Built-in Audio Analog Stereo",
        ] {
            assert!(!is_one(microphone), "{microphone}");
        }
        assert!(swallows("CABLE Input (VB-Audio Virtual Cable)"));
        assert!(!swallows("Voicemeeter Input (VB-Audio Voicemeeter VAIO)"));
        assert!(!swallows("Speakers (Realtek(R) Audio)"));
    }
}
