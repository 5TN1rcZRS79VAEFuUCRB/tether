//! What says something else from now on turns into that, rather than being it
//! from one frame to the next.

use std::cell::{Cell, RefCell};

use gtk::{glib, gsk, prelude::*, subclass::prelude::*};

use super::looks_of;

/// How long that takes, in microseconds.
const TURNS: f64 = 160_000.0;
/// If it goes on changing meanwhile, it turns out of what there is to see of it
/// by then. That's only put into each other so often.
const DEEP: u32 = 4;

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
        if !self.is_mapped() || !self.settings().is_gtk_enable_animations() {
            return;
        }
        let deep = if imp.was.borrow().is_some() { imp.deep.get() + 1 } else { 0 };
        imp.deep.set(if deep > DEEP { 0 } else { deep });
        let was = if deep > DEEP { self.first_child().and_then(|child| looks_of(&child)) } else { looks_of(self) };
        imp.was.replace(was);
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

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Melts {
        /// What it was like.
        pub was: RefCell<Option<gsk::RenderNode>>,
        pub deep: Cell<u32>,
        pub since: Cell<Option<i64>>,
        /// How much it is what it's like now.
        now: Cell<f64>,
        pub ticking: RefCell<Option<gtk::TickCallbackId>>,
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
            let was = self.was.borrow();
            let Some(was) = &*was else { return self.parent_snapshot(snapshot) };
            snapshot.push_cross_fade(if self.since.get().is_some() { self.now.get() } else { 0.0 });
            snapshot.append_node(was);
            snapshot.pop();
            self.parent_snapshot(snapshot);
            snapshot.pop();
        }
    }

    impl Melts {
        pub fn tick(&self, now: i64) -> glib::ControlFlow {
            let since = self.since.get().unwrap_or(now);
            self.since.set(Some(since));
            self.now.set((now - since) as f64 / TURNS);
            self.obj().queue_draw();
            if self.now.get() < 1.0 {
                return glib::ControlFlow::Continue;
            }
            self.was.take();
            self.deep.set(0);
            self.ticking.take();
            glib::ControlFlow::Break
        }
    }
}
