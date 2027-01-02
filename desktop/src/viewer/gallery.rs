//! What lies over the whole window while photos and videos are looked at: the
//! dark, and before it one beside the other. The first grows out of its place
//! in the window, and the last goes back into its own. The phones do the same.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gtk::{
    gdk, glib,
    graphene::{Point, Rect, Size},
    gsk,
    prelude::*,
    subclass::prelude::*,
};

use super::{
    photo::Photo,
    places::{Lies, Place},
};
use crate::{
    look::{self, Way},
    media::Video,
    zoom::px,
};

/// How hard it's pulled out of its place and back.
const COMES: f64 = 19.0;
const GOES: f64 = 21.0;
/// The same from one to the next.
const TURNS: f64 = 17.0;
/// Nothing one would see, of a whole way.
const NEAR: f64 = 0.001;
/// Between two of them.
const BESIDE: i32 = 24;
/// The first picture of the window takes longest, with everything in it new: it
/// sets out after that one, and no further at once than in the usual time of one.
const FIRST: f64 = 1.0 / 60.0;
/// Once it's back, its place shows through it in so many seconds: that may have
/// a button on it, or a picture that isn't as sharp.
const LANDS: f64 = 0.12;
/// What's under the dark is only drawn where there's any light at all.
const LIGHT: f64 = 0.998;
/// The names and buttons wait until the window's own are dark.
const OVER: f64 = 0.6;

/// One of them.
#[derive(Clone)]
pub enum Shown {
    Photo(Photo),
    Video(Rc<Video>),
}

impl Shown {
    pub fn widget(&self) -> &gtk::Widget {
        match self {
            Self::Photo(photo) => photo.upcast_ref(),
            Self::Video(video) => video.root.upcast_ref(),
        }
    }

    /// Whether there's anything to see of it so far.
    fn has_picture(&self) -> bool {
        match self {
            Self::Photo(photo) => photo.texture().is_some(),
            Self::Video(video) => video.picture().is_some(),
        }
    }

    /// Where all of the picture lies.
    fn area(&self) -> Option<Rect> {
        let area = match self {
            Self::Photo(photo) => photo.area(),
            Self::Video(video) => video.area(),
        };
        area.filter(|area| area.width() > 0.0 && area.height() > 0.0)
    }

    /// Other things move: nothing that takes long now.
    fn set_busy(&self, busy: bool) {
        if let Self::Photo(photo) = self {
            photo.set_busy(busy);
        }
    }

    /// How much there is to see of the buttons on it.
    fn fade(&self, shown: f64) {
        if let Self::Video(video) = self {
            video.fade(shown);
        }
    }
}

/// How what's shown large is drawn at the moment: that many times as large,
/// moved so far, and what shows of it.
struct Drawn {
    scale: f32,
    by: Point,
    cut: gsk::RoundedRect,
}

/// As large as it can be with all of it in there.
fn whole(wide: f32, room: &Rect) -> Rect {
    middle(wide, room, room.width().min(room.height() * wide))
}

/// As small as it can be and leave nothing of that empty.
fn filling(wide: f32, room: &Rect) -> Rect {
    middle(wide, room, room.width().max(room.height() * wide))
}

fn middle(wide: f32, room: &Rect, across: f32) -> Rect {
    let (middle, high) = (room.center(), across / wide);
    Rect::new(middle.x() - across / 2.0, middle.y() - high / 2.0, across, high)
}

fn between(from: &Rect, to: &Rect, part: f32) -> Rect {
    let mix = |from: f32, to: f32| from + (to - from) * part;
    Rect::new(
        mix(from.x(), to.x()),
        mix(from.y(), to.y()),
        mix(from.width(), to.width()),
        mix(from.height(), to.height()),
    )
}

/// Whether that one is still to be seen on the way from the `middle` to the one
/// `at` the end: whoever holds the key down goes past many.
fn passes(number: usize, at: usize, middle: f64) -> bool {
    let (number, at) = (number as f64, at as f64);
    number > middle.min(at) - 1.0 && number < middle.max(at) + 1.0
}

/// So far out of its place, on its way to where it `rests` when it's large.
fn drawn(lies: &Lies, rests: &Rect, out: f32) -> Drawn {
    let wide = rests.width() / rests.height();
    let from = if lies.fills { filling(wide, &lies.all) } else { whole(wide, &lies.all) };
    let now = between(&from, rests, out);
    let scale = now.width() / rests.width();
    let by = Point::new(now.x() - rests.x() * scale, now.y() - rests.y() * scale);
    let (all, seen) = (&lies.all, &lies.seen);
    let round = lies.corner * (1.0 - out);
    // Where its place goes on under an edge, it's cut off straight.
    let (left, top) = (seen.x() < all.x() + 1.0, seen.y() < all.y() + 1.0);
    let right = seen.x() + seen.width() > all.x() + all.width() - 1.0;
    let bottom = seen.y() + seen.height() > all.y() + all.height() - 1.0;
    let corner = |there: bool| if there { Size::new(round, round) } else { Size::zero() };
    let cut = gsk::RoundedRect::new(
        between(seen, rests, out),
        corner(left && top),
        corner(right && top),
        corner(right && bottom),
        corner(left && bottom),
    );
    Drawn { scale, by, cut }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Stands {
    /// It's only being put together.
    #[default]
    Waits,
    Comes,
    There,
    Goes,
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Gallery {
        /// The ones there are at the moment, by their number: the one that's
        /// looked at and those on their way out.
        pub pages: RefCell<Vec<(usize, Shown)>>,
        /// What's over them: it comes and goes with the dark.
        pub over: RefCell<Vec<gtk::Widget>>,
        pub at: Cell<usize>,
        /// How far that one still is from the middle, in pages.
        pub aside: Cell<Way>,
        pub(super) stands: Cell<Stands>,
        /// How far it is on its way out of its place, of 1, and what's left.
        pub out: Cell<f64>,
        pub way: Cell<Way>,
        pub place: RefCell<Option<Place>>,
        /// Where that was the last time it was there.
        pub lay: Cell<Option<Lies>>,
        /// How much of it is left to see, back in there.
        pub left: Cell<f64>,
        pub ticking: RefCell<Option<gtk::TickCallbackId>>,
        pub last: Cell<i64>,
        /// The next step is its first.
        pub sets_out: Cell<bool>,
        /// It's gone.
        pub gone: RefCell<Option<Box<dyn FnOnce()>>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Gallery {
        const NAME: &'static str = "TetherGallery";
        type Type = super::Gallery;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_css_name("gallery");
            class.set_accessible_role(gtk::AccessibleRole::Dialog);
        }
    }

    impl ObjectImpl for Gallery {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().update_property(&[gtk::accessible::Property::Modal(true)]);
        }

        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Gallery {
        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            for (_, page) in &*self.pages.borrow() {
                page.widget().allocate(width, height, -1, None);
            }
            for over in &*self.over.borrow() {
                over.allocate(width, height, -1, None);
            }
        }

        /// Whoever goes through it with the keyboard stays in it.
        fn focus(&self, direction: gtk::DirectionType) -> bool {
            let round = matches!(direction, gtk::DirectionType::TabForward | gtk::DirectionType::TabBackward);
            if !self.parent_focus(direction)
                && round
                && let Some(root) = self.obj().root()
            {
                root.set_focus(None::<&gtk::Widget>);
                self.parent_focus(direction);
            }
            true
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let (gallery, out) = (self.obj(), self.out.get());
            let all = Rect::new(0.0, 0.0, gallery.width() as f32, gallery.height() as f32);
            snapshot.append_color(&gdk::RGBA::BLACK.with_alpha(out as f32), &all);
            gallery.draw_pages(snapshot, &all);
            snapshot.push_opacity(((out - OVER) / (1.0 - OVER)).max(0.0));
            for over in &*self.over.borrow() {
                gallery.snapshot_child(over, snapshot);
            }
            snapshot.pop();
        }
    }
}

glib::wrapper! {
    pub struct Gallery(ObjectSubclass<imp::Gallery>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for Gallery {
    fn default() -> Self {
        glib::Object::builder()
            .property("overflow", gtk::Overflow::Hidden)
            .property("css-classes", ["viewer"].as_slice())
            .build()
    }
}

impl Gallery {
    /// Something over the photos, at the edge that it's aligned to.
    pub fn put_over(&self, widget: &impl IsA<gtk::Widget>) {
        let widget = widget.as_ref().clone();
        widget.set_parent(self);
        self.imp().over.borrow_mut().push(widget);
    }

    /// That's no longer over them.
    pub fn take_away(&self, widget: &impl IsA<gtk::Widget>) {
        let over = self.imp().over.borrow_mut().extract_if(.., |over| over == widget.as_ref()).next();
        if let Some(over) = over {
            over.unparent();
        }
    }

    /// Show this one from now on, the one with that number: what was shown
    /// before goes out to the side.
    pub fn show_page(&self, at: usize, page: Shown) {
        let imp = self.imp();
        let before = imp.at.replace(at);
        let glides = !imp.pages.borrow().is_empty() && self.is_mapped() && look::moves(self);
        let mut gone = Vec::new();
        {
            let mut pages = imp.pages.borrow_mut();
            // It may be on its way out, and now it comes back.
            let same = pages.iter().position(|(number, _)| *number == at);
            gone.extend(same.map(|same| pages.remove(same)));
            if !glides {
                gone.append(&mut pages);
            }
        }
        for (_, gone) in gone.iter().filter(|(_, gone)| gone.widget() != page.widget()) {
            gone.widget().unparent();
        }
        if page.widget().parent().is_none() {
            let first = imp.over.borrow().first().cloned();
            page.widget().insert_before(self, first.as_ref());
        }
        // The keyboard is on this one now, if it wasn't on a button.
        let on_button = imp.over.borrow().iter().any(|over| over.focus_child().is_some());
        if !on_button && !page.widget().grab_focus() {
            page.widget().child_focus(gtk::DirectionType::TabForward);
        }
        imp.pages.borrow_mut().push((at, page));
        let mut aside = if glides { imp.aside.get() } else { Way::default() };
        if glides {
            aside.left += at as f64 - before as f64;
        }
        imp.aside.set(aside);
        self.tell_busy();
        if glides {
            self.go_on();
        }
        self.queue_draw();
    }

    /// The one with that number, if it's still on its way out.
    pub fn still(&self, at: usize) -> Option<Shown> {
        self.imp().pages.borrow().iter().find(|(number, _)| *number == at).map(|(_, page)| page.clone())
    }

    /// The one that's looked at.
    pub fn page(&self) -> Option<Shown> {
        self.still(self.imp().at.get())
    }

    /// Whether it's there, and nobody has closed it yet.
    pub fn is_open(&self) -> bool {
        self.imp().stands.get() != Stands::Goes
    }

    /// It's as large as it gets.
    pub fn has_arrived(&self) -> bool {
        self.imp().stands.get() == Stands::There
    }

    /// Come up out of that place, or without one out of the dark.
    pub fn arrive(&self, place: Option<Place>) {
        let imp = self.imp();
        if !look::moves(self) {
            imp.out.set(1.0);
            imp.stands.set(Stands::There);
            return self.queue_draw();
        }
        // What isn't there yet can't come from anywhere.
        imp.place.replace(place.filter(|_| self.page().is_some_and(|page| page.has_picture())));
        imp.stands.set(Stands::Comes);
        imp.way.set(Way::new(1.0));
        self.tell_busy();
        self.go_on();
    }

    /// Back into that place, or into nothing. `gone` comes when it's there.
    pub fn leave(&self, place: Option<Place>, gone: impl FnOnce() + 'static) {
        let imp = self.imp();
        if imp.stands.replace(Stands::Goes) == Stands::Goes {
            return;
        }
        // What's under it can be used again right away.
        self.set_can_target(false);
        imp.gone.replace(Some(Box::new(gone)));
        if !self.is_mapped() || !look::moves(self) {
            return self.end();
        }
        let before = imp.place.replace(place.filter(|_| self.page().is_some_and(|page| page.has_picture())));
        if let Some(before) = before {
            before.show(true);
        }
        imp.lay.take();
        let mut way = imp.way.get();
        way.left = -imp.out.get();
        imp.way.set(way);
        self.tell_busy();
        self.go_on();
    }

    fn end(&self) {
        let imp = self.imp();
        if let Some(place) = imp.place.take() {
            place.show(true);
        }
        if let Some(gone) = imp.gone.take() {
            gone();
        }
    }

    fn tell_busy(&self) {
        let imp = self.imp();
        let busy = !self.has_arrived() || imp.aside.get() != Way::default();
        for (number, page) in &*imp.pages.borrow() {
            page.set_busy(busy || *number != imp.at.get());
        }
    }

    fn go_on(&self) {
        let imp = self.imp();
        if imp.ticking.borrow().is_some() {
            return;
        }
        imp.last.set(0);
        let ticking = self.add_tick_callback(|gallery, clock| gallery.tick(clock.frame_time()));
        imp.ticking.replace(Some(ticking));
    }

    fn tick(&self, now: i64) -> glib::ControlFlow {
        let imp = self.imp();
        let last = imp.last.replace(now);
        let passed = if last == 0 { 0.0 } else { (now - last) as f64 / 1e6 };
        let lands = imp.stands.get() == Stands::Goes && imp.out.get() == 0.0;
        self.look_at_place(lands);
        if lands {
            return self.land(passed);
        }
        let turns = self.turn(passed);
        let flies = self.fly(if imp.sets_out.replace(last == 0) { passed.min(FIRST) } else { passed });
        self.queue_draw();
        if turns || flies {
            return glib::ControlFlow::Continue;
        }
        if imp.stands.get() == Stands::Goes {
            imp.left.set(if imp.place.borrow().is_some() { 1.0 } else { 0.0 });
            return glib::ControlFlow::Continue;
        }
        imp.ticking.take();
        self.tell_busy();
        glib::ControlFlow::Break
    }

    fn land(&self, passed: f64) -> glib::ControlFlow {
        let imp = self.imp();
        imp.left.set(imp.left.get() - passed.min(FIRST * 2.0) / LANDS);
        self.queue_draw();
        if imp.left.get() > 0.0 {
            return glib::ControlFlow::Continue;
        }
        imp.ticking.take();
        self.end();
        glib::ControlFlow::Break
    }

    /// Where it goes may move, too. It's empty until it's there.
    fn look_at_place(&self, is_there: bool) {
        let imp = self.imp();
        if let Some(place) = imp.place.borrow().as_ref().filter(|place| place.is_there())
            && let Some(lies) = place.lies(self)
        {
            imp.lay.set(Some(lies));
            place.show(is_there);
        }
    }

    /// From one to the next. Whether that isn't done yet.
    fn turn(&self, passed: f64) -> bool {
        let imp = self.imp();
        let mut aside = imp.aside.get();
        if aside == Way::default() {
            return false;
        }
        aside.go_on(TURNS, passed);
        let there = aside.is_within(0.0005);
        imp.aside.set(if there { Way::default() } else { aside });
        let at = imp.at.get();
        let middle = at as f64 - aside.left;
        let gone: Vec<_> = {
            let mut pages = imp.pages.borrow_mut();
            pages.extract_if(.., |(number, _)| *number != at && (there || !passes(*number, at, middle))).collect()
        };
        for (_, page) in gone {
            page.widget().unparent();
        }
        !there
    }

    /// Out of its place, or back. Whether that isn't done yet.
    fn fly(&self, passed: f64) -> bool {
        let imp = self.imp();
        let (goal, pull) = match imp.stands.get() {
            Stands::Comes => (1.0, COMES),
            Stands::Goes => (0.0, GOES),
            Stands::Waits | Stands::There => return false,
        };
        let mut way = imp.way.get();
        way.go_on(pull, passed);
        let there = way.is_within(NEAR);
        imp.way.set(if there { Way::default() } else { way });
        let most = if goal == 1.0 { 1.0 } else { LIGHT };
        let out = if there { goal } else { (goal - way.left).clamp(0.0, most) };
        imp.out.set(out);
        if let Some(page) = self.page() {
            page.fade((out * 3.0 - 2.0).max(0.0));
        }
        if there && goal == 1.0 {
            imp.stands.set(Stands::There);
            // Nobody sees it under there any more.
            if let Some(place) = imp.place.take() {
                place.show(true);
            }
        }
        !there
    }

    fn draw_pages(&self, snapshot: &gtk::Snapshot, all: &Rect) {
        let imp = self.imp();
        let (out, at) = (imp.out.get(), imp.at.get());
        let (aside, stride) = (imp.aside.get().left, f64::from(self.width() + px(BESIDE)));
        for (number, page) in &*imp.pages.borrow() {
            let by = ((*number as f64 - at as f64 + aside) * stride) as f32;
            if f64::from(by.abs()) >= stride {
                continue;
            }
            if *number == at && out < 1.0 && self.draw_flight(snapshot, page, by, out as f32) {
                continue;
            }
            snapshot.save();
            snapshot.translate(&Point::new(by, 0.0));
            // One that was zoomed into is larger than that.
            snapshot.push_clip(all);
            snapshot.push_opacity(out);
            self.snapshot_child(page.widget(), snapshot);
            snapshot.pop();
            snapshot.pop();
            snapshot.restore();
        }
    }

    /// On its way. Whether it has a place that it comes from or goes to.
    fn draw_flight(&self, snapshot: &gtk::Snapshot, page: &Shown, by: f32, out: f32) -> bool {
        let imp = self.imp();
        let lies = imp.lay.get().filter(|_| imp.place.borrow().is_some());
        let (Some(lies), Some(rests)) = (lies, page.area()) else { return false };
        let drawn = drawn(&lies, &rests.offset_r(by, 0.0), out);
        let lands = imp.stands.get() == Stands::Goes && out == 0.0;
        snapshot.push_opacity(if lands { imp.left.get().max(0.0) } else { 1.0 });
        snapshot.push_rounded_clip(&drawn.cut);
        snapshot.save();
        snapshot.translate(&drawn.by);
        snapshot.scale(drawn.scale, drawn.scale);
        snapshot.translate(&Point::new(by, 0.0));
        self.snapshot_child(page.widget(), snapshot);
        snapshot.restore();
        snapshot.pop();
        snapshot.pop();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room() -> Rect {
        Rect::new(0.0, 0.0, 1000.0, 700.0)
    }

    fn lies(all: Rect, seen: Rect, fills: bool) -> Lies {
        Lies { all, seen, corner: 12.0, fills }
    }

    fn near(one: &Rect, other: &Rect) -> bool {
        let sides = |rect: &Rect| [rect.x(), rect.y(), rect.width(), rect.height()];
        sides(one).iter().zip(sides(other)).all(|(one, other)| (one - other).abs() < 0.01)
    }

    /// Where the whole picture is, drawn like that.
    fn picture(drawn: &Drawn, rests: &Rect) -> Rect {
        Rect::new(
            rests.x() * drawn.scale + drawn.by.x(),
            rests.y() * drawn.scale + drawn.by.y(),
            rests.width() * drawn.scale,
            rests.height() * drawn.scale,
        )
    }

    #[test]
    fn it_sets_out_from_its_place_and_ends_where_it_rests() {
        let (rests, all) = (whole(1.5, &room()), Rect::new(300.0, 200.0, 300.0, 200.0));
        let first = drawn(&lies(all, all, false), &rests, 0.0);
        assert!(near(&picture(&first, &rests), &all));
        assert!(near(first.cut.bounds(), &all));
        assert_eq!(first.cut.corner()[0], Size::new(12.0, 12.0));
        let last = drawn(&lies(all, all, false), &rests, 1.0);
        assert_eq!(last.scale, 1.0);
        assert!(near(&picture(&last, &rests), &rests));
        assert_eq!(last.cut.corner()[0], Size::zero());
    }

    #[test]
    fn a_square_shows_only_the_middle_of_it() {
        let (rests, all) = (whole(1.5, &room()), Rect::new(100.0, 100.0, 90.0, 90.0));
        let first = drawn(&lies(all, all, true), &rests, 0.0);
        assert!(near(&picture(&first, &rests), &Rect::new(77.5, 100.0, 135.0, 90.0)));
        assert!(near(first.cut.bounds(), &all));
    }

    #[test]
    fn what_is_under_an_edge_is_cut_off_straight() {
        let all = Rect::new(300.0, 20.0, 300.0, 200.0);
        let seen = Rect::new(300.0, 64.0, 300.0, 156.0);
        let first = drawn(&lies(all, seen, false), &whole(1.5, &room()), 0.0);
        assert!(near(first.cut.bounds(), &seen));
        let round = Size::new(12.0, 12.0);
        assert_eq!(*first.cut.corner(), [Size::zero(), Size::zero(), round, round]);
    }

    #[test]
    fn the_ones_it_goes_past_stay_until_then() {
        let there = |at, middle| (0..10).filter(|number| passes(*number, at, middle)).collect::<Vec<_>>();
        assert_eq!(there(7, 4.2), [4, 5, 6, 7]);
        assert_eq!(there(7, 6.0), [6, 7]);
        assert_eq!(there(2, 4.8), [2, 3, 4, 5]);
        assert_eq!(there(3, 3.1), [3, 4]);
    }

    #[test]
    fn a_tall_one_is_whole_in_the_middle() {
        assert!(near(&whole(0.5, &room()), &Rect::new(325.0, 0.0, 350.0, 700.0)));
        assert!(near(&filling(0.5, &room()), &Rect::new(0.0, -650.0, 1000.0, 2000.0)));
    }
}
