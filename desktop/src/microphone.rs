//! Microphone settings: which one, how loud, and what WebRTC does to it.
//! Calls and voice messages follow them.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use adw::prelude::*;
// By name: GTK's prelude has a `DeviceExt` too.
use gst::prelude::{DeviceExt as _, *};
use gtk::glib::{self, clone};
use livekit::{
    prelude::PlatformAudio,
    webrtc::native::microphone::{self as webrtc, Trouble},
};
use tether_voice::{Cleaner, Echo, EchoFinder};

/// Twice as loud, at most.
const LOUDEST: f64 = 2.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// The microphone's name; none follows the system's default.
    pub device: Option<String>,
    /// 1 is as recorded.
    pub volume: f64,
    pub noise_suppression: bool,
    pub echo_cancellation: bool,
    pub auto_gain: bool,
    /// Not chosen but found: whether it heard the speakers in the last call.
    pub hears_speakers: Option<bool>,
    /// As is this: how many dB louder the automatic volume made it then.
    pub gain: Option<f64>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            device: None,
            volume: 1.0,
            noise_suppression: true,
            echo_cancellation: true,
            auto_gain: true,
            hears_speakers: None,
            gain: None,
        }
    }
}

const GROUP: &str = "Microphone";

impl Settings {
    fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        let file = glib::KeyFile::new();
        if file.load_from_data(text, glib::KeyFileFlags::NONE).is_err() {
            return settings;
        }
        settings.device = file.string(GROUP, "device").ok().map(String::from).filter(|name| !name.is_empty());
        if let Ok(volume) = file.double(GROUP, "volume")
            && volume.is_finite()
        {
            settings.volume = volume.clamp(0.0, LOUDEST);
        }
        for (key, switch) in [
            ("noise-suppression", &mut settings.noise_suppression),
            ("echo-cancellation", &mut settings.echo_cancellation),
            ("auto-gain", &mut settings.auto_gain),
        ] {
            if let Ok(on) = file.boolean(GROUP, key) {
                *switch = on;
            }
        }
        settings.hears_speakers = file.boolean(GROUP, "hears-speakers").ok();
        settings.gain = file.double(GROUP, "gain").ok().filter(|gain| gain.is_finite());
        settings
    }

    fn text(&self) -> String {
        let file = glib::KeyFile::new();
        file.set_string(GROUP, "device", self.device.as_deref().unwrap_or(""));
        file.set_double(GROUP, "volume", self.volume);
        file.set_boolean(GROUP, "noise-suppression", self.noise_suppression);
        file.set_boolean(GROUP, "echo-cancellation", self.echo_cancellation);
        file.set_boolean(GROUP, "auto-gain", self.auto_gain);
        if let Some(hears) = self.hears_speakers {
            file.set_boolean(GROUP, "hears-speakers", hears);
        }
        if let Some(gain) = self.gain {
            file.set_double(GROUP, "gain", gain);
        }
        file.to_data().into()
    }
}

fn path() -> std::path::PathBuf {
    glib::user_data_dir().join("tether").join("microphone.ini")
}

static SETTINGS: LazyLock<Mutex<Settings>> = LazyLock::new(|| {
    Mutex::new(std::fs::read_to_string(path()).map(|text| Settings::parse(&text)).unwrap_or_default())
});

pub fn settings() -> Settings {
    SETTINGS.lock().unwrap().clone()
}

/// Changes them and keeps them. A call does that too, from other threads.
fn change(how: impl FnOnce(&mut Settings)) {
    let mut settings = SETTINGS.lock().unwrap();
    how(&mut settings);
    if let Err(error) = std::fs::write(path(), settings.text()) {
        tracing::warn!("saving the microphone settings: {error}");
    }
}

/// Use the chosen microphone for calls, or the default if it's not there.
/// Takes a moment while a call is recording.
pub fn choose(audio: &PlatformAudio) {
    if let Some(name) = settings().device {
        // On Windows that goes for the whole call, as it's plugged in or out.
        if webrtc::choose(&name) {
            return tracing::info!("recording from the chosen microphone whenever it's there");
        }
        match audio.recording_devices().find(|device| device.name == name) {
            Some(device) => match audio.switch_recording_device(&device.id) {
                Ok(()) => return tracing::info!("recording from the chosen microphone"),
                Err(error) => tracing::warn!("the chosen microphone: {error}"),
            },
            None => tracing::warn!("the chosen microphone isn't there; using the default"),
        }
    }
    if !webrtc::use_default() {
        tracing::warn!("couldn't use the default microphone");
    }
}

/// Why others can't hear you, if that's because of the microphone. Changes
/// within a call, and is only known on Windows.
pub fn trouble() -> Option<&'static str> {
    Some(match webrtc::trouble()? {
        Trouble::Refused => "Windows' privacy settings block the microphone. Others can't hear you.",
        Trouble::Missing => "No microphone found. Others can't hear you.",
        Trouble::Busy => "Another app keeps the microphone to itself. Others can't hear you.",
        Trouble::Broken => "The microphone doesn't work. Others can't hear you.",
    })
}

/// Before a call: people are as loud from the start as they became in the last
/// one. It takes a few seconds to find out how loud that is.
pub fn start() {
    if webrtc::gain().is_none() {
        webrtc::set_gain(settings().gain.map(|gain| gain as f32));
    }
}

/// After a call, for the next one.
pub fn remember() {
    if let Some(gain) = webrtc::gain() {
        change(|settings| settings.gain = Some(gain.into()));
    }
}

/// Hand the volume and the switches to WebRTC. The switches take hold when
/// the microphone's track is next enabled.
pub fn process() {
    let settings = settings();
    webrtc::set_processing(settings.echo_cancellation, settings.noise_suppression, settings.auto_gain);
    webrtc::set_volume(settings.volume as f32);
}

static CLEANER: Mutex<Option<Cleaning>> = Mutex::new(None);
static FINDER: Mutex<Option<EchoFinder>> = Mutex::new(None);

struct Cleaning {
    cleaner: Cleaner,
    /// Whether it did the last frame; none before the first.
    does: Option<bool>,
}

/// Have the noise taken out of the microphone's sound, and the echo only where
/// there is one. Takes a moment the first time; until it's done, and on a
/// computer too slow for it, WebRTC's own noise suppression does what it can.
pub fn prepare() {
    // Most likely it's as it was in the last call. It takes a few seconds to
    // find out, and they'd be lost on whoever wears headphones.
    let echo = match settings().hears_speakers {
        Some(true) => Echo::Heard,
        Some(false) => Echo::None,
        None => Echo::Unknown,
    };
    *FINDER.lock().unwrap() = Some(EchoFinder::new(echo));
    webrtc::set_echo_finder(played, there_may_be_echo);
    // Afresh for each call: nothing of the last one is left in it, and a
    // computer that was too busy then gets another chance.
    let cleaner = Cleaner::new(48_000).inspect_err(|error| tracing::warn!("the better noise removal: {error:#}")).ok();
    *CLEANER.lock().unwrap() = cleaner.map(|cleaner| Cleaning { cleaner, does: None });
    webrtc::set_cleaner(clean);
}

/// On the thread with the speakers' sound.
fn played(frame: &[f32], rate: u32) {
    if let Some(finder) = FINDER.lock().unwrap().as_mut() {
        finder.played(frame, rate);
    }
}

/// On the thread with the microphone's.
fn there_may_be_echo(frame: &[f32], rate: u32) -> bool {
    let mut finder = FINDER.lock().unwrap();
    let Some(finder) = finder.as_mut() else { return true };
    let before = finder.echo();
    let echo = finder.heard(frame, rate);
    if echo != before {
        tracing::info!(?echo, "what the speakers play, in the microphone");
        // Not here: the disk may take its time.
        std::thread::spawn(move || change(|settings| settings.hears_speakers = Some(echo == Echo::Heard)));
    }
    echo != Echo::None
}

/// On the thread with the microphone's sound.
fn clean(frame: &mut [f32], rate: u32) -> bool {
    let Ok(mut cleaning) = CLEANER.try_lock() else { return false };
    let Some(Cleaning { cleaner, does }) = cleaning.as_mut() else { return false };
    if cleaner.rate() != rate {
        // Quick, now the model has been read.
        let Ok(other) = Cleaner::new(rate) else { return false };
        (*cleaner, *does) = (other, None);
    }
    let cleaned = cleaner.clean(frame);
    if does.replace(cleaned) != Some(cleaned) {
        if cleaned {
            tracing::info!(rate, "the better noise removal is on");
        } else {
            tracing::warn!("this computer is too slow for the better noise removal just now");
        }
    }
    cleaned
}

/// The microphones there are, by name.
fn devices() -> Vec<(String, gst::Device)> {
    let monitor = gst::DeviceMonitor::new();
    monitor.add_filter(Some("Audio/Source"), None);
    if monitor.start().is_err() {
        return Vec::new();
    }
    let mut found: Vec<(String, gst::Device)> = Vec::new();
    for device in monitor.devices() {
        let name = device.display_name().to_string();
        // What the speakers play, offered as a microphone.
        let playing = device
            .properties()
            .is_some_and(|properties| properties.get::<String>("device.class").is_ok_and(|class| class == "monitor"));
        if !playing && !name.is_empty() && !found.iter().any(|(other, _)| *other == name) {
            found.push((name, device));
        }
    }
    monitor.stop();
    found
}

/// A GStreamer source for the chosen microphone. Test rigs (with
/// `TETHER_TEST_AUDIO`) get a tone instead.
fn source() -> anyhow::Result<gst::Element> {
    if std::env::var_os("TETHER_TEST_AUDIO").is_some() {
        let tone = gst::parse::bin_from_description("audiotestsrc is-live=true wave=sine freq=523 volume=0.3", true)?;
        return Ok(tone.upcast());
    }
    if let Some(name) = settings().device
        && let Some((_, device)) = devices().into_iter().find(|(other, _)| *other == name)
    {
        return Ok(device.create_element(None)?);
    }
    Ok(gst::ElementFactory::make("autoaudiosrc").build()?)
}

/// The chosen microphone at its volume, into the rest of a pipeline.
pub fn pipeline(rest: &str) -> anyhow::Result<gst::Pipeline> {
    gst::init()?;
    let pipeline = gst::parse::launch(&format!("audioconvert name=microphone ! volume name=volume ! {rest}"))?
        .downcast::<gst::Pipeline>()
        .map_err(|_| anyhow::anyhow!("not a pipeline"))?;
    let first = pipeline.by_name("microphone").ok_or_else(|| anyhow::anyhow!("no microphone"))?;
    if let Some(volume) = pipeline.by_name("volume") {
        volume.set_property("volume", settings().volume);
    }
    let source = source()?;
    pipeline.add(&source)?;
    source.link(&first)?;
    Ok(pipeline)
}

/// Listens to the microphone to show how loud it is. Nothing is kept.
struct Meter {
    pipeline: gst::Pipeline,
    /// The loudest since last asked, as an f32's bits.
    peak: Arc<AtomicU32>,
}

impl Meter {
    fn start() -> anyhow::Result<Self> {
        let pipeline = pipeline(
            "audioconvert ! audio/x-raw,format=F32LE,channels=1 ! appsink name=sink sync=false max-buffers=8 drop=true",
        )?;
        let sink = pipeline
            .by_name("sink")
            .and_then(|sink| sink.downcast::<gst_app::AppSink>().ok())
            .ok_or_else(|| anyhow::anyhow!("no sink"))?;
        let peak = Arc::new(AtomicU32::new(0));
        let loudest = peak.clone();
        sink.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample(move |sink| {
                    let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    if let Some(buffer) = sample.buffer()
                        && let Ok(map) = buffer.map_readable()
                    {
                        let peak = map
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|bytes| f32::from_le_bytes(*bytes).abs())
                            .fold(0f32, f32::max);
                        // Positive floats sort the same as their bits.
                        loudest.fetch_max(peak.to_bits(), Ordering::Relaxed);
                    }
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );
        let meter = Self { pipeline, peak };
        meter.pipeline.set_state(gst::State::Playing)?;
        Ok(meter)
    }

    fn set_volume(&self, level: f64) {
        if let Some(volume) = self.pipeline.by_name("volume") {
            volume.set_property("volume", level);
        }
    }

    fn failed(&self) -> bool {
        self.pipeline.bus().is_some_and(|bus| bus.pop_filtered(&[gst::MessageType::Error]).is_some())
    }

    fn level(&self) -> f64 {
        shown(f32::from_bits(self.peak.swap(0, Ordering::Relaxed)))
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

/// How far the bar goes for a peak: from -60 dB to full, as ears hear it.
fn shown(peak: f32) -> f64 {
    if peak <= 0.0 { 0.0 } else { (1.0 + f64::from(peak.log10()) * 20.0 / 60.0).clamp(0.0, 1.0) }
}

/// What changed, for a call that's on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Device,
    Volume,
    Processing,
}

/// The page about it in Settings. The microphone is only listened to while
/// that's on screen.
pub fn page(changed: impl Fn(Change) + 'static) -> adw::PreferencesPage {
    let current = settings();
    if let Err(error) = gst::init() {
        tracing::warn!("GStreamer: {error}");
    }
    let mut names: Vec<String> = devices().into_iter().map(|(name, _)| name).collect();
    // Unplugged for now, but still the one that's chosen.
    if let Some(chosen) = &current.device
        && !names.contains(chosen)
    {
        names.push(chosen.clone());
    }
    let list = gtk::StringList::new(&["System Default"]);
    names.iter().for_each(|name| list.append(name));
    let device = adw::ComboRow::builder().title("Microphone").model(&list).build();
    let place = current.device.as_ref().and_then(|chosen| names.iter().position(|name| name == chosen));
    device.set_selected(place.map_or(0, |place| place as u32 + 1));

    let bar = gtk::LevelBar::builder().valign(gtk::Align::Center).hexpand(true).width_request(200).build();
    for offset in [gtk::LEVEL_BAR_OFFSET_LOW, gtk::LEVEL_BAR_OFFSET_HIGH, gtk::LEVEL_BAR_OFFSET_FULL] {
        bar.remove_offset_value(Some(offset));
    }
    let test = adw::ActionRow::builder().title("Test").subtitle("Say something").build();
    test.add_suffix(&bar);

    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, LOUDEST * 100.0, 5.0);
    scale.set_valign(gtk::Align::Center);
    scale.set_hexpand(true);
    scale.set_width_request(200);
    scale.add_mark(100.0, gtk::PositionType::Bottom, None);
    scale.set_value(current.volume * 100.0);
    let volume = adw::ActionRow::builder().title("Volume").build();
    let percent = |value: f64| format!("{value:.0}%");
    volume.set_subtitle(&percent(current.volume * 100.0));
    volume.add_suffix(&scale);

    let switch = |title: &str, subtitle: &str, on: bool| {
        adw::SwitchRow::builder().title(title).subtitle(subtitle).active(on).build()
    };
    let noise = switch("Remove Background Noise", "Fans, typing and hum", current.noise_suppression);
    let echo = switch("Remove Echo", "Keep this on unless you wear headphones", current.echo_cancellation);
    let gain = switch("Automatic Volume", "Evens out loud and quiet speech", current.auto_gain);

    let input = adw::PreferencesGroup::new();
    input.add(&device);
    input.add(&test);
    input.add(&volume);
    let calls = adw::PreferencesGroup::builder().title("In Calls").build();
    calls.add(&noise);
    calls.add(&echo);
    calls.add(&gain);
    let page = adw::PreferencesPage::new();
    page.add(&input);
    page.add(&calls);
    let changed = Rc::new(changed);
    let meter: Rc<RefCell<Option<Meter>>> = Rc::default();
    let listen = Rc::new(clone!(
        #[strong]
        meter,
        #[weak]
        test,
        move || {
            // The old one lets go of the microphone first.
            meter.take();
            match Meter::start() {
                Ok(started) => {
                    test.set_subtitle("Say something");
                    *meter.borrow_mut() = Some(started);
                }
                Err(error) => {
                    tracing::warn!("testing the microphone: {error:#}");
                    test.set_subtitle("Couldn't open this microphone");
                }
            }
        }
    ));
    device.connect_selected_notify(clone!(
        #[strong]
        changed,
        #[strong]
        listen,
        move |row| {
            let chosen = (row.selected() as usize).checked_sub(1).and_then(|place| names.get(place).cloned());
            change(|settings| {
                settings.device = chosen;
                // That was another one.
                settings.hears_speakers = None;
                settings.gain = None;
            });
            webrtc::set_gain(None);
            listen();
            changed(Change::Device);
        }
    ));
    let waiting = Rc::new(Cell::new(false));
    scale.connect_value_changed(clone!(
        #[strong]
        meter,
        #[strong]
        changed,
        move |scale| {
            let level = (scale.value() / 100.0).clamp(0.0, LOUDEST);
            volume.set_subtitle(&percent(scale.value()));
            if let Some(meter) = meter.borrow().as_ref() {
                meter.set_volume(level);
            }
            SETTINGS.lock().unwrap().volume = level;
            // A drag is many changes; a few a second is plenty.
            if !waiting.replace(true) {
                let (waiting, changed) = (waiting.clone(), changed.clone());
                glib::timeout_add_local_once(Duration::from_millis(150), move || {
                    waiting.set(false);
                    change(|_| ());
                    changed(Change::Volume);
                });
            }
        }
    ));
    for (row, set) in [
        (&noise, (|settings, on| settings.noise_suppression = on) as fn(&mut Settings, bool)),
        (&echo, |settings, on| settings.echo_cancellation = on),
        (&gain, |settings, on| settings.auto_gain = on),
    ] {
        row.connect_active_notify(clone!(
            #[strong]
            changed,
            move |row| {
                change(|settings| set(settings, row.is_active()));
                changed(Change::Processing);
            }
        ));
    }
    let watching: Rc<Cell<Option<glib::SourceId>>> = Rc::default();
    page.connect_map(clone!(
        #[strong]
        meter,
        #[strong]
        watching,
        move |_| {
            listen();
            let watch = glib::timeout_add_local(
                Duration::from_millis(50),
                clone!(
                    #[strong]
                    meter,
                    #[weak]
                    test,
                    #[weak]
                    bar,
                    #[upgrade_or]
                    glib::ControlFlow::Break,
                    move || {
                        let failed = meter.borrow().as_ref().is_some_and(Meter::failed);
                        if failed {
                            meter.take();
                            test.set_subtitle("Couldn't open this microphone");
                        }
                        let level = meter.borrow().as_ref().map_or(0.0, Meter::level);
                        // Up at once, down gently.
                        bar.set_value(level.max(bar.value() - 0.04));
                        glib::ControlFlow::Continue
                    }
                ),
            );
            if let Some(before) = watching.replace(Some(watch)) {
                before.remove();
            }
        }
    ));
    page.connect_unmap(move |_| {
        if let Some(watch) = watching.take() {
            watch.remove();
        }
        meter.take();
    });
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_come_back_as_saved() {
        let settings = Settings {
            device: Some("Ünal's mic; #2 = [best]".into()),
            volume: 1.35,
            noise_suppression: false,
            echo_cancellation: true,
            auto_gain: false,
            hears_speakers: Some(false),
            gain: Some(12.5),
        };
        assert_eq!(Settings::parse(&settings.text()), settings);
        assert_eq!(Settings::parse(&Settings::default().text()), Settings::default());
        assert_eq!(Settings::parse("nonsense"), Settings::default());
        assert_eq!(Settings::parse("[Microphone]\nvolume=90\n").volume, LOUDEST);
    }

    #[test]
    fn the_bar_follows_the_ear() {
        assert_eq!(shown(0.0), 0.0);
        assert_eq!(shown(1.0), 1.0);
        assert!((shown(0.0316) - 0.5).abs() < 0.01, "-30 dB is halfway");
        assert_eq!(shown(0.00001), 0.0);
    }
}
