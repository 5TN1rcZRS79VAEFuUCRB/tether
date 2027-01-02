//! A voice message: the line, which swings as far as somebody talked loudly.
//! How far it has played is a slider on top of it.

use adw::subclass::prelude::*;
use gtk::{glib, graphene, prelude::*};

use super::{
    Hue, Ink, Moving,
    line::Point,
    moves,
    moving::{Fine, Lasting, along},
};
use crate::zoom::zoom;

const THICK: f64 = 2.2;
/// How far it swings to each side at most, and how long it is from one turn to
/// the next.
const SWING: f64 = 10.0;
const PIECE: f64 = 5.0;
/// How much of it there is from where it hasn't played yet.
const REST: f32 = 0.42;
/// It ends that far before the middle of the knob, and goes on as far after it:
/// the tips of a loud voice would stick out above and below.
const KNOB: f64 = 9.0;
/// The same while it's recorded.
const LIVE: (f64, f64) = (12.0, 7.0);
/// So many levels there are in a second then.
const RATE: f64 = 10.0;

glib::wrapper! {
    pub struct Wave(ObjectSubclass<imp::Wave>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Wave {
    /// Somebody's, with how loud it is from its start to its end, if anybody
    /// knows.
    pub fn new(slider: &super::Gliding, loudness: &[u8], hue: Hue) -> Self {
        let wave: Self = glib::Object::new();
        wave.imp().loudness.replace(loudness.to_vec());
        wave.imp().hue.set(Some(hue));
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

/// From there to the right.
fn swinging((left, middle): Point, width: f64, loudness: &[u8]) -> Vec<Point> {
    let swing = SWING * zoom();
    let turns = tether_core::swings(loudness, (width / (PIECE * zoom())).round() as usize);
    let piece = width / (turns.len() - 1) as f64;
    let on = |at: usize, loud: f32| (left + at as f64 * piece, middle - f64::from(loud) * swing);
    let mut points = vec![(left, middle)];
    for (at, two) in turns.windows(2).enumerate() {
        let (from, to) = (on(at, two[0]), on(at + 1, two[1]));
        let half = f64::midpoint(from.0, to.0);
        points.extend(along([from, (half, from.1), (half, to.1), to]).into_iter().skip(1));
    }
    points
}

mod imp {
    use std::cell::{Cell, RefCell};

    use super::*;

    /// All of it, as it's played and as it isn't yet.
    struct Drawn {
        width: f64,
        middle: Point,
        fine: Fine,
        both: [Option<Lasting>; 2],
    }

    #[derive(Default)]
    pub struct Wave {
        pub slider: RefCell<Option<super::super::Gliding>>,
        pub loudness: RefCell<Vec<u8>>,
        pub hue: Cell<Option<Hue>>,
        drawn: RefCell<Option<Drawn>>,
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
            let (Some(slider), Some(hue)) = (self.slider.borrow().clone(), self.hue.get()) else { return };
            let trough = slider.range_rect();
            let Some(from) = slider.compute_point(&*wave, &graphene::Point::new(trough.x() as f32, trough.y() as f32))
            else {
                return;
            };
            let (width, height) = (f64::from(trough.width()), f64::from(wave.height()));
            let Some(fine) = Fine::of(&*wave).filter(|_| width >= 1.0) else { return };
            let (left, thick) = (f64::from(from.x()), THICK * zoom());
            let middle = (left, height / 2.0);
            let mut drawn = self.drawn.borrow_mut();
            drawn.take_if(|drawn| (drawn.width, drawn.middle, drawn.fine) != (width, middle, fine));
            let drawn = drawn.get_or_insert_with(|| {
                let points = swinging(middle, width, &self.loudness.borrow());
                let ink = Ink::evenly(middle, (left + width, middle.1), &hue.both());
                let both = [ink.clone(), ink.with_alpha(REST)];
                let both = both.map(|ink| Lasting::new(points.clone(), thick, ink, fine));
                Drawn { width, middle, fine, both }
            });
            let adjustment = slider.adjustment();
            let long = (adjustment.upper() - adjustment.lower()).max(1.0);
            let played = ((adjustment.value() - adjustment.lower()) / long).clamp(0.0, 1.0);
            let turned = wave.direction() == gtk::TextDirection::Rtl;
            let until = left + width * if turned { 1.0 - played } else { played };
            let (start, end) = (left - thick, left + width + thick);
            let [played, rest] = &drawn.both;
            let (before, after) = if turned { (rest, played) } else { (played, rest) };
            let gap = KNOB * zoom();
            for (line, from, to) in [(before, start, until - gap), (after, until + gap, end)] {
                if let Some(line) = line.as_ref().filter(|_| to > from) {
                    snapshot.push_clip(&graphene::Rect::new(from as f32, 0.0, (to - from) as f32, height as f32));
                    line.show(snapshot);
                    snapshot.pop();
                }
            }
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

    /// How many there were so far, [`RATE`] in a second, and the last of them,
    /// each from 0 to 1. The line goes from one to the next by itself.
    pub fn show(&self, (count, last): (usize, Vec<f64>)) {
        let imp = self.imp();
        imp.last.replace(last);
        let before = imp.count.replace(count);
        // Another recording begins with none.
        if count < before || !moves(self) {
            imp.shown.set(count as f64);
        }
        if count != before {
            self.queue_draw();
            self.run();
        }
    }

    /// As many of them as there's room for, and a few that are on their way.
    pub fn most(&self) -> usize {
        (f64::from(self.width()) / (LIVE.1 * zoom())).ceil() as usize + 4
    }

    fn run(&self) {
        let imp = self.imp();
        if !moves(self) || imp.runs.replace(true) {
            return;
        }
        let last = std::cell::Cell::new(None);
        self.add_tick_callback(move |levels, clock| {
            let (imp, now) = (levels.imp(), clock.frame_time());
            let passed = last.replace(Some(now)).map_or(0, |last| now - last) as f64 / 1e6;
            let count = imp.count.get();
            let shown = onwards(imp.shown.get(), count, passed);
            imp.shown.set(shown);
            levels.queue_draw();
            if levels.is_mapped() && shown < count as f64 {
                return glib::ControlFlow::Continue;
            }
            imp.runs.set(false);
            glib::ControlFlow::Break
        });
    }
}

/// How many show so many seconds later. They don't come quite evenly, so it
/// keeps a little less than one of them back, and hurries if there are more.
fn onwards(shown: f64, count: usize, passed: f64) -> f64 {
    let count = count as f64;
    let behind = (count - shown).min(3.0);
    (count - behind + passed * RATE * (0.4 + 0.8 * behind)).min(count)
}

/// What they're like that far behind the last one: each on its way from what
/// was there before.
fn between(last: &[f64], behind: f64) -> Vec<f64> {
    let there = &last[..last.len().saturating_sub(behind as usize)];
    let before = std::iter::once(&0.0).chain(there);
    there.iter().zip(before).map(|(now, was)| now + (was - now) * behind.fract()).collect()
}

mod live {
    use std::cell::{Cell, RefCell};

    use super::*;

    #[derive(Default)]
    pub struct Levels {
        /// The last of so many.
        pub last: RefCell<Vec<f64>>,
        pub count: Cell<usize>,
        /// So many of them show by now, and a part of the next.
        pub shown: Cell<f64>,
        pub runs: Cell<bool>,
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
            let behind = self.count.get() as f64 - self.shown.get();
            let mut points = turning(&between(&self.last.borrow(), behind), width, middle);
            if widget.direction() == gtk::TextDirection::Rtl {
                points.iter_mut().for_each(|point| point.0 = width - point.0);
            }
            let ink = Ink::evenly((0.0, middle), (width, middle), &super::super::mine().both());
            let mut line = Moving::default();
            line.line(points, THICK * zoom(), ink);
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
    fn they_go_from_one_to_the_next() {
        let last = [0.2, 0.6, 1.0];
        assert_eq!(between(&last, 0.0), last);
        let halfway = between(&last, 0.5);
        assert!(halfway.iter().zip([0.1, 0.4, 0.8]).all(|(is, to)| (is - to).abs() < 1e-9), "{halfway:?}");
        // One behind it's as it was before the last one.
        assert_eq!(between(&last, 1.0), [0.2, 0.6]);
        let almost = between(&last, 1.0 - 1e-9);
        assert!(almost.iter().zip([0.0, 0.2, 0.6]).all(|(is, to)| (is - to).abs() < 1e-6), "{almost:?}");
        assert!(between(&last, 3.5).is_empty() && between(&[], 0.5).is_empty());
    }

    #[test]
    fn they_go_on_evenly() {
        // Sixty pictures in a second, and the levels come with every sixth of
        // them, a few sooner or later.
        let (mut shown, mut steps) = (0.0, vec![]);
        for picture in 0..600 {
            let late = [0, 2, 1, 3, 0, 1, 2][picture / 6 % 7];
            let next = onwards(shown, picture.saturating_sub(late) / 6, 1.0 / 60.0);
            steps.push(next - shown);
            shown = next;
        }
        let steps = &steps[60..];
        assert!(steps.iter().all(|step| (0.08..0.29).contains(step)), "{steps:?}");
        // It gets to the last one, and no farther.
        for _ in 0..60 {
            shown = onwards(shown, 99, 1.0 / 60.0);
        }
        assert_eq!(shown, 99.0);
        // Far behind, as after the window was hidden, it doesn't play all of that.
        assert!(onwards(10.0, 99, 1.0 / 60.0) >= 96.0);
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
