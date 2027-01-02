//! The microphones and speakers there are, by name. GStreamer finds them for
//! Settings and WebRTC for calls, so both must mean the same one by a name.

#[cfg(windows)]
pub mod windows;

use gst::prelude::{DeviceExt as _, *};

/// Names are cut here, in bytes. WebRTC cuts them too, but anywhere after
/// this, even within a letter.
const LONGEST: usize = 120;

/// What GStreamer found.
#[derive(Default)]
pub struct Devices {
    pub microphones: Vec<(String, gst::Device)>,
    pub speakers: Vec<(String, gst::Device)>,
    /// The names of the system's default ones.
    pub default_microphone: Option<String>,
    pub default_speakers: Option<String>,
}

impl Devices {
    /// Finding them takes a fifth of a second: not while the window waits.
    pub fn now() -> Self {
        if let Err(error) = gst::init() {
            tracing::warn!("GStreamer: {error}");
            return Self::default();
        }
        let monitor = crate::media::device_monitor(&["Audio/Source", "Audio/Sink"]);
        if monitor.start().is_err() {
            return Self::default();
        }
        let (mut microphones, mut speakers) = (Vec::new(), Vec::new());
        #[cfg(windows)]
        let (default_microphone, default_speakers) = (windows::default_microphone(), windows::default_speakers());
        #[cfg(not(windows))]
        let (mut default_microphone, mut default_speakers) = (None, None);
        for device in monitor.devices() {
            let properties = device.properties().unwrap_or_else(|| gst::Structure::new_empty("none"));
            let speaker = device.has_classes("Audio/Sink");
            #[cfg(not(windows))]
            if properties.get("is-default") == Ok(true) {
                let default = if speaker { &mut default_speakers } else { &mut default_microphone };
                *default = Some(device.display_name().to_string());
            }
            if !usable(&properties) {
                continue;
            }
            let found = if speaker { &mut speakers } else { &mut microphones };
            let id = id(&properties).unwrap_or_else(|| found.len().to_string());
            // PipeWire's may come again as PulseAudio's.
            if !found.iter().any(|(_, other, _)| *other == id) {
                found.push((device.display_name().to_string(), id, device));
            }
        }
        monitor.stop();
        Self { microphones: named(microphones), speakers: named(speakers), default_microphone, default_speakers }
    }
}

/// Whether calls know it too, going by what GStreamer says about it.
fn usable(properties: &gst::StructureRef) -> bool {
    let yes = |name: &str| properties.get::<bool>(name).unwrap_or(false);
    // What speakers play, offered as a microphone: by PulseAudio and by Windows.
    let playing =
        properties.get::<&str>("device.class").is_ok_and(|class| class == "monitor") || yes("wasapi2.device.loopback");
    // The one that's always Windows' default has no name of its own, and
    // ALSA has other names for what PulseAudio lists.
    !playing && !yes("device.default") && properties.name() != "alsa-proplist"
}

/// What tells it from others with the same name: Windows' id, which WebRTC
/// goes by as well, or PipeWire's number, in the order WebRTC lists them.
fn id(properties: &gst::StructureRef) -> Option<String> {
    ["object.serial", "device.id"].into_iter().find_map(|name| properties.get::<String>(name).ok())
}

/// The one called `name` among those WebRTC found, given by name and id.
pub fn find<T>(name: &str, devices: impl IntoIterator<Item = (String, String, T)>) -> Option<T> {
    called(name, named(devices))
}

/// And among those from here.
pub fn called<T>(name: &str, mut devices: Vec<(String, T)>) -> Option<T> {
    place(name, &devices).map(|place| devices.swap_remove(place).1)
}

/// Where it is among them.
pub fn place<T>(name: &str, devices: &[(String, T)]) -> Option<usize> {
    let place = |name: &str| devices.iter().position(|(other, _)| other == name);
    // Long names used to be saved whole.
    place(name).or_else(|| place(cut(name)))
}

fn cut(name: &str) -> &str {
    &name[..name.floor_char_boundary(LONGEST)]
}

/// In the order of their names. Of several with the same name, all but the
/// first get a number; which is which only depends on their ids.
fn named<T>(devices: impl IntoIterator<Item = (String, String, T)>) -> Vec<(String, T)> {
    let mut devices: Vec<_> = devices.into_iter().filter(|(name, ..)| !name.is_empty()).collect();
    for (name, ..) in &mut devices {
        name.truncate(cut(name).len());
    }
    // Some ids are numbers: the shorter one is the lower one.
    devices.sort_by(|(name, id, _), (other, other_id, _)| (name, id.len(), id).cmp(&(other, other_id.len(), other_id)));
    let mut named: Vec<(String, T)> = Vec::new();
    for (name, _, device) in devices {
        let mut unique = name.clone();
        let mut number = 2;
        while named.iter().any(|(other, _)| *other == unique) {
            unique = format!("{name} ({number})");
            number += 1;
        }
        named.push((unique, device));
    }
    named
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names<const N: usize>(devices: [(&str, &str); N]) -> Vec<(String, String)> {
        named(devices.map(|(name, id)| (name.to_owned(), id.to_owned(), id.to_owned())))
    }

    #[test]
    fn devices_with_the_same_name_can_be_told_apart() {
        let here = names([("Headset", "110"), ("USB Audio", "104"), ("Default", "7"), ("USB Audio", "93")]);
        let expected = [("Default", "7"), ("Headset", "110"), ("USB Audio", "93"), ("USB Audio (2)", "104")];
        assert_eq!(here, expected.map(|(name, id)| (name.to_owned(), id.to_owned())));
        // Whatever the order, and also if one is really called that.
        let clash = names([("Mic (2)", "c"), ("Mic", "b"), ("Mic", "a"), ("", "d")]);
        let expected = [("Mic", "a"), ("Mic (2)", "b"), ("Mic (2) (2)", "c")];
        assert_eq!(clash, expected.map(|(name, id)| (name.to_owned(), id.to_owned())));
    }

    #[test]
    fn a_long_name_is_the_same_however_webrtc_cuts_it() {
        let name = "Динамики (Устройство с поддержкой High Definition Audio) ".repeat(3);
        let (saved, _) = &names([(&name, "1")])[0];
        assert!(saved.len() <= LONGEST && name.starts_with(saved.as_str()));
        for room in [127, 128] {
            let cut = String::from_utf8_lossy(&name.as_bytes()[..room]).into_owned();
            for name in [saved, &name] {
                assert_eq!(find(name, [(cut.clone(), "index:3".into(), 3)]), Some(3), "{room} bytes, {name}");
            }
        }
    }

    #[test]
    fn only_what_calls_know_is_listed() {
        gst::init().unwrap();
        let windows = |loopback: bool, default: bool| {
            gst::Structure::builder("wasapi2-proplist")
                .field("device.api", "wasapi2")
                .field("device.id", "{0.0.0.00000000}.{6e5c3b1a}")
                .field("device.default", default)
                .field("wasapi2.device.loopback", loopback)
                .build()
        };
        assert!(usable(&windows(false, false)));
        assert!(!usable(&windows(true, false)), "what an output plays");
        assert!(!usable(&windows(false, true)), "the default by another name");
        let pulse = |class: &str| gst::Structure::builder("pulse-proplist").field("device.class", class).build();
        assert!(usable(&pulse("sound")));
        assert!(!usable(&pulse("monitor")));
        assert!(!usable(&gst::Structure::builder("alsa-proplist").field("device.class", "sound").build()));
        assert_eq!(id(&windows(false, false)).as_deref(), Some("{0.0.0.00000000}.{6e5c3b1a}"));
    }
}
