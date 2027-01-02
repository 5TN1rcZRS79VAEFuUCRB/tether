//! A list that glides along when the mouse wheel turns. GTK's jump on by some
//! lines for every notch.

use std::{cell::Cell, rc::Rc};

use gtk::{gdk, glib, prelude::*};

use super::Way;

/// Quicker than the rest: it's to feel tied to the finger.
const PULL: f64 = 28.0;
/// How far a row goes to the side for every notch.
const STEP: f64 = 80.0;
/// For so long after a notch the next one is the list's as well, whatever is
/// under the pointer by then. In microseconds.
const HOLDS: i64 = 400_000;
/// Lists that do have this class.
const GLIDES: &str = "glides";

/// Every list in that window does, once the wheel turns over it, and those in
/// its dialogs. A menu that closes on a click elsewhere keeps the wheel to
/// itself: a list in there needs a `Wheel` of its own.
pub fn glide_in(window: &impl IsA<gtk::Widget>) {
    let turns = gtk::EventControllerScroll::builder()
        .flags(gtk::EventControllerScrollFlags::VERTICAL)
        .propagation_phase(gtk::PropagationPhase::Capture)
        .propagation_limit(gtk::PropagationLimit::None)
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

/// The wheel goes on past this slider. GTK would move it instead, by half of
/// all there is for every notch: whoever scrolled past had their microphone
/// silent, or twice as loud.
pub fn scrolls_past(slider: &impl IsA<gtk::Widget>) {
    for controller in slider.observe_controllers().iter::<glib::Object>().flatten() {
        if let Ok(turns) = controller.downcast::<gtk::EventControllerScroll>() {
            turns.set_propagation_phase(gtk::PropagationPhase::None);
        }
    }
}

#[derive(Clone)]
pub struct Wheel(Rc<State>);

struct State {
    scroller: glib::WeakRef<gtk::ScrolledWindow>,
    sideways: bool,
    way: Cell<Way>,
    last: Cell<i64>,
    ticking: Cell<bool>,
    /// When the last notch was.
    turned: Cell<i64>,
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
            turned: Cell::default(),
        };
        let wheel = Self(Rc::new(state));
        let turns = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        let this = wheel.clone();
        turns.connect_scroll(move |turns, _, by| {
            if is_wheel(turns) && this.turn(by) {
                this.0.turned.set(glib::monotonic_time());
                return glib::Propagation::Stop;
            }
            this.stop();
            glib::Propagation::Proceed
        });
        scroller.add_controller(turns);
        // A slider that comes under the pointer meanwhile isn't meant.
        let holds = gtk::EventControllerScroll::builder()
            .flags(gtk::EventControllerScrollFlags::VERTICAL)
            .propagation_phase(gtk::PropagationPhase::Capture)
            .build();
        let this = wheel.clone();
        holds.connect_scroll(move |turns, _, by| {
            let now = glib::monotonic_time();
            if !is_wheel(turns) || now - this.0.turned.get() > HOLDS {
                return glib::Propagation::Proceed;
            }
            this.0.turned.set(now);
            this.turn(by);
            glib::Propagation::Stop
        });
        scroller.add_controller(holds);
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

    /// How far it still has to go.
    pub fn left(&self) -> f64 {
        self.0.way.get().left
    }

    /// It's going somewhere else now.
    pub fn stop(&self) {
        self.0.way.take();
    }

    /// Go there. From far away only the last page of the way is seen.
    pub fn go_to(&self, to: f64) {
        let Some(scroller) = self.0.scroller.upgrade() else { return };
        let adjustment = self.adjustment(&scroller);
        let page = adjustment.page_size();
        let to = to.clamp(0.0, (adjustment.upper() - page).max(0.0));
        let from = adjustment.value().clamp(to - page, to + page);
        if self.set_out(&scroller, from - to) {
            adjustment.set_value(from);
        } else {
            self.stop();
            adjustment.set_value(to);
        }
    }

    /// That many notches on. `false` when it's at the end already, or isn't to
    /// glide.
    fn turn(&self, by: f64) -> bool {
        let Some(scroller) = self.0.scroller.upgrade() else { return false };
        let adjustment = self.adjustment(&scroller);
        let (value, page) = (adjustment.value(), adjustment.page_size());
        let goal = value - self.left();
        // As far for a notch as GTK goes.
        let far = if self.0.sideways { STEP } else { page.powf(2.0 / 3.0) };
        let next = (goal + by * far).clamp(0.0, (adjustment.upper() - page).max(0.0));
        (next != goal || self.turns()) && self.set_out(&scroller, value - next)
    }

    /// It's that far from where it's to be. `false` when nothing is to glide.
    fn set_out(&self, scroller: &gtk::ScrolledWindow, left: f64) -> bool {
        let Some(clock) = scroller.frame_clock().filter(|_| scroller.settings().is_gtk_enable_animations()) else {
            return false;
        };
        let mut way = self.0.way.get();
        way.left = left;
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

/// Not a touchpad, which glides by itself, nor Shift, which goes sideways.
fn is_wheel(turns: &gtk::EventControllerScroll) -> bool {
    turns.unit() == gdk::ScrollUnit::Wheel
        && !turns
            .current_event_state()
            .intersects(gdk::ModifierType::SHIFT_MASK | gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK)
}
