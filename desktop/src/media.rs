//! Playing sound and video from memory, with GStreamer: decrypted files are
//! never written to disk.

use std::{
    cell::{Cell, RefCell},
    ops::Range,
    rc::Rc,
    sync::{Arc, Mutex},
    time::Duration,
};

use adw::prelude::*;
use gst::prelude::*;
use gst_video::prelude::*;
use gtk::{
    gdk,
    glib::{self, clone},
};

use crate::call::engine::{Frame, FrameSlot};

/// A player for `bytes`, stopped. `on_end` runs (on the main thread) when it
/// finishes, or with what went wrong.
pub struct Player {
    playbin: gst::Element,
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
        gst::init()?;
        let playbin = gst::ElementFactory::make("playbin").property("uri", "appsrc://").build()?;
        if std::env::var_os("TETHER_TEST_AUDIO").is_some() {
            // Test rigs: keep time without touching real speakers.
            let silent = gst::ElementFactory::make("fakesink").property("sync", true).build()?;
            playbin.set_property("audio-sink", &silent);
        }
        let video = on_frame.is_some();
        match on_frame {
            Some(on_frame) => {
                playbin.set_property("video-sink", &video_sink(on_frame)?);
                // Phones film sideways and note which way is up.
                if let Ok(upright) =
                    gst::ElementFactory::make("videoflip").property_from_str("video-direction", "auto").build()
                {
                    playbin.set_property("video-filter", &upright);
                }
            }
            // A sound file's cover isn't a video.
            None => playbin.set_property_from_str("flags", "audio+soft-volume"),
        }
        playbin.connect("source-setup", false, move |values| {
            let source = values[1].get::<gst::Element>().ok()?.downcast::<gst_app::AppSrc>().ok()?;
            feed(&source, bytes.clone());
            None
        });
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
        Ok(Self { playbin, _bus_watch: bus_watch })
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
        let _ = self.playbin.seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE, to);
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
        let _ = self.playbin.set_state(gst::State::Null);
    }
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

/// Draws nothing itself: every frame becomes a texture.
fn video_sink(on_frame: Box<dyn Fn(gdk::Texture)>) -> anyhow::Result<gst::Element> {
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
    let slot = FrameSlot::default();
    let (tell, told) = async_channel::bounded::<()>(1);
    let put = {
        let slot = slot.clone();
        Arc::new(move |sample: Option<gst::Sample>| {
            if let Some(frame) = sample.as_ref().and_then(frame) {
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
    Ok(bin.upcast())
}

fn frame(sample: &gst::Sample) -> Option<Frame> {
    let info = gst_video::VideoInfo::from_caps(sample.caps()?).ok()?;
    let frame = gst_video::VideoFrameRef::from_buffer_ref_readable(sample.buffer()?, &info).ok()?;
    let (row, stride) = (info.width() as usize * 4, frame.plane_stride()[0] as usize);
    let mut rgba = Vec::with_capacity(row * info.height() as usize);
    for line in frame.plane_data(0).ok()?.chunks(stride).take(info.height() as usize) {
        rgba.extend_from_slice(line.get(..row)?);
    }
    Some(Frame { width: info.width(), height: info.height(), rgba })
}

/// A video in a message: its first frame with a play button, then controls.
pub struct Video {
    pub root: gtk::Box,
    picture: gtk::Picture,
    start: gtk::Button,
    controls: gtk::Box,
    toggle: gtk::Button,
    place: gtk::Scale,
    time: gtk::Label,
    /// The full-screen window and its picture, while there is one.
    large: RefCell<Option<(gtk::Window, gtk::Picture)>>,
    player: RefCell<Option<Player>>,
    playing: Cell<bool>,
    /// The app is moving the slider, not the person.
    placing: Cell<bool>,
    on_error: Box<dyn Fn(&str)>,
}

impl Video {
    /// `load` gets the file when it's first played.
    pub fn new(load: impl Fn(Rc<Self>) + 'static, on_error: impl Fn(&str) + 'static) -> Rc<Self> {
        let picture = gtk::Picture::builder()
            .content_fit(gtk::ContentFit::Contain)
            .can_shrink(true)
            .width_request(240)
            .height_request(135)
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
        let time = gtk::Label::new(None);
        time.add_css_class("numeric");
        time.add_css_class("meta");
        let enlarge = button("view-fullscreen-symbolic", "Full Screen");
        let controls = gtk::Box::builder().spacing(4).visible(false).build();
        controls.append(&toggle);
        controls.append(&place);
        controls.append(&time);
        controls.append(&enlarge);
        let tall =
            adw::Clamp::builder().orientation(gtk::Orientation::Vertical).maximum_size(400).child(&stack).build();
        let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        column.append(&tall);
        column.append(&controls);
        let root = gtk::Box::builder().halign(gtk::Align::Start).build();
        root.append(&adw::Clamp::builder().maximum_size(480).tightening_threshold(480).child(&column).build());

        let video = Rc::new(Self {
            root,
            picture,
            start,
            controls,
            toggle,
            place,
            time,
            large: RefCell::default(),
            player: RefCell::default(),
            playing: Cell::new(false),
            placing: Cell::new(false),
            on_error: Box::new(on_error),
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
            move |_| video.enlarge()
        ));
        // Not on screen any more (another conversation, a closed window): stop.
        video.root.connect_unmap(clone!(
            #[weak]
            video,
            move |_| {
                // Unless its message is only being drawn again.
                glib::idle_add_local_once(move || {
                    if !video.root.is_mapped() && video.large.borrow().is_none() {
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
        self.picture.set_size_request(-1, -1);
        self.picture.set_paintable(Some(texture));
        if let Some((_, picture)) = self.large.borrow().as_ref() {
            picture.set_paintable(Some(texture));
        }
    }

    /// Show the first frame, without keeping a player around for it;
    /// `shown` gets it too.
    pub fn show_first_frame(self: &Rc<Self>, bytes: glib::Bytes, shown: impl Fn(&gdk::Texture) + 'static) {
        let holder: Rc<RefCell<Option<Player>>> = Rc::default();
        // Dropped from an idle callback: not from inside its own.
        let finish = |holder: &Rc<RefCell<Option<Player>>>| {
            let holder = holder.clone();
            glib::idle_add_local_once(move || drop(holder.take()));
        };
        let player = Player::video(
            bytes,
            clone!(
                #[weak(rename_to = video)]
                self,
                #[strong]
                holder,
                move |texture| {
                    if video.player.borrow().is_none() {
                        video.show(&texture);
                    }
                    shown(&texture);
                    finish(&holder);
                }
            ),
            clone!(
                #[strong]
                holder,
                move |_| finish(&holder)
            ),
        );
        if let Ok(player) = player {
            player.pause();
            *holder.borrow_mut() = Some(player);
        }
    }

    pub fn play(self: &Rc<Self>, bytes: glib::Bytes) {
        let player = Player::video(
            bytes,
            clone!(
                #[weak(rename_to = video)]
                self,
                move |texture| video.show(&texture)
            ),
            clone!(
                #[weak(rename_to = video)]
                self,
                move |error| {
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
            ),
        );
        match player {
            Ok(player) => *self.player.borrow_mut() = Some(player),
            Err(error) => {
                (self.on_error)(&error.to_string());
                return self.reset();
            }
        }
        self.start.set_visible(false);
        self.controls.set_visible(true);
        self.set_playing(true);
        let video = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(200), move || {
            let Some(video) = video.upgrade() else { return glib::ControlFlow::Break };
            let player = video.player.borrow();
            let Some(player) = player.as_ref() else { return glib::ControlFlow::Break };
            let (at, length) = (player.position(), player.duration().unwrap_or_default());
            let clock = |time: Duration| tether_core::format_duration(time.as_millis() as u64);
            video.time.set_label(&format!("{} / {}", clock(at), clock(length)));
            video.placing.set(true);
            video.place.set_range(0.0, length.as_secs_f64().max(0.01));
            video.place.set_value(at.as_secs_f64());
            video.placing.set(false);
            glib::ControlFlow::Continue
        });
    }

    /// Back to the play button.
    pub fn reset(&self) {
        self.player.take();
        self.playing.set(false);
        self.controls.set_visible(false);
        self.start.set_visible(true);
        self.start.set_sensitive(true);
    }

    pub fn set_playing(&self, playing: bool) {
        let player = self.player.borrow();
        let Some(player) = player.as_ref() else { return };
        self.playing.set(playing);
        if playing {
            player.play();
        } else {
            player.pause();
        }
        let (icon, label) = if playing {
            ("media-playback-pause-symbolic", "Pause")
        } else {
            ("media-playback-start-symbolic", "Play")
        };
        self.toggle.set_icon_name(icon);
        self.toggle.set_tooltip_text(Some(label));
    }

    /// On the whole screen, until Escape, a click on the button, or a double click.
    fn enlarge(self: &Rc<Self>) {
        if self.large.borrow().is_some() {
            return;
        }
        let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Contain).can_shrink(true).build();
        picture.set_paintable(self.picture.paintable().as_ref());
        let close = gtk::Button::builder()
            .icon_name("view-restore-symbolic")
            .tooltip_text("Exit Full Screen")
            .halign(gtk::Align::End)
            .valign(gtk::Align::Start)
            .margin_top(16)
            .margin_end(16)
            .build();
        close.add_css_class("circular");
        close.add_css_class("osd");
        let overlay = gtk::Overlay::builder().child(&picture).build();
        overlay.add_overlay(&close);
        let window = gtk::Window::builder().title("Video").child(&overlay).decorated(false).build();
        window.add_css_class("video-window");
        window.set_transient_for(self.root.root().and_downcast::<gtk::Window>().as_ref());
        close.connect_clicked(clone!(
            #[weak]
            window,
            move |_| window.close()
        ));
        let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        keys.connect_key_pressed(clone!(
            #[weak]
            window,
            #[weak(rename_to = video)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, _| {
                match key {
                    gdk::Key::Escape => window.close(),
                    gdk::Key::space => video.set_playing(!video.playing.get()),
                    _ => return glib::Propagation::Proceed,
                }
                glib::Propagation::Stop
            }
        ));
        window.add_controller(keys);
        let click = gtk::GestureClick::new();
        click.connect_pressed(clone!(
            #[weak]
            window,
            move |_, presses, _, _| {
                if presses == 2 {
                    window.close();
                }
            }
        ));
        picture.add_controller(click);
        window.connect_close_request(clone!(
            #[weak(rename_to = video)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_| {
                video.large.take();
                glib::Propagation::Proceed
            }
        ));
        window.fullscreen();
        window.present();
        *self.large.borrow_mut() = Some((window, picture));
    }
}

/// A picture on the whole screen, until Escape, a click, or the button.
/// Gives the picture shown, so a sharper one can take its place.
pub fn show_large(
    parent: Option<gtk::Window>,
    paintable: Option<&gdk::Paintable>,
    on_save: Option<Box<dyn Fn()>>,
) -> gtk::Picture {
    let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Contain).can_shrink(true).build();
    picture.set_paintable(paintable);
    let corner_button = |icon: &str, tip: &str| {
        let button = gtk::Button::builder().icon_name(icon).tooltip_text(tip).build();
        button.add_css_class("circular");
        button.add_css_class("osd");
        button
    };
    let save = corner_button("document-save-symbolic", "Save");
    let close = corner_button("window-close-symbolic", "Close");
    let buttons = gtk::Box::builder()
        .spacing(8)
        .halign(gtk::Align::End)
        .valign(gtk::Align::Start)
        .margin_top(16)
        .margin_end(16)
        .build();
    buttons.append(&save);
    buttons.append(&close);
    let overlay = gtk::Overlay::builder().child(&picture).build();
    overlay.add_overlay(&buttons);
    let window = gtk::Window::builder().title("Picture").child(&overlay).decorated(false).build();
    window.add_css_class("video-window");
    window.set_transient_for(parent.as_ref());
    close.connect_clicked(clone!(
        #[weak]
        window,
        move |_| window.close()
    ));
    match on_save {
        Some(on_save) => drop(save.connect_clicked(move |_| on_save())),
        None => save.set_visible(false),
    }
    let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
    keys.connect_key_pressed(clone!(
        #[weak]
        window,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, _| {
            if key != gdk::Key::Escape {
                return glib::Propagation::Proceed;
            }
            window.close();
            glib::Propagation::Stop
        }
    ));
    window.add_controller(keys);
    let click = gtk::GestureClick::new();
    click.connect_released(clone!(
        #[weak]
        window,
        move |_, _, _, _| window.close()
    ));
    picture.add_controller(click);
    window.fullscreen();
    window.present();
    picture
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
