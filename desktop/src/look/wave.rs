//! A voice message: the line, swinging for as long as somebody talks. How far
//! it has played is a slider on top of it.

use adw::subclass::prelude::*;
use gtk::{gdk, glib, graphene, gsk, prelude::*};

use crate::zoom::px;

const THICK: f32 = 2.2;
/// How far it swings to each side, and how long one swing is.
const SWING: f32 = 5.0;
const LONG: f32 = 13.0;

glib::wrapper! {
    pub struct Wave(ObjectSubclass<imp::Wave>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Wave {
    pub fn new(slider: &gtk::Scale) -> Self {
        let wave: Self = glib::Object::new();
        slider.set_parent(&wave);
        slider.adjustment().connect_value_changed(glib::clone!(
            #[weak]
            wave,
            move |_| wave.queue_draw()
        ));
        slider.adjustment().connect_changed(glib::clone!(
            #[weak]
            wave,
            move |_| wave.queue_draw()
        ));
        wave.imp().slider.replace(Some(slider.clone()));
        wave
    }
}

/// From (0, 0) to the right, in a straight line at both ends.
fn swinging(width: f32) -> gsk::Path {
    let builder = gsk::PathBuilder::new();
    builder.move_to(0.0, 0.0);
    let calm = LONG.min(width / 3.0);
    let steps = (width / 1.5).ceil().max(1.0);
    for step in 1..=steps as i32 {
        let x = width * step as f32 / steps;
        let still = ((x.min(width - x) - calm * 0.4) / calm).clamp(0.0, 1.0);
        // Every third swing is a big one: a line that's shaken, not a drawing
        // of what is said, which nobody knows before it has been played.
        let turn = x / LONG * std::f32::consts::TAU;
        let power = 0.72 + 0.28 * (turn / 3.0).cos();
        builder.line_to(x, -turn.sin() * SWING * power * still);
    }
    builder.to_path()
}

mod imp {
    use std::cell::RefCell;

    use super::*;

    #[derive(Default)]
    pub struct Wave {
        pub slider: RefCell<Option<gtk::Scale>>,
        drawn: RefCell<Option<(f32, gsk::Path)>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Wave {
        const NAME: &'static str = "TetherWave";
        type Type = super::Wave;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_layout_manager_type::<gtk::BinLayout>();
            class.set_css_name("wave");
        }
    }

    impl ObjectImpl for Wave {
        fn dispose(&self) {
            if let Some(slider) = self.slider.take() {
                slider.unparent();
            }
        }
    }

    impl WidgetImpl for Wave {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let wave = self.obj();
            let Some(slider) = self.slider.borrow().clone() else { return };
            let trough = slider.range_rect();
            let Some(from) = slider.compute_point(&*wave, &graphene::Point::new(trough.x() as f32, trough.y() as f32))
            else {
                return;
            };
            let (width, height) = (trough.width() as f32, wave.height() as f32);
            if width < 1.0 {
                return;
            }
            let path = {
                let mut drawn = self.drawn.borrow_mut();
                if drawn.as_ref().is_none_or(|(before, _)| *before != width) {
                    *drawn = Some((width, swinging(width)));
                }
                drawn.as_ref().map(|(_, path)| path.clone()).expect("just drawn")
            };
            let adjustment = slider.adjustment();
            let long = (adjustment.upper() - adjustment.lower()).max(1.0);
            let played = width * ((adjustment.value() - adjustment.lower()) / long).clamp(0.0, 1.0) as f32;
            let played = if wave.direction() == gtk::TextDirection::Rtl { width - played } else { played };
            let thick = px(1) as f32 * THICK;
            let stroke = crate::look::stroke(thick);
            stroke.set_line_cap(gsk::LineCap::Round);
            stroke.set_line_join(gsk::LineJoin::Round);
            let colour = wave.color();
            let rest = gdk::RGBA::new(colour.red(), colour.green(), colour.blue(), colour.alpha() * 0.42);
            snapshot.save();
            snapshot.translate(&graphene::Point::new(from.x(), height / 2.0));
            for (left, right, colour) in [(-thick, played, colour), (played, width + thick, rest)] {
                if right > left {
                    snapshot.push_clip(&graphene::Rect::new(left, -height / 2.0, right - left, height));
                    #[expect(clippy::disallowed_methods)]
                    snapshot.append_stroke(&path, &stroke, &colour);
                    snapshot.pop();
                }
            }
            snapshot.restore();
            self.parent_snapshot(snapshot);
        }
    }
}
