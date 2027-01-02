//! What gets higher or lower smoothly, rather than from one frame to the next.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gtk::{glib, prelude::*, subclass::prelude::*};

/// How hard something is pulled to where it's going: most of the way takes a
/// seventh of a second. The phones do the same.
pub const PULL: f64 = 20.0;
/// A chat is pulled up more gently for something new, and with it what was
/// sent, as that's what one looks at. After half a second it's there.
pub const GENTLY: f64 = 12.57;
/// What's new on the screen may take that long to find out how high it is, in
/// microseconds. Nothing eases then.
const SETTLES: i64 = 250_000;
/// Room for words to find out in how high they are.
const ROOM: i32 = 400;
/// How long something new takes to come up, in microseconds.
const COMES: f64 = 250_000.0;

/// The rest of a way, gone as if a spring pulled at it that doesn't swing.
/// Whatever sets out in the same frame stays side by side.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Way {
    pub left: f64,
    speed: f64,
}

impl Way {
    /// It has just set out.
    pub fn new(left: f64) -> Self {
        Self { left, speed: 0.0 }
    }

    /// So much of it gets less in a second from now on, as when a finger lets
    /// go of what it moved.
    pub fn thrown(self, speed: f64) -> Self {
        Self { speed: -speed, ..self }
    }

    /// That much later, pulled that hard.
    pub fn go_on(&mut self, pull: f64, seconds: f64) {
        // A computer that's too busy to draw doesn't leave part of the way out.
        let seconds = seconds.clamp(0.0, 1.0 / 30.0);
        let (turn, fades) = (self.speed + pull * self.left, (-pull * seconds).exp());
        self.left = (self.left + turn * seconds) * fades;
        self.speed = (self.speed - pull * turn * seconds) * fades;
    }

    /// Nobody would see the rest of it.
    pub fn is_done(&self) -> bool {
        self.is_within(0.5)
    }

    /// The same where that's so near and not half a pixel.
    pub fn is_within(&self, near: f64) -> bool {
        self.left.abs() < near && self.speed.abs() < near * 30.0
    }
}

/// When something new began to come up, once it has.
pub type Since = Rc<Cell<Option<i64>>>;

/// How much there is to see of it that much later, in microseconds.
pub fn strong(gone: i64) -> f64 {
    let left = 1.0 - (gone as f64 / COMES).clamp(0.0, 1.0);
    1.0 - left * left
}

/// Something new comes up out of nothing. What's drawn instead of it meanwhile
/// goes on from there. (An animation of the style sheet would begin again each
/// time something else is put in beside it.)
pub fn come_up(widget: &impl IsA<gtk::Widget>, since: &Since) {
    let shows = strong(since.get().map_or(0, |since| glib::monotonic_time() - since));
    if shows == 1.0 || !widget.settings().is_gtk_enable_animations() {
        return;
    }
    widget.set_opacity(shows);
    let since = since.clone();
    widget.add_tick_callback(move |widget, clock| {
        let now = clock.frame_time();
        let began = since.get().unwrap_or(now);
        since.set(Some(began));
        let shows = strong(now - began);
        widget.set_opacity(shows);
        if shows < 1.0 { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
    });
}

glib::wrapper! {
    /// As high as what's in it, only that it gets there smoothly. That hangs
    /// at its top: what's new comes into view at the lower edge.
    pub struct Eased(ObjectSubclass<imp::Eased>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Eased {
    pub fn new(child: &impl IsA<gtk::Widget>) -> Self {
        let eased: Self = glib::Object::builder().property("overflow", gtk::Overflow::Hidden).build();
        child.as_ref().set_parent(&eased);
        eased.imp().child.replace(Some(child.as_ref().clone()));
        eased
    }

    /// Something else was there before, that high.
    pub fn instead_of(self, high: i32) -> Self {
        self.imp().goal.set(Some(f64::from(high)));
        self.imp().replaces.set(true);
        self
    }

    /// What's in it gets higher and lower smoothly by itself: that's taken over
    /// as it is. Only coming out and going is left to do.
    pub fn of_eased(self) -> Self {
        self.imp().inner.set(true);
        self
    }

    /// It's as high in any width: it may get wider as it comes out.
    pub fn of_one_line(self) -> Self {
        self.imp().line.set(true);
        self
    }

    /// Have it come out, or go.
    pub fn reveal(&self, shown: bool) {
        let imp = self.imp();
        if imp.hidden.replace(!shown) == shown {
            imp.turns.set(true);
            imp.fade();
            // What's in it can have the keyboard right away.
            if let Some(child) = imp.child.borrow().as_ref().filter(|_| shown) {
                child.set_child_visible(true);
            }
            self.queue_resize();
        }
    }

    /// It doesn't get lower as long as it waits: something else is to move
    /// along with it.
    pub fn wait(&self, waits: bool) {
        if self.imp().waits.replace(waits) != waits {
            self.imp().fade();
            self.queue_resize();
        }
    }

    /// From now on it goes along with something that's sent, or it doesn't.
    pub fn gently(&self, gently: bool) {
        self.imp().gently.set(gently);
    }

    /// There are words to write in. They only know how high they are once
    /// they've had the room for it: needs `settle`.
    pub fn of_words(self, view: &gtk::TextView) -> Self {
        self.imp().words.set(true);
        self.imp().writes.set(Some(view));
        // While something else moves GTK may paint before a text view has seen
        // that its words are others now. One that's to be drawn looks first.
        view.buffer().connect_changed(glib::clone!(
            #[weak]
            view,
            move |_| view.queue_draw()
        ));
        self
    }

    /// Right after a layout: if the words have just found out how high they
    /// are, or haven't noticed it, there's another one before anything is
    /// drawn.
    pub fn settle(&self) -> bool {
        let again = self.imp().roomy.take();
        if again {
            self.queue_resize();
        }
        self.imp().unscroll() || again
    }

    /// How much lower it's still going to get, seen from the last layout.
    pub fn sinks(&self) -> f64 {
        let imp = self.imp();
        match imp.goal.get() {
            Some(goal) if imp.moves() => f64::from(self.height()) - goal,
            _ => 0.0,
        }
    }
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Eased {
        pub child: RefCell<Option<gtk::Widget>>,
        pub hidden: Cell<bool>,
        pub waits: Cell<bool>,
        pub gently: Cell<bool>,
        /// What's in it eases by itself.
        pub inner: Cell<bool>,
        /// It's coming out or going.
        pub turns: Cell<bool>,
        /// How high it's going to be, once it has a place.
        pub goal: Cell<Option<f64>>,
        /// It begins as high as what it replaces.
        pub replaces: Cell<bool>,
        pub words: Cell<bool>,
        pub line: Cell<bool>,
        /// The words were given more room than there is.
        pub roomy: Cell<bool>,
        /// Where they're written.
        pub writes: glib::WeakRef<gtk::TextView>,
        /// They were made to look at their height once more.
        looks: Cell<bool>,
        way: Cell<Way>,
        wide: Cell<i32>,
        /// Until when changes are taken over at once.
        settled: Cell<i64>,
        /// It was given another height than it needs.
        again: Cell<bool>,
        last: Cell<i64>,
        ticking: RefCell<Option<gtk::TickCallbackId>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Eased {
        const NAME: &'static str = "TetherEased";
        type Type = super::Eased;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Eased {
        fn dispose(&self) {
            if let Some(ticking) = self.ticking.take() {
                ticking.remove();
            }
            if let Some(child) = self.child.take() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Eased {
        fn map(&self) {
            if !self.replaces.take() {
                self.settled.set(glib::monotonic_time() + SETTLES);
            }
            if self.way.take() != Way::default() {
                self.obj().queue_resize();
            }
            self.parent_map();
        }

        fn request_mode(&self) -> gtk::SizeRequestMode {
            self.child.borrow().as_ref().map_or(gtk::SizeRequestMode::ConstantSize, |child| child.request_mode())
        }

        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let child = self.child.borrow();
            let (least, likes, ..) =
                child.as_ref().map_or((0, 0, -1, -1), |child| child.measure(orientation, for_size));
            if orientation == gtk::Orientation::Horizontal {
                return (least, likes, -1, -1);
            }
            let likes = if self.hidden.get() { 0 } else { likes };
            let same = for_size < 0 || self.is_as_wide(for_size);
            let high = if same { self.next(likes).round() as i32 } else { likes };
            (least.min(high), high, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, _: i32) {
            let child = self.child.borrow();
            let Some(child) = child.as_ref() else { return };
            let (least, likes, ..) = child.measure(gtk::Orientation::Vertical, width);
            let goal = match self.high().filter(|_| self.words.get()) {
                Some(high) => high.round() as i32,
                None if self.hidden.get() => 0,
                None => likes,
            };
            // With another width it's as high as it has to be right away.
            let same = self.is_as_wide(width);
            self.wide.set(width);
            let high = if same { self.next(goal) } else { f64::from(goal) };
            let left = high - f64::from(goal);
            self.way.set(if left == 0.0 { Way::default() } else { Way { left, ..self.way.get() } });
            if left == 0.0 {
                self.turns.set(false);
            }
            self.goal.set(Some(f64::from(goal)));
            // Asking for another height only counts once this layout is over.
            self.again.set(!same && height != goal);
            if (self.moves() || self.again.get()) && self.ticking.borrow().is_none() {
                self.set_out();
            }
            // While it comes out it's there from the beginning, or what has the
            // keyboard in it would lose it again.
            let shown = height > 0 || !self.hidden.get();
            child.set_child_visible(shown);
            if shown {
                // All of it, also what isn't in view yet. Where a small window
                // has no room for that, it gets by with what there is.
                let cramped = f64::from(height) + 1.0 < high;
                let high = if left == 0.0 || cramped { height } else { likes };
                let roomy = self.words.take();
                self.roomy.set(roomy);
                child.allocate(width, high.max(least).max(if roomy { ROOM } else { 0 }), -1, None);
            }
        }
    }

    impl Eased {
        /// While GTK scrolls to the cursor, as it does for every new line, words
        /// don't take over a new height: they would stay a bit too far up, with
        /// room below them.
        pub fn unscroll(&self) -> bool {
            let Some(words) = self.writes.upgrade() else { return false };
            let Some(scrolled) = words.vadjustment() else { return false };
            if (scrolled.page_size() - f64::from(words.height())).abs() < 1.0 {
                // Those that don't fit still go where the cursor is.
                if self.looks.take() {
                    words.scroll_mark_onscreen(&words.buffer().get_insert());
                }
                return false;
            }
            if self.looks.replace(true) {
                return false;
            }
            // That ends the scrolling.
            scrolled.set_value(scrolled.value());
            words.queue_allocate();
            true
        }

        /// What closes fades as it goes: something may come over it.
        pub fn fade(&self) {
            let child = self.child.borrow();
            let Some(child) = child.as_ref() else { return };
            if self.hidden.get() && !self.waits.get() {
                child.add_css_class("closing");
            } else {
                child.remove_css_class("closing");
            }
        }

        fn high(&self) -> Option<f64> {
            self.goal.get().map(|goal| goal + self.way.get().left)
        }

        /// It has only just come up.
        fn is_new(&self) -> bool {
            self.obj().frame_clock().is_some_and(|clock| clock.frame_time() < self.settled.get())
        }

        fn is_as_wide(&self, width: i32) -> bool {
            self.line.get() || [0, width].contains(&self.wide.get())
        }

        /// How high it is in this layout, if what's in it likes to be that high.
        /// (Words that never had a place would say anything.)
        fn next(&self, likes: i32) -> f64 {
            let likes = f64::from(likes);
            let stays = |high| self.words.get() || self.waits.get() && high > likes || self.may_ease(high - likes);
            self.high().filter(|high| stays(*high)).unwrap_or(likes)
        }

        /// Whether it's on its way.
        pub fn moves(&self) -> bool {
            let left = self.way.get().left;
            left != 0.0 && !(self.waits.get() && left > 0.0)
        }

        fn may_ease(&self, far: f64) -> bool {
            let obj = self.obj();
            if self.inner.get() && !self.turns.get() {
                return false;
            }
            // Of anything that's much higher, all lines would only rush past.
            let near = self.turns.get() || obj.root().is_none_or(|root| far.abs() <= f64::from(root.height()) / 2.0);
            near && obj.is_mapped() && obj.settings().is_gtk_enable_animations() && !self.is_new()
        }

        fn set_out(&self) {
            let obj = self.obj();
            let Some(clock) = obj.frame_clock() else { return };
            self.last.set(clock.frame_time());
            let ticking = obj.add_tick_callback(|eased, clock| eased.imp().tick(clock.frame_time()));
            self.ticking.replace(Some(ticking));
        }

        fn tick(&self, now: i64) -> glib::ControlFlow {
            let seconds = (now - self.last.replace(now)) as f64 / 1e6;
            let (mut way, high) = (self.way.get(), self.high());
            if self.moves() {
                way.go_on(if self.gently.get() { GENTLY } else { PULL }, seconds);
                if way.is_done() {
                    way = Way::default();
                }
            } else {
                way.speed = 0.0;
            }
            self.way.set(way);
            if self.again.take() || self.high().map(f64::round) != high.map(f64::round) {
                self.obj().queue_resize();
            }
            if self.moves() {
                return glib::ControlFlow::Continue;
            }
            self.ticking.take();
            glib::ControlFlow::Break
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How far something has left after that long, drawn that often a second.
    fn after(mut way: Way, seconds: f64, rate: f64) -> f64 {
        for _ in 0..(seconds * rate).round() as u32 {
            way.go_on(PULL, 1.0 / rate);
        }
        way.left
    }

    #[test]
    fn a_way_takes_as_long_on_every_display() {
        let way = Way { left: 100.0, speed: 0.0 };
        let slow = after(way, 0.1, 60.0);
        assert!((slow - after(way, 0.1, 240.0)).abs() < 1e-6);
        assert!((30.0..50.0).contains(&slow), "{slow}");
        assert!(after(way, 0.4, 60.0) < 0.5);
    }

    #[test]
    fn it_never_goes_too_far() {
        for speed in [-1000.0, 0.0, 1000.0] {
            let mut way = Way { left: 100.0, speed };
            for _ in 0..600 {
                way.go_on(PULL, 1.0 / 144.0);
                assert!(way.left > -1e-9, "{way:?}");
            }
            assert!(way.is_done());
        }
    }

    #[test]
    fn what_sets_out_together_stays_together() {
        let (mut box_, mut list) = (Way { left: 75.0, speed: 0.0 }, Way { left: -25.0, speed: 0.0 });
        for _ in 0..20 {
            box_.go_on(PULL, 0.011);
            list.go_on(PULL, 0.011);
            assert!((box_.left / 75.0 - list.left / -25.0).abs() < 1e-9);
        }
    }

    #[test]
    fn a_long_wait_leaves_nothing_out() {
        let mut way = Way { left: 100.0, speed: 0.0 };
        way.go_on(PULL, 2.0);
        assert!(way.left > 80.0, "{way:?}");
        way.go_on(PULL, -1.0);
        assert!(way.left > 80.0, "{way:?}");
    }
}
