//! A slider that goes on by itself, with something that plays. GTK puts its
//! knob on whole steps only: as slowly as it goes there, it'd be seen going
//! from one to the next.

use gtk::{glib, graphene::Rect, prelude::*, subclass::prelude::*};

/// The knob's shadow, ring and outline reach that far beyond it at most.
const AROUND: f32 = 10.0;

glib::wrapper! {
    pub struct Gliding(ObjectSubclass<imp::Gliding>)
        @extends gtk::Scale, gtk::Range, gtk::Widget,
        @implements gtk::Accessible, gtk::AccessibleRange, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl Gliding {
    /// From nothing to there.
    pub fn new(end: f64, step: f64) -> Self {
        let adjustment = gtk::Adjustment::new(0.0, 0.0, end, step, 10.0 * step, 0.0);
        glib::Object::builder().property("adjustment", adjustment).build()
    }
}

/// How much farther than on a whole step a knob is, in a trough so wide, when
/// so much of it is over. Some go from the right to the left.
fn part(trough: i32, knob: i32, over: f64, turned: bool) -> f64 {
    let room = f64::from(trough - knob).max(0.0);
    let gone = room * over.clamp(0.0, 1.0);
    if turned { room - gone } else { gone }.fract()
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Gliding;

    #[glib::object_subclass]
    impl ObjectSubclass for Gliding {
        const NAME: &'static str = "TetherGliding";
        type Type = super::Gliding;
        type ParentType = gtk::Scale;
    }

    impl ObjectImpl for Gliding {}

    impl Gliding {
        /// From where to where the knob is, and how much farther it should be.
        fn knob(&self) -> Option<(f32, f32, f32)> {
            let slider = self.obj();
            let trough = slider.first_child()?;
            let knob = trough.last_child()?;
            let adjustment = slider.adjustment();
            let long = adjustment.upper() - adjustment.lower();
            let over = if long > 0.0 { (adjustment.value() - adjustment.lower()) / long } else { 0.0 };
            let (wide, ..) = knob.measure(gtk::Orientation::Horizontal, -1);
            let farther = part(trough.width(), wide, over, slider.direction() == gtk::TextDirection::Rtl);
            let there = knob.compute_bounds(&*slider)?;
            Some((there.x().floor() - AROUND, (there.x() + there.width()).ceil() + AROUND, farther as f32))
        }
    }

    impl WidgetImpl for Gliding {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let Some((from, to, farther)) = self.knob() else { return self.parent_snapshot(snapshot) };
            // Beside the knob the trough looks the same everywhere, so that
            // piece of it can go along.
            let (wide, high) = (self.obj().width() as f32, self.obj().height() as f32);
            for (from, to, farther) in [(-wide, from, 0.0), (from, to, farther), (to, 2.0 * wide, 0.0)] {
                if to <= from {
                    continue;
                }
                snapshot.push_clip(&Rect::new(from, -high, to - from, 3.0 * high));
                snapshot.save();
                snapshot.translate(&gtk::graphene::Point::new(farther, 0.0));
                self.parent_snapshot(snapshot);
                snapshot.restore();
                snapshot.pop();
            }
        }
    }

    impl RangeImpl for Gliding {}
    impl ScaleImpl for Gliding {}
}

#[cfg(test)]
mod tests {
    use super::part;

    #[test]
    fn as_far_as_it_is() {
        let near = |is: f64, to: f64| assert!((is - to).abs() < 1e-9, "{is}");
        near(part(104, 4, 0.0, false), 0.0);
        near(part(104, 4, 0.123, false), 0.3);
        near(part(104, 4, 0.123, true), 0.7);
        near(part(104, 4, 1.0, false), 0.0);
        near(part(104, 4, 2.0, true), 0.0);
        near(part(3, 4, 0.5, false), 0.0);
    }
}
