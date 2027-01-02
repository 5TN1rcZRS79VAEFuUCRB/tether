//! Playing sound and video from memory, with GStreamer: decrypted files are
//! never written to disk.

use std::{
    cell::{Cell, RefCell},
    ops::Range,
    rc::{Rc, Weak},
    sync::{Arc, Mutex},
    time::Duration,
};

use adw::prelude::*;
use gst::prelude::*;
use gst_video::prelude::*;
use gtk::{
    gdk, gio,
    glib::{self, clone},
    graphene,
};

use crate::{
    call::{
        engine::{Frame, FrameSlot},
        pixels::Spare,
    },
    look,
    zoom::px,
};

/// Get GStreamer ready in the background: the first time after an update it
/// looks through all its plugins, which would hold up the window for seconds
/// at the first ring, voice message or video.
pub fn get_ready() {
    std::thread::spawn(|| {
        if let Err(error) = gst::init() {
            tracing::warn!("GStreamer: {error}");
        }
    });
}

/// Finds the devices of these classes (such as "Audio/Source").
pub fn device_monitor(classes: &[&str]) -> gst::DeviceMonitor {
    #[cfg(target_os = "linux")]
    keep_pipewire_looking();
    let monitor = gst::DeviceMonitor::new();
    for class in classes {
        monitor.add_filter(Some(class), None);
    }
    monitor
}

/// PipeWire's plugin crashes when a device comes or changes just as it stops
/// looking for them (up to 1.6.12 at least), like when a call starts with
/// Settings open. So it's started once, and then never stops.
#[cfg(target_os = "linux")]
fn keep_pipewire_looking() {
    static KEPT: Mutex<bool> = Mutex::new(false);
    let mut kept = KEPT.lock().unwrap();
    if *kept {
        return;
    }
    let Some(provider) = gst::DeviceProviderFactory::by_name("pipewiredeviceprovider") else { return };
    if provider.start().is_ok() {
        // Nothing there: PipeWire may not be running yet.
        if provider.devices().is_empty() {
            provider.stop();
        } else {
            *kept = true;
        }
    }
}

/// A player for `bytes`, stopped. `on_end` runs (on the main thread) when it
/// finishes, or with what went wrong.
pub struct Player {
    playbin: gst::Element,
    speed: Cell<f64>,
    _bus_watch: Option<gst::bus::BusWatchGuard>,
}

impl Player {
    pub fn new(bytes: glib::Bytes, on_end: impl Fn(Option<String>) + 'static) -> anyhow::Result<Self> {
        Self::build(bytes, None, on_end)
    }

    /// Frames go to `on_frame`, on the main thread.
    pub fn video(
        bytes: glib::Bytes,
        on_frame: impl Fn(gdk::Texture) + 'static,
        on_end: impl Fn(Option<String>) + 'static,
    ) -> anyhow::Result<Self> {
        Self::build(bytes, Some(Box::new(on_frame)), on_end)
    }

    fn build(
        bytes: glib::Bytes,
        on_frame: Option<Box<dyn Fn(gdk::Texture)>>,
        on_end: impl Fn(Option<String>) + 'static,
    ) -> anyhow::Result<Self> {
        let playbin = plays(bytes)?;
        if std::env::var_os("TETHER_TEST_AUDIO").is_some() {
            // Test rigs: keep time without touching real speakers.
            let silent = gst::ElementFactory::make("fakesink").property("sync", true).build()?;
            playbin.set_property("audio-sink", &silent);
        }
        let video = on_frame.is_some();
        match on_frame {
            Some(on_frame) => {
                show(&frames_of(&playbin)?, on_frame);
            }
            None => {
                // A sound file's cover isn't a video.
                playbin.set_property_from_str("flags", "audio+soft-volume");
                // Voices stay as low as they are when they're played faster.
                if let Ok(tempo) = gst::ElementFactory::make("scaletempo").build() {
                    playbin.set_property("audio-filter", &tempo);
                }
            }
        }
        let bus_watch = playbin.bus().and_then(|bus| {
            bus.add_watch_local(move |_, message| {
                match message.view() {
                    gst::MessageView::Eos(_) => on_end(None),
                    gst::MessageView::Error(error) => {
                        tracing::warn!("couldn't play: {} ({:?})", error.error(), error.debug());
                        let codecs =
                            video && cfg!(target_os = "linux") && gst::ElementFactory::find("avdec_h264").is_none();
                        on_end(Some(if codecs {
                            "playing videos needs gst-libav installed".into()
                        } else {
                            error.error().to_string()
                        }));
                    }
                    _ => {}
                }
                glib::ControlFlow::Continue
            })
            .ok()
        });
        Ok(Self { playbin, speed: Cell::new(1.0), _bus_watch: bus_watch })
    }

    pub fn play(&self) {
        let _ = self.playbin.set_state(gst::State::Playing);
    }

    pub fn pause(&self) {
        let _ = self.playbin.set_state(gst::State::Paused);
    }

    pub fn seek(&self, to: Duration) {
        let to = gst::ClockTime::from_nseconds(to.as_nanos() as u64);
        // To the very spot, not the nearest whole picture before it: screen
        // recordings can have one at the start only, so that went back to 0.
        let _ = self.playbin.seek(
            self.speed.get(),
            gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE,
            gst::SeekType::Set,
            to,
            gst::SeekType::None,
            gst::ClockTime::NONE,
        );
    }

    /// Go on from there, at that speed.
    pub fn start_at(&self, to: Duration, speed: f64) {
        self.speed.set(speed);
        self.seek(to);
    }

    /// 1 is as it was recorded. Like seeking, not before it knows how long
    /// it is.
    pub fn set_speed(&self, speed: f64) {
        self.speed.set(speed);
        self.seek(self.position());
    }

    pub fn position(&self) -> Duration {
        self.playbin.query_position::<gst::ClockTime>().map(Duration::from).unwrap_or_default()
    }

    pub fn duration(&self) -> Option<Duration> {
        self.playbin.query_duration::<gst::ClockTime>().map(Duration::from)
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        end(&self.playbin);
    }
}

/// Stop it for good. Nothing on the screen may wait for that: a graphics card
/// takes up to half a second to put away what it decoded a video with.
pub fn end(pipeline: &impl IsA<gst::Element>) {
    let pipeline = pipeline.upcast_ref::<gst::Element>();
    let ends = pipeline.clone();
    let thread = std::thread::Builder::new().name("player-ends".into());
    if thread.spawn(move || ends.set_state(gst::State::Null).is_ok()).is_err() {
        let _ = pipeline.set_state(gst::State::Null);
    }
}

/// What plays these bytes, not told yet where to.
fn plays(bytes: glib::Bytes) -> anyhow::Result<gst::Element> {
    gst::init()?;
    let playbin = gst::ElementFactory::make("playbin").property("uri", "appsrc://").build()?;
    playbin.connect("source-setup", false, move |values| {
        let source = values[1].get::<gst::Element>().ok()?.downcast::<gst_app::AppSrc>().ok()?;
        feed(&source, bytes.clone());
        None
    });
    Ok(playbin)
}

/// Hand out `bytes` from wherever the player asks: videos often keep their
/// index at the end.
fn feed(source: &gst_app::AppSrc, bytes: glib::Bytes) {
    source.set_format(gst::Format::Bytes);
    source.set_stream_type(gst_app::AppStreamType::RandomAccess);
    source.set_size(bytes.len() as i64);
    let next = Arc::new(Mutex::new(0usize));
    source.set_callbacks(
        gst_app::AppSrcCallbacks::builder()
            .need_data({
                let next = next.clone();
                move |source, wanted| {
                    let range = {
                        let mut next = next.lock().unwrap();
                        let range = part(*next, wanted as usize, bytes.len());
                        *next = range.end;
                        range
                    };
                    if range.is_empty() {
                        let _ = source.end_of_stream();
                        return;
                    }
                    let mut buffer = gst::Buffer::from_slice(glib::Bytes::from_bytes(&bytes, range.clone()));
                    if let Some(buffer) = buffer.get_mut() {
                        buffer.set_offset(range.start as u64);
                    }
                    let _ = source.push_buffer(buffer);
                }
            })
            .seek_data(move |_, to| {
                *next.lock().unwrap() = to as usize;
                true
            })
            .build(),
    );
}

fn part(from: usize, wanted: usize, length: usize) -> Range<usize> {
    // Asked for "anything" (the largest number there is), give a fair piece.
    let wanted = if wanted == 0 || wanted >= u32::MAX as usize { 64 * 1024 } else { wanted };
    let from = from.min(length);
    from..from.saturating_add(wanted).min(length)
}

/// It draws nothing itself: a video's frames come out of here.
fn frames_of(playbin: &gst::Element) -> anyhow::Result<gst_app::AppSink> {
    let bin = gst::parse::bin_from_description(
        "videoconvert ! videoscale ! \
         video/x-raw,format=RGBA,width=[1,1920],height=[1,1920],pixel-aspect-ratio=1/1 ! \
         appsink name=frames max-buffers=2 drop=true",
        true,
    )?;
    let sink = bin
        .by_name("frames")
        .and_then(|sink| sink.downcast::<gst_app::AppSink>().ok())
        .ok_or_else(|| anyhow::anyhow!("no appsink"))?;
    playbin.set_property("video-sink", &bin);
    // Phones film sideways and note which way is up.
    if let Ok(upright) = gst::ElementFactory::make("videoflip").property_from_str("video-direction", "auto").build() {
        playbin.set_property("video-filter", &upright);
    }
    Ok(sink)
}

/// Every frame becomes a texture.
fn show(sink: &gst_app::AppSink, on_frame: Box<dyn Fn(gdk::Texture)>) {
    let slot = FrameSlot::default();
    let (tell, told) = async_channel::bounded::<()>(1);
    let put = {
        let (slot, spare) = (slot.clone(), Spare::default());
        Arc::new(move |sample: Option<gst::Sample>| {
            if let Some(frame) = sample.as_ref().and_then(|sample| frame(sample, &spare)) {
                slot.put(frame);
                let _ = tell.try_send(());
            }
        })
    };
    sink.set_callbacks(
        gst_app::AppSinkCallbacks::builder()
            .new_preroll({
                let put = put.clone();
                move |sink| {
                    put(sink.pull_preroll().ok());
                    Ok(gst::FlowSuccess::Ok)
                }
            })
            .new_sample(move |sink| {
                put(sink.pull_sample().ok());
                Ok(gst::FlowSuccess::Ok)
            })
            .build(),
    );
    // Ends when the sink, and `tell` with it, goes away.
    glib::spawn_future_local(async move {
        while told.recv().await.is_ok() {
            if let Some(frame) = slot.take() {
                on_frame(crate::call::texture(frame).upcast());
            }
        }
    });
}

fn frame(sample: &gst::Sample, spare: &Spare) -> Option<Frame> {
    let info = gst_video::VideoInfo::from_caps(sample.caps()?).ok()?;
    let frame = gst_video::VideoFrameRef::from_buffer_ref_readable(sample.buffer()?, &info).ok()?;
    let (row, stride) = (info.width() as usize * 4, frame.plane_stride()[0] as usize);
    let mut rgba = spare.pixels(row * info.height() as usize);
    let mut lines = frame.plane_data(0).ok()?.chunks(stride);
    for to in rgba.chunks_exact_mut(row) {
        to.copy_from_slice(lines.next()?.get(..row)?);
    }
    Some(Frame { width: info.width(), height: info.height(), rgba })
}

/// What shows a video larger.
type Enlarge = Box<dyn Fn(&Rc<Video>)>;

/// A video in a message: its first frame with a play button, then controls.
pub struct Video {
    pub root: gtk::Box,
    picture: gtk::Picture,
    start: gtk::Button,
    controls: gtk::Box,
    /// What those are in. Shown large, it's over the video, and whoever shows
    /// it puts it there.
    pub below: gtk::Widget,
    toggle: gtk::Button,
    place: gtk::Scale,
    time: gtk::Label,
    /// What the picture and the button are in.
    pub frame: gtk::Overlay,
    /// The one that shows what the player plays.
    shows: RefCell<Rc<RefCell<Weak<Self>>>>,
    player: RefCell<Option<Player>>,
    playing: Cell<bool>,
    /// The app is moving the slider, not the person.
    placing: Cell<bool>,
    on_error: Box<dyn Fn(&str)>,
    on_enlarge: RefCell<Option<Enlarge>>,
}

impl Video {
    /// `load` gets the file when it's first played. With `whole` it fills
    /// the space it has (as pictures shown large do), otherwise it's as big
    /// as a message has room for.
    pub fn new(whole: bool, load: impl Fn(Rc<Self>) + 'static, on_error: impl Fn(&str) + 'static) -> Rc<Self> {
        let picture = gtk::Picture::builder()
            .content_fit(gtk::ContentFit::Contain)
            .can_shrink(true)
            .width_request(px(240))
            .height_request(px(135))
            .build();
        let start = gtk::Button::builder()
            .icon_name("media-playback-start-symbolic")
            .tooltip_text("Play")
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .build();
        start.add_css_class("circular");
        start.add_css_class("osd");
        start.add_css_class("video-start");
        let stack = gtk::Overlay::builder().child(&picture).build();
        stack.add_css_class("video");
        stack.set_overflow(gtk::Overflow::Hidden);
        stack.add_overlay(&start);
        let button = |icon: &str, label: &str| {
            let button = gtk::Button::builder().icon_name(icon).tooltip_text(label).build();
            button.add_css_class("flat");
            button.add_css_class("circular");
            button
        };
        let toggle = button("media-playback-pause-symbolic", "Pause");
        let place = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.0, 1.0, 0.01);
        place.set_hexpand(true);
        place.update_property(&[gtk::accessible::Property::Label("Position")]);
        look::scrolls_past(&place);
        let time = gtk::Label::new(None);
        time.add_css_class("numeric");
        time.add_css_class("meta");
        let enlarge = button("view-fullscreen-symbolic", "Enlarge");
        enlarge.set_visible(!whole);
        let controls = gtk::Box::builder().spacing(px(4)).build();
        controls.append(&toggle);
        controls.append(&place);
        controls.append(&time);
        controls.append(&enlarge);
        let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let below: gtk::Widget = if whole {
            stack.set_vexpand(true);
            stack.set_hexpand(true);
            controls.add_css_class("osd");
            controls.add_css_class("video-controls");
            column.append(&stack);
            root.append(&column);
            let crossfade = gtk::RevealerTransitionType::Crossfade;
            gtk::Revealer::builder().child(&controls).transition_type(crossfade).reveal_child(false).build().upcast()
        } else {
            picture.add_css_class("coming");
            let tall =
                adw::Clamp::builder().orientation(gtk::Orientation::Vertical).maximum_size(400).child(&stack).build();
            column.append(&tall);
            let below = look::Eased::new(&controls);
            column.append(&below);
            root.set_halign(gtk::Align::Start);
            root.append(&adw::Clamp::builder().maximum_size(480).tightening_threshold(480).child(&column).build());
            controls.set_visible(false);
            below.upcast()
        };

        let video = Rc::new(Self {
            root,
            picture,
            start,
            controls,
            below,
            toggle,
            place,
            time,
            frame: stack,
            shows: RefCell::default(),
            player: RefCell::default(),
            playing: Cell::new(false),
            placing: Cell::new(false),
            on_error: Box::new(on_error),
            on_enlarge: RefCell::default(),
        });
        video.start.connect_clicked(clone!(
            #[weak]
            video,
            move |start| {
                start.set_sensitive(false);
                load(video);
            }
        ));
        video.toggle.connect_clicked(clone!(
            #[weak]
            video,
            move |_| video.set_playing(!video.playing.get())
        ));
        video.place.connect_value_changed(clone!(
            #[weak]
            video,
            move |place| {
                if !video.placing.get()
                    && let Some(player) = video.player.borrow().as_ref()
                {
                    player.seek(Duration::from_secs_f64(place.value().max(0.0)));
                }
            }
        ));
        enlarge.connect_clicked(clone!(
            #[weak]
            video,
            move |_| {
                if let Some(enlarge) = video.on_enlarge.borrow().as_ref() {
                    enlarge(&video);
                }
            }
        ));
        // Not on screen any more (another conversation, a closed window): stop.
        video.root.connect_unmap(clone!(
            #[weak]
            video,
            move |_| {
                // Unless its message is only being drawn again.
                glib::idle_add_local_once(move || {
                    if !video.root.is_mapped() {
                        video.set_playing(false);
                    }
                });
            }
        ));
        video
    }

    /// Leave room for a video this big until there's something to show.
    pub fn reserve(&self, width: i32, height: i32) {
        self.picture.set_size_request(-1, -1);
        self.picture.set_paintable(Some(&gdk::Paintable::new_empty(width, height)));
    }

    pub fn show(&self, texture: &gdk::Texture) {
        self.picture.remove_css_class("coming");
        self.picture.set_size_request(-1, -1);
        self.picture.set_paintable(Some(texture));
    }

    /// Its first picture, which was waited for.
    pub fn show_first(&self, texture: &gdk::Texture) {
        self.picture.set_size_request(-1, -1);
        look::arrive(&self.picture, texture, |picture| picture.remove_css_class("coming"));
    }

    /// What there is to see of it at the moment.
    pub fn picture(&self) -> Option<gdk::Texture> {
        self.picture.paintable().and_downcast()
    }

    /// Where all of that lies on it.
    pub fn area(&self) -> Option<graphene::Rect> {
        let room = self.picture.compute_bounds(&self.root)?;
        let wide = self.picture.paintable()?.intrinsic_aspect_ratio() as f32;
        let across = room.width().min(room.height() * wide);
        let (middle, high) = (room.center(), across / wide);
        Some(graphene::Rect::new(middle.x() - across / 2.0, middle.y() - high / 2.0, across, high))
    }

    /// How much there is to see of what's over the picture.
    pub fn fade(&self, shown: f64) {
        self.start.set_opacity(shown);
    }

    /// The large button makes room for the small ones, or the other way round.
    fn set_started(&self, started: bool) {
        look::fade(&self.start, !started);
        self.start.set_sensitive(!started);
        match self.below.downcast_ref::<gtk::Revealer>() {
            Some(below) => below.set_reveal_child(started),
            None => self.controls.set_visible(started),
        }
    }

    /// It has been started, and somebody stopped it.
    pub fn is_paused(&self) -> bool {
        self.player.borrow().is_some() && !self.playing.get()
    }

    /// Its button to have it larger does that.
    pub fn connect_enlarge(&self, enlarge: impl Fn(&Rc<Self>) + 'static) {
        self.on_enlarge.replace(Some(Box::new(enlarge)));
    }

    /// That one goes on with what this one plays.
    pub fn hand_over(self: &Rc<Self>, to: &Rc<Self>) {
        let Some(player) = self.player.take() else { return };
        let shows = self.shows.take();
        shows.replace(Rc::downgrade(to));
        to.shows.replace(shows);
        to.player.replace(Some(player));
        if let Some(picture) = self.picture() {
            to.show(&picture);
        }
        to.set_started(true);
        to.time.set_label(&self.time.label());
        to.tell(self.playing.replace(false));
        to.follow();
    }

    pub fn play(self: &Rc<Self>, bytes: glib::Bytes) {
        let shows = Rc::new(RefCell::new(Rc::downgrade(self)));
        self.shows.replace(shows.clone());
        let shown = move || shows.borrow().upgrade();
        let player = Player::video(
            bytes,
            clone!(
                #[strong]
                shown,
                move |texture| {
                    if let Some(video) = shown() {
                        video.show(&texture);
                        video.say_place();
                    }
                }
            ),
            {
                move |error| {
                    let Some(video) = shown() else { return };
                    if let Some(error) = error {
                        (video.on_error)(&error);
                        glib::idle_add_local_once(move || video.reset());
                        return;
                    }
                    video.set_playing(false);
                    if let Some(player) = video.player.borrow().as_ref() {
                        player.seek(Duration::ZERO);
                    }
                }
            },
        );
        match player {
            Ok(player) => *self.player.borrow_mut() = Some(player),
            Err(error) => {
                (self.on_error)(&error.to_string());
                return self.reset();
            }
        }
        self.set_started(true);
        self.set_playing(true);
        self.follow();
    }

    /// Say how long it takes, for as long as it's the one that plays it.
    fn follow(self: &Rc<Self>) {
        let video = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(200), move || {
            let Some(video) = video.upgrade() else { return glib::ControlFlow::Break };
            if !video.say_place() {
                return glib::ControlFlow::Break;
            }
            let player = video.player.borrow();
            let Some(player) = player.as_ref() else { return glib::ControlFlow::Break };
            let (at, length) = (player.position(), player.duration().unwrap_or_default());
            let clock = |time: Duration| tether_core::format_duration(time.as_millis() as u64);
            video.time.set_label(&format!("{} / {}", clock(at), clock(length)));
            glib::ControlFlow::Continue
        });
    }

    /// And where it is: with each picture, so the slider glides. Whether it
    /// plays anything.
    fn say_place(&self) -> bool {
        let player = self.player.borrow();
        let Some(player) = player.as_ref() else { return false };
        // Not out of somebody's hand.
        if self.place.has_css_class("dragging") {
            return true;
        }
        let (at, length) = (player.position(), player.duration().unwrap_or_default());
        self.placing.set(true);
        self.place.set_range(0.0, length.as_secs_f64().max(0.01));
        self.place.set_value(at.as_secs_f64());
        self.placing.set(false);
        true
    }

    /// Back to the play button.
    pub fn reset(&self) {
        self.player.take();
        self.playing.set(false);
        self.set_started(false);
    }

    /// How many percent of it are here, while it's being fetched to play.
    pub fn fetched(&self, percent: Option<u8>) {
        match percent {
            Some(percent) => self.start.set_label(&format!("{percent}%")),
            None => self.start.set_icon_name("media-playback-start-symbolic"),
        }
    }

    /// Pause or go on, or start if it hasn't yet.
    pub fn press(&self) {
        if self.player.borrow().is_some() {
            self.set_playing(!self.playing.get());
        } else if self.start.is_sensitive() {
            self.start.emit_clicked();
        }
    }

    pub fn is_playing(&self) -> bool {
        self.playing.get()
    }

    pub fn set_playing(&self, playing: bool) {
        let player = self.player.borrow();
        let Some(player) = player.as_ref() else { return };
        if playing {
            player.play();
        } else {
            player.pause();
        }
        self.tell(playing);
    }

    /// The button says what it does.
    fn tell(&self, playing: bool) {
        self.playing.set(playing);
        let (icon, label) = if playing {
            ("media-playback-pause-symbolic", "Pause")
        } else {
            ("media-playback-start-symbolic", "Play")
        };
        self.toggle.set_icon_name(icon);
        self.toggle.set_tooltip_text(Some(label));
    }
}

/// What decodes a video's first frame: without the graphics card, which takes
/// a while to get ready, it's there much sooner. Tether for Windows doesn't
/// bring what that needs, and other computers may not have it either.
const FIRST_BY: &[&str] = if cfg!(windows) { &["video"] } else { &["video+force-sw-decoders", "video"] };

/// A video's first frame. That takes a while: not on the thread that draws.
pub async fn first_frame(bytes: glib::Bytes) -> Option<gdk::Texture> {
    let first = move || FIRST_BY.iter().find_map(|by| first_by(&bytes, by).ok());
    gio::spawn_blocking(first).await.ok()?
}

fn first_by(bytes: &glib::Bytes, by: &str) -> anyhow::Result<gdk::Texture> {
    let playbin = plays(bytes.clone())?;
    playbin.set_property_from_str("flags", by);
    let sink = frames_of(&playbin)?;
    let first = || {
        playbin.set_state(gst::State::Paused)?;
        let over = [gst::MessageType::AsyncDone, gst::MessageType::Error];
        // Not every one has pictures in it.
        let said = playbin.bus().and_then(|bus| bus.timed_pop_filtered(gst::ClockTime::from_seconds(10), &over));
        if let Some(gst::MessageView::Error(error)) = said.as_ref().map(|said| said.view()) {
            anyhow::bail!("{}", error.error());
        }
        let first = sink.try_pull_preroll(gst::ClockTime::ZERO);
        let first = first.and_then(|first| frame(&first, &Spare::default()));
        Ok(crate::call::texture(first.ok_or_else(|| anyhow::anyhow!("no pictures"))?).upcast())
    };
    let first = first();
    let _ = playbin.set_state(gst::State::Null);
    first
}

#[cfg(test)]
mod tests {
    use super::part;

    #[test]
    fn parts_stay_inside() {
        assert_eq!(part(0, 10, 100), 0..10);
        assert_eq!(part(95, 10, 100), 95..100);
        assert_eq!(part(200, 10, 100), 100..100);
        assert_eq!(part(0, u32::MAX as usize, 100_000), 0..65536);
    }
}
