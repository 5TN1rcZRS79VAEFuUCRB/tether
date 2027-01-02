//! What's beside the list: one page after the other. The new one comes up out
//! of the one before, and whoever both are about flies to where they are on
//! this one.

use gtk::{gdk, glib, graphene, gsk, prelude::*, subclass::prelude::*};

use super::{Hue, Ink, Moving, Ring, Shade, around, colour::between, is_stretched, line::mix, moves, ring};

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

/// Where somebody is on a page.
#[derive(Debug, Clone)]
pub struct Whereabouts {
    /// Their picture.
    pub picture: graphene::Rect,
    /// How thick the line round it is, and how far off.
    pub thick: f64,
    pub gap: f64,
}

/// Somebody's way from one page to the next.
pub struct Flight {
    pub from: Whereabouts,
    pub to: Box<dyn Landing>,
    /// Their picture.
    pub picture: gdk::Texture,
    pub hue: Hue,
    /// They're there.
    pub arrived: Box<dyn Fn()>,
}

/// Somebody's place on the new page.
pub trait Landing {
    /// Where that is at the moment, on `pages`.
    fn place(&self, pages: &Pages) -> Option<Whereabouts>;

    /// What's behind the line round them there.
    fn ground(&self, hue: Hue) -> gdk::RGBA;

    /// They're waited for there, so instead of the line there are dots.
    fn has_dots(&self) -> bool {
        false
    }

    /// Whether they're seen there. Not while they're on their way.
    fn show(&self, there: bool);
}

/// On top of a chat.
impl Landing for Ring {
    fn place(&self, pages: &Pages) -> Option<Whereabouts> {
        self.whereabouts(pages)
    }

    fn ground(&self, hue: Hue) -> gdk::RGBA {
        hue.top()
    }

    fn show(&self, there: bool) {
        self.set_opacity(f64::from(u8::from(there)));
    }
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
    pub fn shows(&self, page: &impl IsA<gtk::Widget>) -> bool {
        self.imp().page.borrow().as_ref() == Some(page.as_ref())
    }

    pub fn show_page(&self, page: &impl IsA<gtk::Widget>, how: Turn) {
        let imp = self.imp();
        let page = page.as_ref();
        self.arrive();
        if imp.page.borrow().as_ref() == Some(page) {
            return;
        }
        let turns = !matches!(how, Turn::AtOnce) && self.is_mapped() && moves(self) && !is_stretched(self);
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
            flight.to.show(false);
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
        flight.to.show(true);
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
            let Some(to) = flight.to.place(&self.obj()) else { return };
            let (from, gone) = (&flight.from, self.gone.get() / FLIES);
            let part = eased(gone, 4);
            let middle = |picture: &graphene::Rect| (f64::from(picture.center().x()), f64::from(picture.center().y()));
            let (was, will) = (middle(&from.picture), middle(&to.picture));
            // To the side first, then up to their place, and the other way
            // round when they come down: not over their name.
            let quick = if will.1 < was.1 { (5, 3) } else { (3, 5) };
            let at = (mix(was.0, will.0, eased(gone, quick.0)), mix(was.1, will.1, eased(gone, quick.1)));
            let across = mix(f64::from(from.picture.width()), f64::from(to.picture.width()), part);
            let (thick, gap) = (mix(from.thick, to.thick, part), mix(from.gap, to.gap, part));
            let round = across + (gap + thick) * 2.0;
            // In the ring they have there, over what's behind that.
            let ground = between(Shade::Ground.rgba(), flight.to.ground(flight.hue), part);
            let line = if flight.to.has_dots() { 1.0 - part } else { 1.0 };
            snapshot.push_opacity(line);
            ring::round(snapshot, flight.hue, at, round, thick, ground);
            snapshot.pop();
            if line < 1.0 {
                let along = |round: f64, thick: f64| {
                    let (half, across) = (round / 2.0, round - thick);
                    around((at.0 - across / 2.0, at.1 - across / 2.0), (across, across), half - thick / 2.0)
                };
                let whole = f64::from(to.picture.width()) + (to.gap + to.thick) * 2.0;
                let ink = Ink::round(flight.hue, at, (round, round)).with_alpha(part as f32);
                let mut moving = Moving::default();
                moving.dots(&along(round, thick), &along(whole, to.thick), (thick, to.thick), ink);
                moving.show(&*self.obj(), snapshot);
            }
            let (x, y, across) = (at.0 as f32, at.1 as f32, across as f32);
            let half = across / 2.0;
            let picture = graphene::Rect::new(x - half, y - half, across, across);
            snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(picture, half));
            snapshot.append_texture(&flight.picture, &picture);
            snapshot.pop();
        }
    }
}
