//! What's beside the list: one page after the other. The new one comes up out
//! of the one before, and whoever was clicked on there flies to where they are
//! on this one.

use gtk::{gdk, glib, graphene, gsk, prelude::*, subclass::prelude::*};

use super::{
    Hue, Ring, Shade,
    colour::between,
    line::mix,
    moves,
    ring::{self, GAP, THICK},
    rope::Leaving,
};
use crate::zoom::px;

/// How long the page before takes to go, and somebody to get there, in
/// milliseconds.
const FADES: f64 = 140.0;
const FLIES: f64 = 380.0;

/// How a page comes.
pub enum Turn {
    AtOnce,
    Fades,
    Flies(Flight),
}

/// Somebody's way from one page to the next.
pub struct Flight {
    pub from: Leaving,
    /// Their picture on the new page.
    pub to: Ring,
    /// What's on it.
    pub picture: gdk::Texture,
    pub hue: Hue,
    /// They're there.
    pub arrived: Box<dyn Fn()>,
}

glib::wrapper! {
    pub struct Pages(ObjectSubclass<imp::Pages>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for Pages {
    fn default() -> Self {
        glib::Object::builder()
            .property("vexpand", true)
            .property("overflow", gtk::Overflow::Hidden)
            .property("css-classes", ["pane"].as_slice())
            .build()
    }
}

impl Pages {
    pub fn show_page(&self, page: &impl IsA<gtk::Widget>, how: Turn) {
        let imp = self.imp();
        let page = page.as_ref();
        self.arrive();
        if imp.page.borrow().as_ref() == Some(page) {
            return;
        }
        let turns = !matches!(how, Turn::AtOnce) && self.is_mapped() && moves(self);
        let looked = imp.drawn.take();
        if let Some(before) = imp.page.take() {
            before.unparent();
        }
        page.insert_after(self, None::<&gtk::Widget>);
        imp.page.replace(Some(page.clone()));
        if !turns {
            return;
        }
        imp.before.replace(looked);
        if let Turn::Flies(flight) = how {
            flight.to.set_opacity(0.0);
            imp.flight.replace(Some(flight));
        }
        imp.gone.set(0.0);
        imp.frames.set(0);
        let ticking = self.add_tick_callback(|pages, clock| pages.tick(clock.frame_time()));
        imp.ticking.replace(Some(ticking));
    }

    fn tick(&self, now: i64) -> glib::ControlFlow {
        let imp = self.imp();
        let frames = imp.frames.replace(imp.frames.get() + 1);
        let last = imp.last.replace(now);
        if frames > 0 {
            // The first pictures of a page take longer than the others. That
            // much of the way isn't left out.
            let most = if frames < 4 { 9.0 } else { 40.0 };
            imp.gone.set(imp.gone.get() + ((now - last) as f64 / 1_000.0).min(most));
        }
        if imp.gone.get() > FADES {
            imp.before.take();
        }
        let until = if imp.flight.borrow().is_some() { FLIES } else { FADES };
        if imp.gone.get() < until {
            self.queue_draw();
            return glib::ControlFlow::Continue;
        }
        imp.ticking.take();
        let arrived = self.land();
        if let Some(flight) = arrived {
            (flight.arrived)();
        }
        glib::ControlFlow::Break
    }

    /// Everything is where it belongs.
    fn arrive(&self) {
        if let Some(ticking) = self.imp().ticking.take() {
            ticking.remove();
        }
        self.land();
    }

    fn land(&self) -> Option<Flight> {
        let imp = self.imp();
        imp.before.take();
        self.queue_draw();
        let flight = imp.flight.take()?;
        flight.to.set_opacity(1.0);
        Some(flight)
    }
}

/// How much of the way is gone after that part of the time: the higher `quick`,
/// the more of it at first.
fn eased(part: f64, quick: i32) -> f64 {
    1.0 - (1.0 - part.clamp(0.0, 1.0)).powi(quick)
}

mod imp {
    use std::cell::{Cell, RefCell};

    use super::*;

    #[derive(Default)]
    pub struct Pages {
        pub page: RefCell<Option<gtk::Widget>>,
        /// How it was drawn last.
        pub drawn: RefCell<Option<gsk::RenderNode>>,
        /// The same of the one before, as long as there's something of it.
        pub before: RefCell<Option<gsk::RenderNode>>,
        pub flight: RefCell<Option<Flight>>,
        pub ticking: RefCell<Option<gtk::TickCallbackId>>,
        /// How far it is, in milliseconds.
        pub gone: Cell<f64>,
        pub frames: Cell<u32>,
        pub last: Cell<i64>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Pages {
        const NAME: &'static str = "TetherPages";
        type Type = super::Pages;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Pages {
        fn dispose(&self) {
            self.obj().arrive();
            if let Some(page) = self.page.take() {
                page.unparent();
            }
        }
    }

    impl WidgetImpl for Pages {
        fn request_mode(&self) -> gtk::SizeRequestMode {
            self.page.borrow().as_ref().map_or(gtk::SizeRequestMode::ConstantSize, |page| page.request_mode())
        }

        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let page = self.page.borrow();
            let (least, natural, ..) = page.as_ref().map_or((0, 0, -1, -1), |page| page.measure(orientation, for_size));
            (least, natural, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            if let Some(page) = self.page.borrow().as_ref() {
                page.allocate(width, height, baseline, None);
            }
        }

        fn grab_focus(&self) -> bool {
            self.page.borrow().as_ref().is_some_and(|page| page.child_focus(gtk::DirectionType::TabForward))
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let page = self.page.borrow().as_ref().and_then(|page| {
                let drawn = gtk::Snapshot::new();
                self.obj().snapshot_child(page, &drawn);
                drawn.to_node()
            });
            let before = self.before.borrow();
            let Some(before) = before.as_ref() else {
                if let Some(page) = &page {
                    snapshot.append_node(page);
                }
                self.drawn.replace(page);
                return self.draw_flight(snapshot);
            };
            let there = eased(self.gone.get() / FADES, 2);
            if let Some(page) = &page {
                snapshot.push_opacity(there);
                snapshot.append_node(page);
                snapshot.pop();
            }
            self.drawn.replace(page);
            // Whoever flies off isn't there twice, with nothing left of the
            // edge either.
            let from = self.flight.borrow().as_ref().map(|flight| {
                let around = (flight.from.gap + flight.from.thick) as f32 + 1.0;
                flight.from.picture.inset_r(-around, -around)
            });
            if let Some(from) = from {
                snapshot.push_mask(gsk::MaskMode::InvertedAlpha);
                snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(from, from.width() / 2.0));
                snapshot.append_color(&gdk::RGBA::BLACK, &from);
                snapshot.pop();
                snapshot.pop();
            }
            snapshot.push_opacity(1.0 - there);
            snapshot.append_node(before);
            snapshot.pop();
            if from.is_some() {
                snapshot.pop();
            }
            self.draw_flight(snapshot);
        }
    }

    impl Pages {
        /// Whoever flies, where they are at the moment.
        fn draw_flight(&self, snapshot: &gtk::Snapshot) {
            let flight = self.flight.borrow();
            let Some(flight) = flight.as_ref() else { return };
            let picture = flight.to.first_child();
            let Some(to) = picture.and_then(|picture| picture.compute_bounds(&*self.obj())) else { return };
            let gone = self.gone.get() / FLIES;
            let (from, part) = (&flight.from.picture, eased(gone, 4));
            // To the side first, then up to their place: not over their name.
            let x = mix(f64::from(from.center().x()), f64::from(to.center().x()), eased(gone, 5));
            let y = mix(f64::from(from.center().y()), f64::from(to.center().y()), eased(gone, 3));
            let across = mix(f64::from(from.width()), f64::from(to.width()), part) as f32;
            let half = across / 2.0;
            let zoom = f64::from(px(100)) / 100.0;
            let thick = mix(flight.from.thick, THICK * zoom, part);
            let gap = mix(flight.from.gap, GAP * zoom, part);
            // In the ring they have there, over what's behind that.
            let ground = between(Shade::Ground.rgba(), flight.hue.top(), part);
            ring::round(snapshot, flight.hue, (x, y), f64::from(across) + (gap + thick) * 2.0, thick, ground);
            let picture = graphene::Rect::new(x as f32 - half, y as f32 - half, across, across);
            snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(picture, half));
            snapshot.append_texture(&flight.picture, &picture);
            snapshot.pop();
        }
    }
}
