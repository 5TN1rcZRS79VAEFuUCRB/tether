//! A voice message: the line, which swings as far as somebody talked loudly.
//! How far it has played is a slider on top of it.

use adw::subclass::prelude::*;
use gtk::{gdk, glib, graphene, gsk, prelude::*};

use super::{Ink, Moving, moving::along};
use crate::zoom::zoom;

const THICK: f64 = 2.2;
/// How far it swings to each side at most, and how long it is from one turn to
/// the next.
const SWING: f64 = 10.0;
const PIECE: f64 = 5.0;
/// The same while it's recorded.
const LIVE: (f64, f64) = (12.0, 7.0);

glib::wrapper! {
    pub struct Wave(ObjectSubclass<imp::Wave>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Wave {
    /// With how loud it is from its start to its end, if anybody knows.
    pub fn new(slider: &gtk::Scale, loudness: &[u8]) -> Self {
        let wave: Self = glib::Object::new();
        wave.imp().loudness.replace(loudness.to_vec());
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

/// From (0, 0) to the right.
fn swinging(width: f32, loudness: &[u8]) -> gsk::Path {
    let (piece, swing) = ((PIECE * zoom()) as f32, (SWING * zoom()) as f32);
    let turns = tether_core::swings(loudness, (width / piece).round() as usize);
    let piece = width / (turns.len() - 1) as f32;
    let builder = gsk::PathBuilder::new();
    builder.move_to(0.0, 0.0);
    for (at, two) in turns.windows(2).enumerate() {
        let x = at as f32 * piece;
        let (from, to) = (-two[0] * swing, -two[1] * swing);
        builder.cubic_to(x + piece / 2.0, from, x + piece / 2.0, to, x + piece, to);
    }
    builder.to_path()
}

mod imp {
    use std::cell::RefCell;

    use super::*;

    #[derive(Default)]
    pub struct Wave {
        pub slider: RefCell<Option<gtk::Scale>>,
        pub loudness: RefCell<Vec<u8>>,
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
                    *drawn = Some((width, swinging(width, &self.loudness.borrow())));
                }
                drawn.as_ref().map(|(_, path)| path.clone()).expect("just drawn")
            };
            let adjustment = slider.adjustment();
            let long = (adjustment.upper() - adjustment.lower()).max(1.0);
            let played = width * ((adjustment.value() - adjustment.lower()) / long).clamp(0.0, 1.0) as f32;
            let played = if wave.direction() == gtk::TextDirection::Rtl { width - played } else { played };
            let thick = (THICK * zoom()) as f32;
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

glib::wrapper! {
    /// How loud the last moments of a recording were: your line swings with it,
    /// the newest at the end.
    pub struct Levels(ObjectSubclass<live::Levels>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Levels {
    pub fn new() -> Self {
        glib::Object::builder().property("accessible-role", gtk::AccessibleRole::Presentation).build()
    }

    /// Each from 0 to 1.
    pub fn show(&self, levels: Vec<f64>) {
        if self.imp().levels.replace(levels) != *self.imp().levels.borrow() {
            self.queue_draw();
        }
    }

    /// As many of them as there's room for.
    pub fn most(&self) -> usize {
        (f64::from(self.width()) / (LIVE.1 * zoom())).ceil() as usize + 1
    }
}

mod live {
    use std::cell::RefCell;

    use super::*;

    #[derive(Default)]
    pub struct Levels {
        pub levels: RefCell<Vec<f64>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Levels {
        const NAME: &'static str = "TetherLevels";
        type Type = super::Levels;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_css_name("levels");
        }
    }

    impl ObjectImpl for Levels {}

    impl WidgetImpl for Levels {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let widget = self.obj();
            let (width, middle) = (f64::from(widget.width()), f64::from(widget.height()) / 2.0);
            let mut points = turning(&self.levels.borrow(), width, middle);
            if widget.direction() == gtk::TextDirection::Rtl {
                points.iter_mut().for_each(|point| point.0 = width - point.0);
            }
            let mut line = Moving::default();
            line.line(points, THICK * zoom(), Ink::One(widget.color()));
            snapshot.push_clip(&graphene::Rect::new(0.0, 0.0, width as f32, widget.height() as f32));
            line.show(&*widget, snapshot);
            snapshot.pop();
        }
    }
}

/// From the right end to the left, up and down from one to the next. Where
/// something is up it stays up, however many come after it: the line swings in
/// its place, and only how far goes along it.
fn turning(levels: &[f64], width: f64, middle: f64) -> Vec<(f64, f64)> {
    let (swing, piece) = (LIVE.0 * zoom(), LIVE.1 * zoom());
    let mut points = vec![(width, middle)];
    for (at, level) in levels.iter().rev().enumerate() {
        let from = points[points.len() - 1];
        if from.0 <= 0.0 {
            break;
        }
        let to = (width - (at + 1) as f64 * piece, middle + if at % 2 == 0 { -level } else { *level } * swing);
        let half = f64::midpoint(from.0, to.0);
        points.extend(along([from, (half, from.1), (half, to.1), to]).into_iter().skip(1));
    }
    // Before that it's still.
    let from = points[points.len() - 1];
    if from.0 > 0.0 {
        let to = (from.0 - piece, middle);
        points.extend(
            along([from, (from.0 - piece / 2.0, from.1), (from.0 - piece / 2.0, middle), to]).into_iter().skip(1),
        );
        points.push((to.0.min(0.0), middle));
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How far the line goes up and down between two places.
    fn swing(points: &[(f64, f64)], from: f64, to: f64) -> (f64, f64) {
        let there = points.iter().filter(|point| (from..=to).contains(&point.0)).map(|point| point.1);
        there.fold((f64::MAX, f64::MIN), |(low, high), y| (low.min(y), high.max(y)))
    }

    #[test]
    fn the_newest_is_at_the_right() {
        let points = turning(&[1.0, 1.0, 1.0, 0.0, 0.0, 0.5, 0.5], 100.0, 20.0);
        assert_eq!((points[0], points[points.len() - 1]), ((100.0, 20.0), (0.0, 20.0)));
        assert!(points.windows(2).all(|two| two[1].0 <= two[0].0), "always to the left: {points:?}");
        assert_eq!(swing(&points, 84.0, 100.0), (14.0, 26.0), "half as loud");
        assert_eq!(swing(&points, 72.0, 79.0), (20.0, 20.0), "nothing");
        assert_eq!(swing(&points, 44.0, 65.0), (8.0, 32.0), "the first ones");
        assert_eq!(swing(&points, 0.0, 44.0), (20.0, 20.0), "before that");
    }

    #[test]
    fn more_than_there_is_room_for() {
        let points = turning(&[0.5; 400], 100.0, 20.0);
        assert!(points[points.len() - 1].0 <= 0.0 && points[points.len() - 1].0 > -7.1);
        assert!(points.len() < 400, "{}", points.len());
        assert_eq!(turning(&[], 100.0, 20.0)[..1], [(100.0, 20.0)]);
        assert_eq!(turning(&[], 100.0, 20.0).last(), Some(&(0.0, 20.0)));
        assert_eq!(turning(&[0.5; 3], 0.0, 20.0), [(0.0, 20.0)]);
    }
}
