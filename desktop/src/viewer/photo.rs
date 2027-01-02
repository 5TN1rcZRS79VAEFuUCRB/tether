//! A picture that can be looked at closer.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gtk::{
    gdk,
    glib::{self, clone},
    graphene,
    prelude::*,
    subclass::prelude::*,
};

use crate::look::{self, Way};

/// Closer than this it doesn't get.
const CLOSEST: f64 = 12.0;
/// A click gets that close.
const CLOSER: f64 = 2.5;
/// How hard it's pulled to how close it should be.
const ZOOMS: f64 = 24.0;
/// How soon it lies still after somebody let go of it while it moved.
const SLOWS: f64 = 7.0;
/// How long one takes to come up out of the dark, or a sharper one over the one
/// before, in microseconds.
const COMES: f64 = 160_000.0;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Photo {
        pub texture: RefCell<Option<gdk::Texture>>,
        /// It comes up: over what was there before, if anything was, and since
        /// when.
        pub comes: Cell<bool>,
        pub before: RefCell<Option<gdk::Texture>>,
        pub since: Cell<Option<i64>>,
        /// A sharper one, which is for when nothing moves any more.
        pub sharper: RefCell<Option<gdk::Texture>>,
        pub busy: Cell<bool>,
        /// Its size, also while only a small version of it is here.
        pub natural: Cell<Option<(f64, f64)>>,
        /// 1 shows it whole.
        pub zoom: Cell<f64>,
        /// How close it's on its way to, and how much is left of that (as the
        /// logarithm: getting twice as close is always as far). It keeps what's
        /// there where it is.
        pub wanted: Cell<f64>,
        pub way: Cell<Way>,
        pub about: Cell<Option<(f64, f64)>>,
        /// Its middle, from the middle of the screen.
        pub off: Cell<(f64, f64)>,
        /// How fast that moves, in pixels a second.
        pub thrown: Cell<(f64, f64)>,
        pub background: RefCell<Option<Box<dyn Fn()>>>,
        /// The pointer isn't to be seen on it.
        pub hides: Cell<bool>,
        pub ticking: Cell<bool>,
        pub last: Cell<i64>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Photo {
        const NAME: &'static str = "TetherPhoto";
        type Type = super::Photo;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_accessible_role(gtk::AccessibleRole::Img);
        }
    }

    impl ObjectImpl for Photo {
        fn constructed(&self) {
            self.parent_constructed();
            self.zoom.set(1.0);
            self.wanted.set(1.0);
            self.obj().add_controls();
        }
    }

    impl WidgetImpl for Photo {
        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            self.parent_size_allocate(width, height, baseline);
            self.obj().keep_inside();
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let (texture, before) = (self.texture.borrow(), self.before.borrow());
            let (Some(texture), Some(area)) = (texture.as_ref(), self.obj().area()) else { return };
            // Not `append_scaled_texture`: that one draws it as if the
            // screen were at 100 %, and makes that larger.
            if !self.comes.get() {
                return snapshot.append_texture(texture, &area);
            }
            if let Some(before) = before.as_ref() {
                snapshot.append_texture(before, &area);
            }
            snapshot.push_opacity(self.obj().there());
            snapshot.append_texture(texture, &area);
            snapshot.pop();
        }
    }
}

glib::wrapper! {
    pub struct Photo(ObjectSubclass<imp::Photo>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for Photo {
    fn default() -> Self {
        glib::Object::builder().property("focusable", true).build()
    }
}

/// How big a picture is when it's shown whole: as large as there's room
/// for, but a tiny one no more than twice its size.
fn fitted(natural: (f64, f64), room: (f64, f64)) -> (f64, f64) {
    let scale = (room.0 / natural.0).min(room.1 / natural.1).min(2.0);
    (natural.0 * scale, natural.1 * scale)
}

/// Where the picture's middle may be along one side: never so far that
/// there's room beside it, unless it's smaller than the screen.
fn inside(off: f64, size: f64, room: f64) -> f64 {
    let most = ((size - room) / 2.0).max(0.0);
    off.clamp(-most, most)
}

impl Photo {
    pub fn set_natural(&self, size: Option<(f64, f64)>) {
        self.imp().natural.set(size);
    }

    /// This is what it shows from now on.
    pub fn set_texture(&self, texture: Option<gdk::Texture>) {
        let imp = self.imp();
        if imp.natural.get().is_none()
            && let Some(texture) = &texture
        {
            self.set_natural(Some((f64::from(texture.width()), f64::from(texture.height()))));
        }
        imp.comes.set(false);
        imp.before.take();
        imp.texture.replace(texture);
        self.queue_draw();
    }

    /// The same, only that it comes up out of what was there.
    fn come_up(&self, texture: gdk::Texture) {
        let imp = self.imp();
        let before = imp.texture.borrow().clone();
        self.set_texture(Some(texture));
        if self.is_mapped() && look::moves(self) {
            imp.comes.set(true);
            imp.before.replace(before);
            imp.since.set(None);
            self.go_on();
        }
    }

    /// The first there is to see of it.
    pub fn begin(&self, texture: gdk::Texture) {
        if self.texture().is_none() {
            self.come_up(texture);
        }
    }

    /// The same picture, only sharper: it comes up over the other once nothing
    /// moves. Until it's on the graphics card, nothing would.
    pub fn sharpen(&self, texture: gdk::Texture) {
        self.imp().sharper.replace(Some(texture));
        self.set_busy(self.imp().busy.get());
    }

    /// Something else has to be smooth meanwhile.
    pub fn set_busy(&self, busy: bool) {
        let imp = self.imp();
        imp.busy.set(busy);
        if busy {
            return;
        }
        if let Some(texture) = imp.sharper.take() {
            self.come_up(texture);
        }
    }

    pub fn texture(&self) -> Option<gdk::Texture> {
        let imp = self.imp();
        imp.sharper.borrow().clone().or_else(|| imp.texture.borrow().clone())
    }

    /// How much there is to see of one that comes up.
    fn there(&self) -> f64 {
        let imp = self.imp();
        let gone = imp.since.get().map_or(0.0, |since| (imp.last.get() - since) as f64 / COMES);
        gone.clamp(0.0, 1.0)
    }

    pub fn connect_background(&self, clicked: impl Fn() + 'static) {
        self.imp().background.replace(Some(Box::new(clicked)));
    }

    pub fn is_closer(&self) -> bool {
        self.imp().wanted.get() > 1.001
    }

    fn room(&self) -> (f64, f64) {
        (f64::from(self.width()), f64::from(self.height()))
    }

    /// Its size on the screen.
    fn size(&self) -> Option<(f64, f64)> {
        let natural = self.imp().natural.get().filter(|(width, height)| *width > 0.0 && *height > 0.0)?;
        let (width, height) = fitted(natural, self.room());
        let zoom = self.imp().zoom.get();
        Some((width * zoom, height * zoom))
    }

    /// Where all of it lies.
    pub fn area(&self) -> Option<graphene::Rect> {
        let (width, height) = self.size()?;
        let (room, off) = (self.room(), self.imp().off.get());
        Some(graphene::Rect::new(
            ((room.0 - width) / 2.0 + off.0) as f32,
            ((room.1 - height) / 2.0 + off.1) as f32,
            width as f32,
            height as f32,
        ))
    }

    fn keep_inside(&self) {
        let Some(size) = self.size() else { return };
        let (room, off) = (self.room(), self.imp().off.get());
        self.imp().off.set((inside(off.0, size.0, room.0), inside(off.1, size.1, room.1)));
    }

    /// That close, keeping what's at `at` where it is (the middle otherwise).
    fn set_zoom(&self, zoom: f64, at: Option<(f64, f64)>) {
        let before = self.imp().zoom.get();
        let zoom = zoom.clamp(1.0, CLOSEST);
        let room = self.room();
        let (x, y) = at.unwrap_or((room.0 / 2.0, room.1 / 2.0));
        let (x, y) = (x - room.0 / 2.0, y - room.1 / 2.0);
        let off = self.imp().off.get();
        let by = zoom / before;
        self.imp().zoom.set(zoom);
        self.imp().off.set((x - (x - off.0) * by, y - (y - off.1) * by));
        self.keep_inside();
        self.queue_draw();
    }

    /// At once, as fingers do it.
    fn zoom_to(&self, zoom: f64, at: Option<(f64, f64)>) {
        self.imp().way.take();
        self.imp().wanted.set(zoom.clamp(1.0, CLOSEST));
        self.set_zoom(zoom, at);
        self.point();
    }

    pub fn zoom_by(&self, by: f64, at: Option<(f64, f64)>) {
        self.glide_to(self.imp().wanted.get() * by, at);
    }

    /// Smoothly, also if it's on its way already.
    fn glide_to(&self, zoom: f64, at: Option<(f64, f64)>) {
        let zoom = zoom.clamp(1.0, CLOSEST);
        if !look::moves(self) {
            return self.zoom_to(zoom, at);
        }
        let imp = self.imp();
        let before = imp.wanted.replace(zoom);
        let mut way = imp.way.get();
        way.left += (zoom / before).ln();
        imp.way.set(way);
        imp.about.set(at);
        imp.thrown.take();
        self.point();
        self.go_on();
    }

    /// What the pointer looks like says what a click does.
    fn point(&self) {
        let looks = if self.is_closer() { "grab" } else { "zoom-in" };
        self.set_cursor_from_name(Some(if self.imp().hides.get() { "none" } else { looks }));
    }

    pub fn hide_pointer(&self, hidden: bool) {
        if self.imp().hides.replace(hidden) != hidden {
            self.point();
        }
    }

    fn go_on(&self) {
        let imp = self.imp();
        if imp.ticking.replace(true) {
            return;
        }
        imp.last.set(0);
        self.add_tick_callback(|photo, clock| {
            let on = photo.tick(clock.frame_time());
            if !on {
                photo.imp().ticking.set(false);
            }
            if on { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
        });
    }

    fn tick(&self, now: i64) -> bool {
        let imp = self.imp();
        let last = imp.last.replace(now);
        let passed = if last == 0 { 0.0 } else { (now - last) as f64 / 1e6 };
        let mut way = imp.way.get();
        let zooms = way != Way::default();
        if zooms {
            way.go_on(ZOOMS, passed);
            if way.is_within(0.0005) {
                way = Way::default();
            }
            imp.way.set(way);
            self.set_zoom(imp.wanted.get() * (-way.left).exp(), imp.about.get());
        }
        let (x, y) = imp.thrown.get();
        let slides = x != 0.0 || y != 0.0;
        if slides {
            let (off, passed) = (imp.off.get(), passed.min(1.0 / 30.0));
            let wanted = (off.0 + x * passed, off.1 + y * passed);
            imp.off.set(wanted);
            self.keep_inside();
            let at = imp.off.get();
            // At the edge it stops.
            let left = |speed: f64, wanted: f64, at: f64| {
                let left = speed * (-SLOWS * passed).exp();
                if (wanted - at).abs() > 0.01 || left.abs() < 8.0 { 0.0 } else { left }
            };
            imp.thrown.set((left(x, wanted.0, at.0), left(y, wanted.1, at.1)));
            self.queue_draw();
        }
        let comes = imp.comes.get();
        if comes {
            // The first time it's drawn takes longest.
            if imp.since.get().is_none() {
                imp.since.set(Some(now));
            }
            if self.there() >= 1.0 {
                imp.comes.set(false);
                imp.before.take();
            }
            self.queue_draw();
        }
        zooms || slides || comes
    }

    fn add_controls(&self) {
        self.set_cursor_from_name(Some("zoom-in"));
        let pointer: Rc<Cell<Option<(f64, f64)>>> = Rc::default();
        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion(clone!(
            #[strong]
            pointer,
            move |_, x, y| pointer.set(Some((x, y)))
        ));
        self.add_controller(motion);
        let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        wheel.connect_scroll(clone!(
            #[weak(rename_to = photo)]
            self,
            #[strong]
            pointer,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |wheel, _, down| {
                // A touchpad's are many and small: that's smooth by itself.
                if wheel.unit() == gdk::ScrollUnit::Wheel {
                    photo.zoom_by((-down * 0.2).exp(), pointer.get());
                } else {
                    photo.zoom_to(photo.imp().zoom.get() * (-down * 0.01).exp(), pointer.get());
                }
                glib::Propagation::Stop
            }
        ));
        self.add_controller(wheel);

        let from = Rc::new(Cell::new((0.0, 0.0)));
        let drag = gtk::GestureDrag::new();
        drag.connect_drag_begin(clone!(
            #[weak(rename_to = photo)]
            self,
            #[strong]
            from,
            move |_, _, _| {
                photo.imp().thrown.take();
                from.set(photo.imp().off.get());
            }
        ));
        drag.connect_drag_update(clone!(
            #[weak(rename_to = photo)]
            self,
            #[strong]
            from,
            move |_, across, down| {
                if photo.is_closer() {
                    let from = from.get();
                    photo.imp().off.set((from.0 + across, from.1 + down));
                    photo.keep_inside();
                    photo.set_cursor_from_name(Some("grabbing"));
                    photo.queue_draw();
                }
            }
        ));
        drag.connect_drag_end(clone!(
            #[weak(rename_to = photo)]
            self,
            move |drag, across, down| {
                photo.point();
                // It was a click: closer there, or whole again; beside the
                // picture it closes. While it only comes, it's the second one
                // of somebody who opens things with two.
                if photo.imp().busy.get() || photo.drag_check_threshold(0, 0, across as i32, down as i32) {
                    return;
                }
                let Some((x, y)) = drag.start_point() else { return };
                let on_it =
                    photo.area().is_some_and(|area| area.contains_point(&graphene::Point::new(x as f32, y as f32)));
                if on_it {
                    photo.glide_to(if photo.is_closer() { 1.0 } else { CLOSER }, Some((x, y)));
                } else if let Some(clicked) = photo.imp().background.borrow().as_ref() {
                    clicked();
                }
            }
        ));
        self.add_controller(drag.clone());
        // Let go of while it moves, it goes on and gets slower.
        let throw = gtk::GestureSwipe::new();
        throw.connect_swipe(clone!(
            #[weak(rename_to = photo)]
            self,
            move |_, across, down| {
                if photo.is_closer() && across.hypot(down) > 60.0 && look::moves(&photo) {
                    photo.imp().thrown.set((across, down));
                    photo.go_on();
                }
            }
        ));
        self.add_controller(throw.clone());
        throw.group_with(&drag);

        let start = Rc::new(Cell::new(1.0));
        let pinch = gtk::GestureZoom::new();
        pinch.connect_begin(clone!(
            #[weak(rename_to = photo)]
            self,
            #[weak]
            drag,
            #[strong]
            start,
            move |_, _| {
                start.set(photo.imp().zoom.get());
                drag.set_state(gtk::EventSequenceState::Denied);
            }
        ));
        pinch.connect_scale_changed(clone!(
            #[weak(rename_to = photo)]
            self,
            move |pinch, by| photo.zoom_to(start.get() * by, pinch.bounding_box_center())
        ));
        self.add_controller(pinch);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_fit_and_stay_on_the_screen() {
        assert_eq!(fitted((4000.0, 3000.0), (2000.0, 1000.0)), (4000.0 / 3.0, 1000.0));
        assert_eq!(fitted((100.0, 100.0), (2000.0, 1000.0)), (200.0, 200.0));
        assert_eq!(inside(50.0, 800.0, 1000.0), 0.0, "no moving what's all there");
        assert_eq!(inside(500.0, 1400.0, 1000.0), 200.0);
        assert_eq!(inside(-500.0, 1400.0, 1000.0), -200.0);
    }
}
