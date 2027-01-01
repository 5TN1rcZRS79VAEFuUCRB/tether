//! A list that glides along when the mouse wheel turns. GTK's jump on by some
//! lines for every notch.

use std::{cell::Cell, rc::Rc};

use gtk::{gdk, glib, prelude::*};

use super::Way;

/// Quicker than the rest: it's to feel tied to the finger.
const PULL: f64 = 28.0;
/// How far a row goes to the side for every notch.
const STEP: f64 = 80.0;
/// Lists that do have this class.
const GLIDES: &str = "glides";

/// Every list in that window does, once the wheel turns over it.
pub fn glide_in(window: &impl IsA<gtk::Widget>) {
    let turns = gtk::EventControllerScroll::builder()
        .flags(gtk::EventControllerScrollFlags::VERTICAL)
        .propagation_phase(gtk::PropagationPhase::Capture)
        .build();
    turns.connect_scroll(|turns, _, _| {
        // What's under it may be in a menu, which has a place of its own.
        let under = turns.current_event().and_then(|event| {
            let surface = event.surface()?;
            let native = gtk::Native::for_surface(&surface)?;
            // Only this one can be asked: for the mouse itself, X11 ends Tether.
            let (x, y, _) = surface.device_position(&event.seat()?.pointer()?)?;
            let (left, top) = native.surface_transform();
            native.pick(x - left, y - top, gtk::PickFlags::DEFAULT)
        });
        let lists = std::iter::successors(under, |widget| widget.parent()).filter_map(|widget| widget.downcast().ok());
        for list in lists.filter(|list: &gtk::ScrolledWindow| !list.has_css_class(GLIDES)) {
            Wheel::new(&list);
        }
        glib::Propagation::Proceed
    });
    window.add_controller(turns);
}

#[derive(Clone)]
pub struct Wheel(Rc<State>);

struct State {
    scroller: glib::WeakRef<gtk::ScrolledWindow>,
    sideways: bool,
    way: Cell<Way>,
    last: Cell<i64>,
    ticking: Cell<bool>,
}

impl Wheel {
    /// From now on that list does. What's in it and takes the wheel for
    /// itself still gets it first.
    pub fn new(scroller: &gtk::ScrolledWindow) -> Self {
        Self::of(scroller, false)
    }

    /// The same for a row that goes on to the side.
    pub fn sideways(scroller: &gtk::ScrolledWindow) -> Self {
        Self::of(scroller, true)
    }

    fn of(scroller: &gtk::ScrolledWindow, sideways: bool) -> Self {
        let state = State {
            scroller: scroller.downgrade(),
            sideways,
            way: Cell::default(),
            last: Cell::default(),
            ticking: Cell::default(),
        };
        let wheel = Self(Rc::new(state));
        let turns = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        let this = wheel.clone();
        turns.connect_scroll(move |turns, _, by| {
            // A touchpad does so by itself, and Shift goes sideways.
            let other = turns.current_event_state().intersects(
                gdk::ModifierType::SHIFT_MASK | gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK,
            );
            if turns.unit() == gdk::ScrollUnit::Wheel && !other && this.turn(by) {
                return glib::Propagation::Stop;
            }
            this.stop();
            glib::Propagation::Proceed
        });
        scroller.add_controller(turns);
        scroller.add_css_class(GLIDES);
        wheel
    }

    fn adjustment(&self, scroller: &gtk::ScrolledWindow) -> gtk::Adjustment {
        if self.0.sideways { scroller.hadjustment() } else { scroller.vadjustment() }
    }

    /// Whether it's on its way.
    pub fn turns(&self) -> bool {
        self.0.way.get() != Way::default()
    }

    /// It's going somewhere else now.
    pub fn stop(&self) {
        self.0.way.take();
    }

    /// That many notches on. `false` when it's at the end already, or isn't to
    /// glide.
    fn turn(&self, by: f64) -> bool {
        let Some(scroller) = self.0.scroller.upgrade() else { return false };
        let Some(clock) = scroller.frame_clock().filter(|_| scroller.settings().is_gtk_enable_animations()) else {
            return false;
        };
        let adjustment = self.adjustment(&scroller);
        let (value, page) = (adjustment.value(), adjustment.page_size());
        let mut way = self.0.way.get();
        let goal = value - way.left;
        // As far for a notch as GTK goes.
        let far = if self.0.sideways { STEP } else { page.powf(2.0 / 3.0) };
        let next = (goal + by * far).clamp(0.0, (adjustment.upper() - page).max(0.0));
        if next == goal && !self.turns() {
            return false;
        }
        way.left = value - next;
        self.0.way.set(way);
        if self.0.ticking.replace(true) {
            return true;
        }
        self.0.last.set(clock.frame_time());
        let this = self.clone();
        scroller.add_tick_callback(move |scroller, clock| {
            let mut way = this.0.way.get();
            let (before, now) = (way.left, clock.frame_time());
            way.go_on(PULL, (now - this.0.last.replace(now)) as f64 / 1e6);
            if way.is_done() {
                way = Way::default();
            }
            this.0.way.set(way);
            // On from wherever it is: more may have come above it meanwhile.
            let adjustment = this.adjustment(scroller);
            adjustment.set_value(adjustment.value() + way.left - before);
            if this.turns() {
                return glib::ControlFlow::Continue;
            }
            this.0.ticking.set(false);
            glib::ControlFlow::Break
        });
        true
    }
}
