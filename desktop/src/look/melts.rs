//! What says something else from now on turns into that, rather than being it
//! from one frame to the next.

use std::cell::{Cell, RefCell};

use gtk::{glib, graphene::Rect, gsk, prelude::*, subclass::prelude::*};

/// How long that takes, in microseconds.
const TURNS: f64 = 160_000.0;
/// If it goes on changing meanwhile, it turns out of what there is to see of it
/// by then. After so many more there's nothing left to see of the first.
const LAYERS: usize = 5;
/// A row is that quickly in its new place, in microseconds, and what's in a
/// window back again when that gets narrow.
const PLACED: i64 = 50_000;

glib::wrapper! {
    /// One thing, and another one instead of it. What's the same in both stays
    /// as it is all the time.
    pub struct Melts(ObjectSubclass<imp::Melts>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Melts {
    pub fn new(child: &impl IsA<gtk::Widget>) -> Self {
        let melts: Self = glib::Object::new();
        child.as_ref().set_parent(&melts);
        melts
    }

    /// Something is about to change in it.
    pub fn turn(&self) {
        let imp = self.imp();
        if !imp.is_there() || !self.settings().is_gtk_enable_animations() {
            return;
        }
        // Not yet drawn since the last change: it still turns out of the same.
        let Some(looks) = imp.looks.take() else { return };
        imp.was.borrow_mut().push((looks, imp.now.replace(0.0) as f32));
        if imp.was.borrow().len() > LAYERS {
            imp.was.borrow_mut().remove(0);
        }
        self.set_out();
    }

    /// It comes instead of that one, which is still in its place, and turns out
    /// of that.
    pub fn instead_of(&self, before: &Melts) {
        before.turn();
        let (imp, before) = (self.imp(), before.imp());
        imp.was.replace(before.was.take());
        imp.now.set(0.0);
        if !imp.was.borrow().is_empty() {
            self.set_out();
        }
    }

    fn set_out(&self) {
        let imp = self.imp();
        imp.since.set(None);
        self.queue_draw();
        if imp.ticking.borrow().is_none() {
            let ticking = self.add_tick_callback(|melts, clock| melts.imp().tick(clock.frame_time()));
            imp.ticking.replace(Some(ticking));
        }
    }

    /// This is in it from now on.
    pub fn show(&self, child: &impl IsA<gtk::Widget>) {
        self.turn();
        while let Some(before) = self.first_child() {
            before.unparent();
        }
        child.as_ref().set_parent(self);
    }
}

/// Something is about to change in what it's in.
pub fn turn(widget: &impl IsA<gtk::Widget>) {
    if let Some(melts) = widget.ancestor(Melts::static_type()).and_downcast::<Melts>() {
        melts.turn();
    }
}

/// It's there from now on, or not any more, and what it's in turns into that.
pub fn shows(widget: &impl IsA<gtk::Widget>, shown: bool) {
    if widget.get_visible() != shown {
        turn(widget);
        widget.set_visible(shown);
    }
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Melts {
        /// What it was like, one after the other, and how much each covered
        /// those before it.
        pub was: RefCell<Vec<(gsk::RenderNode, f32)>>,
        /// What it's like now, once that has been drawn.
        pub looks: RefCell<Option<gsk::RenderNode>>,
        pub since: Cell<Option<i64>>,
        /// How much it is what it's like now.
        pub now: Cell<f64>,
        pub ticking: RefCell<Option<gtk::TickCallbackId>>,
        /// When it was taken out of what's shown.
        gone_since: Cell<Option<i64>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Melts {
        const NAME: &'static str = "TetherMelts";
        type Type = super::Melts;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_layout_manager_type::<gtk::BinLayout>();
            class.set_css_name("melts");
        }
    }

    impl ObjectImpl for Melts {
        fn dispose(&self) {
            if let Some(ticking) = self.ticking.take() {
                ticking.remove();
            }
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Melts {
        /// It wants as much room as what's in it.
        fn compute_expand(&self, hexpand: &mut bool, vexpand: &mut bool) {
            if let Some(child) = self.obj().first_child() {
                *hexpand = child.compute_expand(gtk::Orientation::Horizontal);
                *vexpand = child.compute_expand(gtk::Orientation::Vertical);
            }
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let drawn = gtk::Snapshot::new();
            self.parent_snapshot(&drawn);
            let looks = drawn.to_node();
            let was = self.was.borrow();
            let was = was.iter().fold(None, |under: Option<gsk::RenderNode>, (looks, over)| match under {
                Some(under) => Some(gsk::CrossFadeNode::new(under, looks, *over).upcast()),
                None => Some(looks.clone()),
            });
            if let Some(was) = &was {
                snapshot.push_cross_fade(self.now.get());
                // What gets lower covers it from below.
                let (wide, high) = (self.obj().width() as f32, self.obj().height() as f32);
                snapshot.push_clip(&Rect::new(-wide, 0.0, 3.0 * wide, high));
                snapshot.append_node(was);
                snapshot.pop();
                snapshot.pop();
            }
            if let Some(looks) = &looks {
                snapshot.append_node(looks);
            }
            if was.is_some() {
                snapshot.pop();
            }
            self.looks.replace(looks);
        }

        fn unmap(&self) {
            self.parent_unmap();
            self.gone_since.set(Some(glib::monotonic_time()));
        }

        fn map(&self) {
            // One that only changes its place still knows what it was like.
            if self.gone_since.take().is_some_and(|since| glib::monotonic_time() - since > PLACED) {
                self.looks.take();
                self.was.take();
            }
            self.parent_map();
        }
    }

    impl Melts {
        /// Whether it's shown, or will be again in a moment.
        pub fn is_there(&self) -> bool {
            let just_gone = |since| glib::monotonic_time() - since <= PLACED;
            self.obj().is_mapped() || self.gone_since.get().is_some_and(just_gone)
        }

        pub fn tick(&self, now: i64) -> glib::ControlFlow {
            let since = self.since.get().unwrap_or(now);
            self.since.set(Some(since));
            self.now.set((now - since) as f64 / TURNS);
            self.obj().queue_draw();
            if self.now.get() < 1.0 {
                return glib::ControlFlow::Continue;
            }
            self.was.take();
            self.now.set(0.0);
            self.ticking.take();
            glib::ControlFlow::Break
        }
    }
}
