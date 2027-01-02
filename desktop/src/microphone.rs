//! Sound settings: which microphone, how loud, and what WebRTC does to it, and
//! which speakers. Calls follow them, and voice messages the microphone's.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};

use adw::prelude::*;
// By name: GTK's prelude has a `DeviceExt` too.
use gst::prelude::{DeviceExt as _, *};
use gtk::glib::{self, clone};
use livekit::{
    prelude::PlatformAudio,
    webrtc::{
        audio_source::AudioSourceOptions,
        native::{
            microphone::{self as webrtc, Trouble},
            speakers,
        },
    },
};
use tether_voice::{Cleaner, Echo, EchoFinder};

use crate::{
    cable,
    call::{
        hearing, loud, priority,
        ring::{self, Sound},
    },
    devices::{self, Devices},
    look::{pops_in, scrolls_past, shows},
    zoom::px,
};

/// Twice as loud, at most.
const LOUDEST: f64 = 2.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// The microphone's name; none follows the system's default.
    pub device: Option<String>,
    /// And that of the speakers calls are heard on.
    pub speakers: Option<String>,
    /// 1 is as recorded.
    pub volume: f64,
    pub echo_cancellation: bool,
    /// What else is done to a microphone's sound, …
    pub voice: Treatment,
    /// … and to a virtual cable's.
    pub cable: Treatment,
    /// Not chosen but found: whether it heard the speakers in the last call.
    pub hears_speakers: Option<bool>,
    /// As is this: how many dB louder the automatic volume made it then.
    pub gain: Option<f64>,
    /// And the microphone both were found with.
    pub found_with: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Treatment {
    pub noise_suppression: bool,
    pub auto_gain: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            device: None,
            speakers: None,
            volume: 1.0,
            echo_cancellation: true,
            voice: Treatment { noise_suppression: true, auto_gain: true },
            // It would take music for noise.
            cable: Treatment { noise_suppression: false, auto_gain: false },
            hears_speakers: None,
            gain: None,
            found_with: None,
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
        let name = |key| file.string(GROUP, key).ok().map(String::from).filter(|name| !name.is_empty());
        settings.device = name("device");
        settings.speakers = name("speakers");
        // Tether used to list what the speakers play as microphones too. Of a
        // virtual cable, whoever chose that end meant the other.
        if let Some(name) = &mut settings.device {
            *name = name.replacen(" Input (VB-Audio", " Output (VB-Audio", 1);
        }
        if let Ok(volume) = file.double(GROUP, "volume")
            && volume.is_finite()
        {
            settings.volume = volume.clamp(0.0, LOUDEST);
        }
        for (key, switch) in [
            ("echo-cancellation", &mut settings.echo_cancellation),
            ("noise-suppression", &mut settings.voice.noise_suppression),
            ("auto-gain", &mut settings.voice.auto_gain),
            ("cable-noise-suppression", &mut settings.cable.noise_suppression),
            ("cable-auto-gain", &mut settings.cable.auto_gain),
        ] {
            if let Ok(on) = file.boolean(GROUP, key) {
                *switch = on;
            }
        }
        settings.hears_speakers = file.boolean(GROUP, "hears-speakers").ok();
        settings.gain = file.double(GROUP, "gain").ok().filter(|gain| gain.is_finite());
        settings.found_with = name("found-with");
        settings
    }

    fn text(&self) -> String {
        let file = glib::KeyFile::new();
        file.set_string(GROUP, "device", self.device.as_deref().unwrap_or(""));
        file.set_string(GROUP, "speakers", self.speakers.as_deref().unwrap_or(""));
        file.set_double(GROUP, "volume", self.volume);
        file.set_boolean(GROUP, "echo-cancellation", self.echo_cancellation);
        file.set_boolean(GROUP, "noise-suppression", self.voice.noise_suppression);
        file.set_boolean(GROUP, "auto-gain", self.voice.auto_gain);
        file.set_boolean(GROUP, "cable-noise-suppression", self.cable.noise_suppression);
        file.set_boolean(GROUP, "cable-auto-gain", self.cable.auto_gain);
        if let Some(hears) = self.hears_speakers {
            file.set_boolean(GROUP, "hears-speakers", hears);
        }
        if let Some(gain) = self.gain {
            file.set_double(GROUP, "gain", gain);
        }
        if let Some(name) = &self.found_with {
            file.set_string(GROUP, "found-with", name);
        }
        file.to_data().into()
    }

    /// A call is on with this microphone. What the last one found out is of
    /// no use if that had another one; before that was written down, it's
    /// taken to be the same.
    fn meet(&mut self, microphone: &str) -> bool {
        let before = self.found_with.replace(microphone.to_owned());
        let another = before.is_some_and(|before| before != microphone);
        if another {
            (self.hears_speakers, self.gain) = (None, None);
        }
        another
    }

    fn treatment(&mut self, cable: bool) -> &mut Treatment {
        if cable { &mut self.cable } else { &mut self.voice }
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
        tracing::warn!("saving the sound settings: {error}");
    }
}

/// The name of the microphone that's in use, as far as that's known, …
static IN_USE: Mutex<Option<String>> = Mutex::new(None);
/// … and whether that's a cable.
static CABLE: AtomicBool = AtomicBool::new(false);

/// Looks which one that is: the chosen one if it's there, or the default. On
/// Windows both can change while a call is on. Whether it's a cable now and
/// wasn't before, or the other way round.
pub fn look(audio: &PlatformAudio) -> bool {
    let chosen = settings().device.filter(|_| is_there(audio) == Some(true));
    #[cfg(windows)]
    let name = chosen.or_else(devices::windows::default_microphone);
    // PulseAudio's list starts with the default one.
    #[cfg(not(windows))]
    let name = chosen.or_else(|| {
        audio.recording_devices().find_map(|device| Some(device.name.strip_prefix("default: ")?.to_owned()))
    });
    let known = settings().found_with;
    if let Some(name) = &name
        && known.as_ref() != Some(name)
    {
        let mut another = false;
        change(|settings| another = settings.meet(name));
        if another {
            webrtc::set_gain(None);
            look_for_echo();
        }
    }
    let cable = name.as_deref().is_some_and(cable::is_one);
    *IN_USE.lock().unwrap() = name;
    CABLE.swap(cable, Ordering::Relaxed) != cable
}

fn is_cable() -> bool {
    CABLE.load(Ordering::Relaxed)
}

/// Use the chosen microphone for calls, or the default if it's not there.
/// Takes a moment while a call is recording.
pub fn choose(audio: &PlatformAudio) {
    switch(audio);
    look(audio);
}

fn switch(audio: &PlatformAudio) {
    if let Some(name) = settings().device {
        let there = audio.recording_devices().map(|device| (device.name, device.id.as_str().to_owned(), device.id));
        let found = devices::find(&name, there);
        // On Windows that goes for the whole call, as it's plugged in or out.
        if webrtc::choose(found.as_ref().map_or(&name, |id| id.as_str())) {
            return tracing::info!(there = found.is_some(), "recording from the chosen microphone whenever it's there");
        }
        match found {
            Some(id) => match audio.switch_recording_device(&id) {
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

/// The same for the speakers.
pub fn choose_speakers(audio: &PlatformAudio) {
    if let Some(name) = settings().speakers {
        let there = audio.playout_devices().map(|device| (device.name, device.id.as_str().to_owned(), device.id));
        let found = devices::find(&name, there);
        if speakers::choose(found.as_ref().map_or(&name, |id| id.as_str())) {
            return tracing::info!(there = found.is_some(), "playing on the chosen speakers whenever they're there");
        }
        match found {
            Some(id) => match audio.switch_playout_device(&id) {
                Ok(()) => return tracing::info!("playing on the chosen speakers"),
                Err(error) => tracing::warn!("the chosen speakers: {error}"),
            },
            None => tracing::warn!("the chosen speakers aren't there; using the default"),
        }
    }
    if !speakers::use_default() {
        tracing::warn!("couldn't use the default speakers");
    }
}

/// Whether the chosen microphone is plugged in; nothing if none is chosen.
pub fn is_there(audio: &PlatformAudio) -> Option<bool> {
    let name = settings().device?;
    let there = audio.recording_devices().map(|device| (device.name, device.id.as_str().to_owned(), ()));
    Some(devices::find(&name, there).is_some())
}

/// Why others can't hear you, if that's because of the microphone. Changes
/// within a call, and is only known on Windows.
pub fn trouble() -> Option<&'static str> {
    Some(match webrtc::trouble() {
        Some(Trouble::Refused) => "Windows' privacy settings block the microphone. Others can't hear you.",
        Some(Trouble::Missing) => "No microphone found. Others can't hear you.",
        Some(Trouble::Busy) => "Another app keeps the microphone to itself. Others can't hear you.",
        Some(Trouble::Broken) => "The microphone doesn't work. Others can't hear you.",
        None => {
            let name = IN_USE.lock().unwrap().clone();
            cable::uneven(&name?)?;
            "The two ends of your Hi-Fi Cable run at different kHz. Others hear you badly or not at all."
        }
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

/// The switches as they are for the microphone in use.
pub fn options() -> AudioSourceOptions {
    let mut settings = settings();
    let Treatment { noise_suppression, auto_gain } = *settings.treatment(is_cable());
    AudioSourceOptions {
        echo_cancellation: settings.echo_cancellation,
        noise_suppression,
        auto_gain_control: auto_gain,
    }
}

/// Whether its sound goes out just as it comes in, both channels of it: from a
/// cable, unless something was switched on for that.
pub fn as_it_is() -> bool {
    let options = options();
    is_cable() && !options.noise_suppression && !options.auto_gain_control
}

/// Hand the volume and the switches to WebRTC. The switches take hold when
/// the microphone's track is next enabled.
pub fn process() {
    let options = options();
    webrtc::set_processing(
        options.echo_cancellation,
        options.noise_suppression,
        options.auto_gain_control,
        !is_cable(),
    );
    webrtc::set_volume(settings().volume as f32);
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
    let mut cleaner =
        Cleaner::new(48_000).inspect_err(|error| tracing::warn!("the better noise removal: {error:#}")).ok();
    if let Some(cleaner) = &mut cleaner {
        // As it'll run in the call.
        priority::go_first();
        cleaner.try_out();
    }
    *CLEANER.lock().unwrap() = cleaner.map(|cleaner| Cleaning { cleaner, does: None });
    webrtc::set_cleaner(clean);
    webrtc::set_listener(|frame, _| loud::mine_was(frame));
}

/// During a call, once the microphone or the speakers are others: whether the
/// one hears the other is open again.
pub fn look_for_echo() {
    if let Some(finder) = FINDER.lock().unwrap().as_mut() {
        *finder = EchoFinder::new(Echo::Unknown);
    }
}

/// On the thread with the speakers' sound.
fn played(frame: &[f32], rate: u32) {
    if let Some(finder) = FINDER.lock().unwrap().as_mut() {
        finder.played(frame, rate);
    }
}

/// On the thread with the microphone's.
fn there_may_be_echo(frame: &[f32], rate: u32) -> bool {
    hearing::raw(frame);
    let mut finder = FINDER.lock().unwrap();
    let Some(finder) = finder.as_mut() else { return true };
    let before = finder.echo();
    let echo = finder.heard(frame, rate);
    if echo != before {
        tracing::info!(?echo, "what the speakers play, in the microphone");
        // Not here: the disk may take its time.
        std::thread::spawn(move || change(|settings| settings.hears_speakers = Some(echo == Echo::Heard)));
    }
    match echo {
        Echo::Heard => true,
        Echo::None => false,
        // A microphone may well hear the speakers. In a cable there's only
        // what's played into it.
        Echo::Unknown => !is_cable(),
    }
}

/// On the thread with the microphone's sound.
fn clean(frame: &mut [f32], rate: u32) -> bool {
    hearing::without_echo(frame);
    let Ok(mut cleaning) = CLEANER.try_lock() else { return false };
    let Some(Cleaning { cleaner, does }) = cleaning.as_mut() else { return false };
    if cleaner.rate() != rate {
        // Quick, now the model has been read.
        let Ok(other) = cleaner.at_rate(rate) else { return false };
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

/// A GStreamer source for the chosen microphone. Test rigs (with
/// `TETHER_TEST_AUDIO`) get a tone instead.
fn source() -> anyhow::Result<gst::Element> {
    if std::env::var_os("TETHER_TEST_AUDIO").is_some() {
        let tone = gst::parse::bin_from_description("audiotestsrc is-live=true wave=sine freq=523 volume=0.3", true)?;
        return Ok(tone.upcast());
    }
    if let Some(name) = settings().device
        && let Some(device) = devices::called(&name, Devices::now().microphones)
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
        crate::media::end(&self.pipeline);
    }
}

/// A short sound on the chosen speakers, until it's dropped.
struct Chime(gst::Element);

impl Chime {
    fn start() -> anyhow::Result<Self> {
        let player = ring::player(Sound::Test).ok_or_else(|| anyhow::anyhow!("no player"))?;
        if let Some(name) = settings().speakers
            && let Some(device) = devices::called(&name, Devices::now().speakers)
        {
            player.set_property("audio-sink", device.create_element(None)?);
        }
        let chime = Self(player);
        chime.0.set_state(gst::State::Playing)?;
        Ok(chime)
    }

    /// Whether it could be played, once that's known.
    fn played(&self) -> Option<bool> {
        let message = self.0.bus()?.pop_filtered(&[gst::MessageType::Error, gst::MessageType::Eos])?;
        Some(message.type_() == gst::MessageType::Eos)
    }
}

impl Drop for Chime {
    fn drop(&mut self) {
        crate::media::end(&self.0);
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
    Speakers,
    Volume,
    Processing,
}

/// A row to choose one of these devices, or the system's default.
fn chooser(title: &str, devices: Vec<(String, gst::Device)>, chosen: Option<&String>) -> (adw::ComboRow, Vec<String>) {
    let mut place = chosen.and_then(|chosen| devices::place(chosen, &devices));
    let mut names: Vec<String> = devices.into_iter().map(|(name, _)| name).collect();
    // Unplugged for now, but still the one that's chosen.
    if let (Some(chosen), None) = (chosen, place) {
        place = Some(names.len());
        names.push(chosen.clone());
    }
    let list = gtk::StringList::new(&["System Default"]);
    names.iter().for_each(|name| list.append(name));
    let row = adw::ComboRow::builder().title(title).model(&list).list_factory(&whole_names()).build();
    row.set_selected(place.map_or(0, |place| place as u32 + 1));
    pops_in(&row);
    (row, names)
}

/// Fills the list of a row with names that may be long and only differ at the
/// end, which it would cut off otherwise.
fn whole_names() -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let name = gtk::Label::builder()
            .xalign(0.0)
            .hexpand(true)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .max_width_chars(36)
            .build();
        let chosen = gtk::Image::from_icon_name("object-select-symbolic");
        let line = gtk::Box::new(gtk::Orientation::Horizontal, px(6));
        line.append(&name);
        line.append(&chosen);
        item.property_expression("item").chain_property::<gtk::StringObject>("string").bind(
            &name,
            "label",
            gtk::Widget::NONE,
        );
        item.property_expression("selected").bind(&chosen, "visible", gtk::Widget::NONE);
        item.set_child(Some(&line));
    });
    factory
}

/// The name that's selected there; none for the system's default.
fn selected(row: &adw::ComboRow, names: &[String]) -> Option<String> {
    (row.selected() as usize).checked_sub(1).and_then(|place| names.get(place).cloned())
}

/// How often it's tried again to test a microphone that stopped, a second later
/// each time: Windows takes it away for a moment when it gets other settings.
const TRIES: u32 = 5;
/// The page looks at things this often while it's on screen, and at the two
/// ends of a cable every so many times.
const EVERY: Duration = Duration::from_millis(50);
const LOOKS_A_SECOND: u32 = 20;

/// Windows' own window for the sound devices, where their kHz are set.
fn open_system_settings() {
    if let Err(error) = std::process::Command::new("control.exe").arg("mmsys.cpl,,1").spawn() {
        tracing::warn!("Windows' sound settings: {error}");
    }
}

/// The page about it in Settings. The microphone is only listened to while
/// that's on screen.
pub fn page(there: Devices, changed: impl Fn(Change) + 'static) -> adw::PreferencesPage {
    let current = settings();
    let (default, default_speakers) = (there.default_microphone, there.default_speakers);
    let (device, microphones) = chooser("Microphone", there.microphones, current.device.as_ref());
    device.set_use_markup(false);
    let (output, speakers) = chooser("Speakers", there.speakers, current.speakers.as_ref());
    output.set_use_markup(false);

    let bar = gtk::LevelBar::builder().valign(gtk::Align::Center).hexpand(true).width_request(px(200)).build();
    for offset in [gtk::LEVEL_BAR_OFFSET_LOW, gtk::LEVEL_BAR_OFFSET_HIGH, gtk::LEVEL_BAR_OFFSET_FULL] {
        bar.remove_offset_value(Some(offset));
    }
    let test = adw::ActionRow::builder().title("Test").subtitle("Say something").build();
    test.add_suffix(&bar);

    let open = gtk::Button::builder().label("Open Settings").valign(gtk::Align::Center).build();
    open.connect_clicked(|_| open_system_settings());
    let uneven = adw::ActionRow::builder().title("The Cable's Two Ends Don't Match").visible(false).build();
    uneven.add_suffix(&open);

    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, LOUDEST * 100.0, 5.0);
    scale.set_valign(gtk::Align::Center);
    scale.set_hexpand(true);
    scale.set_width_request(px(200));
    scale.add_mark(100.0, gtk::PositionType::Bottom, None);
    scale.set_value(current.volume * 100.0);
    scrolls_past(&scale);
    let volume = adw::ActionRow::builder().title("Volume").build();
    let percent = |value: f64| format!("{value:.0}%");
    volume.set_subtitle(&percent(current.volume * 100.0));
    volume.add_suffix(&scale);

    let play = gtk::Button::builder().label("Play").valign(gtk::Align::Center).build();
    let listening = adw::ActionRow::builder().title("Test").subtitle("Plays a short sound").build();
    listening.add_suffix(&play);
    listening.set_activatable_widget(Some(&play));

    let switch = |title: &str, subtitle: &str, on: bool| {
        adw::SwitchRow::builder().title(title).subtitle(subtitle).active(on).build()
    };
    let noise = switch("Remove Background Noise", "Fans, typing and hum, but also music", false);
    let echo = switch("Remove Echo", "Keep this on unless you wear headphones", current.echo_cancellation);
    let gain = switch("Automatic Volume", "Evens out loud and quiet speech", false);

    let input = adw::PreferencesGroup::new();
    input.add(&device);
    input.add(&uneven);
    input.add(&test);
    input.add(&volume);
    let heard = adw::PreferencesGroup::new();
    heard.add(&output);
    heard.add(&listening);
    let calls = adw::PreferencesGroup::builder().title("In Calls").build();
    calls.add(&noise);
    calls.add(&echo);
    calls.add(&gain);
    let page = adw::PreferencesPage::new();
    page.add(&input);
    page.add(&heard);
    page.add(&calls);

    // The one that's shown here. A cable has two of the switches to itself.
    let shown: Rc<RefCell<String>> = Rc::default();
    let filling = Rc::new(Cell::new(false));
    let show = Rc::new(clone!(
        #[strong]
        shown,
        #[strong]
        filling,
        #[weak]
        device,
        #[weak]
        noise,
        #[weak]
        gain,
        #[weak]
        calls,
        move || {
            let mut settings = settings();
            device.set_subtitle(default.as_deref().filter(|_| settings.device.is_none()).unwrap_or_default());
            let name = settings.device.take().or_else(|| default.clone()).unwrap_or_default();
            let cable = cable::is_one(&name);
            calls.set_description(cable.then_some(
                "What comes through a virtual cable is sent as it is, in stereo. If it's only your voice, \
                 its noise can be removed and its volume evened out.",
            ));
            let Treatment { noise_suppression, auto_gain } = *settings.treatment(cable);
            filling.set(true);
            noise.set_active(noise_suppression);
            gain.set_active(auto_gain);
            filling.set(false);
            shown.replace(name);
        }
    ));
    show();
    let show_speakers = clone!(
        #[weak]
        output,
        move || {
            let chosen = settings().speakers;
            let default = default_speakers.as_deref().filter(|_| chosen.is_none());
            let swallowed = chosen.as_deref().or(default).is_some_and(cable::swallows);
            let hint = swallowed.then_some("This is a virtual cable: you may not hear anyone");
            let lines: Vec<&str> = default.into_iter().chain(hint).collect();
            output.set_subtitle(&if lines.is_empty() { "Where you hear calls".to_owned() } else { lines.join("\n") });
        }
    );
    show_speakers();
    let look_at_cable = Rc::new(clone!(
        #[strong]
        shown,
        #[weak]
        uneven,
        move || {
            let name = shown.borrow().clone();
            glib::spawn_future_local(async move {
                let found = gtk::gio::spawn_blocking(move || cable::uneven(&name)).await.ok().flatten();
                if let Some((played, recorded)) = found {
                    uneven.set_subtitle(&format!(
                        "Hi-Fi Cable Input, under Playback, runs at {played} kHz and Hi-Fi Cable Output, under \
                         Recording, at {recorded}. That ruins the sound. Give both the same number: Properties, \
                         then Advanced."
                    ));
                }
                shows(&uneven, found.is_some());
            });
        }
    ));
    let changed = Rc::new(changed);
    let meter: Rc<RefCell<Option<Meter>>> = Rc::default();
    // How often one was asked for, or none: only the last one counts.
    let wanted = Rc::new(Cell::new(0u32));
    let listen = Rc::new(clone!(
        #[strong]
        meter,
        #[strong]
        wanted,
        #[weak]
        test,
        move || {
            // The old one lets go of the microphone first.
            meter.take();
            let this = wanted.get().wrapping_add(1);
            wanted.set(this);
            let (meter, wanted) = (meter.clone(), wanted.clone());
            glib::spawn_future_local(async move {
                let started = gtk::gio::spawn_blocking(Meter::start).await;
                if wanted.get() != this {
                    return;
                }
                match started.unwrap_or_else(|_| Err(anyhow::anyhow!("it panicked"))) {
                    Ok(started) => {
                        test.set_subtitle("Say something");
                        // It may have been changed meanwhile.
                        started.set_volume(settings().volume);
                        *meter.borrow_mut() = Some(started);
                    }
                    Err(error) => {
                        tracing::warn!("testing the microphone: {error:#}");
                        test.set_subtitle("Couldn't open this microphone");
                    }
                }
            });
        }
    ));
    let tries = Rc::new(Cell::new(0));
    device.connect_selected_notify(clone!(
        #[strong]
        changed,
        #[strong]
        listen,
        #[strong]
        show,
        #[strong]
        look_at_cable,
        #[strong]
        tries,
        move |row| {
            change(|settings| {
                settings.device = selected(row, &microphones);
                // That was another one.
                settings.hears_speakers = None;
                settings.gain = None;
            });
            webrtc::set_gain(None);
            show();
            look_at_cable();
            tries.set(0);
            listen();
            changed(Change::Device);
        }
    ));
    let chime: Rc<RefCell<Option<Chime>>> = Rc::default();
    output.connect_selected_notify(clone!(
        #[strong]
        changed,
        #[strong]
        chime,
        #[weak]
        listening,
        move |row| {
            change(|settings| {
                settings.speakers = selected(row, &speakers);
                settings.hears_speakers = None;
            });
            show_speakers();
            chime.take();
            listening.set_subtitle("Plays a short sound");
            changed(Change::Speakers);
        }
    ));
    play.connect_clicked(clone!(
        #[strong]
        chime,
        #[weak]
        listening,
        move |_| {
            chime.take();
            let chime = chime.clone();
            glib::spawn_future_local(async move {
                let started = gtk::gio::spawn_blocking(Chime::start).await;
                if !listening.is_mapped() {
                    return;
                }
                match started.unwrap_or_else(|_| Err(anyhow::anyhow!("it panicked"))) {
                    Ok(started) => {
                        listening.set_subtitle("Plays a short sound");
                        *chime.borrow_mut() = Some(started);
                    }
                    Err(error) => {
                        tracing::warn!("testing the speakers: {error:#}");
                        listening.set_subtitle("Couldn't play on these speakers");
                    }
                }
            });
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
    /// For a cable or not, and on or off.
    type Set = fn(&mut Settings, bool, bool);
    for (row, set) in [
        (&noise, (|settings, cable, on| settings.treatment(cable).noise_suppression = on) as Set),
        (&echo, |settings, _, on| settings.echo_cancellation = on),
        (&gain, |settings, cable, on| settings.treatment(cable).auto_gain = on),
    ] {
        row.connect_active_notify(clone!(
            #[strong]
            changed,
            #[strong]
            shown,
            #[strong]
            filling,
            move |row| {
                if !filling.get() {
                    change(|settings| set(settings, cable::is_one(&shown.borrow()), row.is_active()));
                    changed(Change::Processing);
                }
            }
        ));
    }
    let watching: Rc<Cell<Option<glib::SourceId>>> = Rc::default();
    page.connect_map(clone!(
        #[strong]
        meter,
        #[strong]
        chime,
        #[strong]
        watching,
        move |_| {
            tries.set(0);
            listen();
            let looks = Cell::new(0);
            // Not before then is the microphone tried again.
            let again = Cell::new(None);
            let watch = glib::timeout_add_local(
                EVERY,
                clone!(
                    #[strong]
                    meter,
                    #[strong]
                    listen,
                    #[strong]
                    tries,
                    #[strong]
                    look_at_cable,
                    #[strong]
                    chime,
                    #[weak]
                    test,
                    #[weak]
                    bar,
                    #[weak]
                    listening,
                    #[upgrade_or]
                    glib::ControlFlow::Break,
                    move || {
                        let look: u32 = looks.get();
                        looks.set(look + 1);
                        if cfg!(windows) && look.is_multiple_of(2 * LOOKS_A_SECOND) {
                            look_at_cable();
                        }
                        let failed = meter.borrow().as_ref().is_some_and(Meter::failed);
                        if failed {
                            meter.take();
                            test.set_subtitle("Couldn't open this microphone");
                            again.set((tries.replace(tries.get() + 1) < TRIES).then_some(look + LOOKS_A_SECOND));
                        } else if again.get() == Some(look) {
                            listen();
                        }
                        let level = meter.borrow().as_ref().map_or(0.0, Meter::level);
                        // Up at once, down gently.
                        bar.set_value(level.max(bar.value() - 0.04));
                        let played = chime.borrow().as_ref().and_then(Chime::played);
                        if let Some(played) = played {
                            chime.take();
                            if !played {
                                listening.set_subtitle("Couldn't play on these speakers");
                            }
                        }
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
        wanted.set(wanted.get().wrapping_add(1));
        meter.take();
        chime.take();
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
            speakers: Some("CABLE Input (VB-Audio Virtual Cable)".into()),
            volume: 1.35,
            echo_cancellation: true,
            voice: Treatment { noise_suppression: false, auto_gain: true },
            cable: Treatment { noise_suppression: true, auto_gain: false },
            hears_speakers: Some(false),
            gain: Some(12.5),
            found_with: Some("Ünal's mic; #2 = [best]".into()),
        };
        assert_eq!(Settings::parse(&settings.text()), settings);
        assert_eq!(Settings::parse(&Settings::default().text()), Settings::default());
        assert_eq!(Settings::parse("nonsense"), Settings::default());
        assert_eq!(Settings::parse("[Microphone]\nvolume=90\n").volume, LOUDEST);
        let cable = Settings::parse("[Microphone]\ndevice=CABLE Input (VB-Audio Virtual Cable)\n").device;
        assert_eq!(cable.as_deref(), Some("CABLE Output (VB-Audio Virtual Cable)"), "the end that can be recorded");
        // From before one could choose speakers, and before cables were told
        // from microphones.
        let before = Settings::parse("[Microphone]\ndevice=Webcam\nvolume=1\nnoise-suppression=false\n");
        assert_eq!((before.device.as_deref(), before.speakers), (Some("Webcam"), None));
        assert_eq!(before.voice, Treatment { noise_suppression: false, auto_gain: true });
        assert_eq!(before.cable, Settings::default().cable);
    }

    #[test]
    fn what_a_call_found_out_is_for_the_same_microphone() {
        let mut settings = Settings { hears_speakers: Some(true), gain: Some(12.5), ..Settings::default() };
        let mut found = |microphone| {
            let another = settings.meet(microphone);
            (another, settings.hears_speakers, settings.gain)
        };
        assert_eq!(found("Webcam"), (false, Some(true), Some(12.5)), "saved by an older Tether");
        assert_eq!(found("Webcam"), (false, Some(true), Some(12.5)));
        assert_eq!(found("Headset"), (true, None, None));
        assert_eq!(found("Headset"), (false, None, None));
    }

    #[test]
    fn the_bar_follows_the_ear() {
        assert_eq!(shown(0.0), 0.0);
        assert_eq!(shown(1.0), 1.0);
        assert!((shown(0.0316) - 0.5).abs() < 0.01, "-30 dB is halfway");
        assert_eq!(shown(0.00001), 0.0);
    }
}
