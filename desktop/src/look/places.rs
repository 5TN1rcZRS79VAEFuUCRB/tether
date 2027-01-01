//! A list whose rows glide to their places when its order changes, rather than
//! being there from one frame to the next. One that goes far passes over the
//! others.

use std::ops::Range;

use gtk::{glib, graphene, gsk, prelude::*, subclass::prelude::*};

use super::{PULL, Since, Way, come_up, eased::strong, moves, moving::scale_of};

/// If the new order is drawn only so much later, in microseconds, nobody saw
/// the old one just before.
const FORGETS: i64 = 250_000;
/// A click that gets farther than that isn't one.
const SLIPS: f64 = 8.0;

glib::wrapper! {
    /// What's round such a list.
    pub struct Places(ObjectSubclass<imp::Places>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Places {
    /// All rows of this list have to be `PlacedRow`s.
    pub fn new(list: &gtk::ListBox) -> Self {
        let places: Self = glib::Object::new();
        list.set_parent(&places);
        places.imp().list.replace(Some(list.clone()));
        places
    }

    /// The order is about to change: the rows will glide from where they are
    /// now. That's only looked at the first time, until the new one is drawn.
    pub fn remember(&self) {
        if self.is_mapped() && moves(self) {
            self.imp().remember();
        }
    }
}

glib::wrapper! {
    /// One of the rows. Only what's in it glides: the row itself is in its
    /// place at once, and isn't to look like anything.
    pub struct PlacedRow(ObjectSubclass<imp::PlacedRow>)
        @extends gtk::ListBoxRow, gtk::Widget,
        @implements gtk::Accessible, gtk::Actionable, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for PlacedRow {
    fn default() -> Self {
        glib::Object::new()
    }
}

/// From the top of a row to its lower edge.
type Place = Range<f32>;

/// A row in the order before.
struct Was {
    /// How far to the right it is.
    left: f32,
    place: Place,
    way: Way,
}

/// One that's no longer in the list. The others close in over it.
struct Gone {
    /// How far to the right and down it was.
    at: (f32, f32),
    place: Place,
    drawn: gsk::RenderNode,
    /// What they haven't covered yet.
    parts: Vec<Place>,
}

/// Whether something with that far to go passes over something else that has
/// so much. Of two that change places, the one that goes up does.
fn is_over(left: f32, other: f32) -> bool {
    left.abs() > other.abs() || left == -other && left > 0.0
}

/// What's still to be seen of it under those.
fn uncovered<'a>(place: Place, over: impl Iterator<Item = &'a Place>) -> Vec<Place> {
    over.fold(vec![place], |parts, over| {
        let rest = |part: Place| [part.start..part.end.min(over.start), part.start.max(over.end)..part.end];
        parts.into_iter().flat_map(rest).filter(|part| part.start < part.end).collect()
    })
}

/// Those parts of a row, drawn that far from where it would be.
fn draw(snapshot: &gtk::Snapshot, row: &gsk::RenderNode, by: (f32, f32), parts: &[Place]) {
    let all = row.bounds();
    for part in parts {
        snapshot.push_clip(&graphene::Rect::new(by.0 + all.x(), part.start, all.width(), part.end - part.start));
        snapshot.save();
        snapshot.translate(&graphene::Point::new(by.0, by.1));
        snapshot.append_node(row);
        snapshot.restore();
        snapshot.pop();
    }
}

mod imp {
    use std::{
        cell::{Cell, RefCell},
        collections::HashMap,
    };

    use super::*;

    #[derive(Default)]
    pub struct Places {
        pub list: RefCell<Option<gtk::ListBox>>,
        /// How the rows were when the order changed, and when that was, until
        /// the new one is drawn.
        before: RefCell<Option<(i64, HashMap<super::PlacedRow, Was>)>>,
        /// The rows in sight, while some of them are on their way.
        rows: RefCell<Vec<super::PlacedRow>>,
        gone: RefCell<Vec<Gone>>,
        began: Cell<i64>,
        last: Cell<i64>,
        ticking: RefCell<Option<gtk::TickCallbackId>>,
        /// The one that was clicked on while they were, and where.
        pressed: RefCell<Option<(super::PlacedRow, f64)>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Places {
        const NAME: &'static str = "TetherPlaces";
        type Type = super::Places;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_layout_manager_type::<gtk::BinLayout>();
        }
    }

    impl ObjectImpl for Places {
        fn constructed(&self) {
            self.parent_constructed();
            // Whatever is seen under the pointer is meant. The list would take
            // what's about to be there.
            let clicks = gtk::GestureClick::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
            let places = self.obj().downgrade();
            clicks.connect_pressed(move |_, _, _, y| {
                if let Some(places) = places.upgrade() {
                    places.imp().pressed.replace(places.imp().passing(y as f32).map(|row| (row, y)));
                }
            });
            let places = self.obj().downgrade();
            clicks.connect_released(move |clicks, _, _, y| {
                let pressed = places.upgrade().and_then(|places| places.imp().pressed.take());
                if let Some((row, _)) = pressed.filter(|(_, at)| (y - at).abs() < SLIPS) {
                    clicks.set_state(gtk::EventSequenceState::Claimed);
                    row.activate();
                }
            });
            self.obj().add_controller(clicks);
        }

        fn dispose(&self) {
            self.arrive();
            if let Some(list) = self.list.take() {
                list.unparent();
            }
        }
    }

    impl WidgetImpl for Places {
        fn unmap(&self) {
            self.before.take();
            self.arrive();
            self.parent_unmap();
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            // By now it's known where they belong, and none of them is drawn.
            if let Some((when, before)) = self.before.take() {
                self.set_out(when, &before);
            }
            self.draw_gone(snapshot);
            self.parent_snapshot(snapshot);
        }
    }

    impl Places {
        pub fn remember(&self) {
            let list = self.list.borrow();
            let Some(list) = list.as_ref().filter(|_| self.before.borrow().is_none()) else { return };
            let was = |row: super::PlacedRow| {
                let (area, lower) = (row.compute_bounds(list)?, row.imp().lower());
                let place = area.y() + lower..area.y() + lower + area.height();
                let was = Was { left: area.x(), place, way: row.imp().way.get() };
                Some((row, was))
            };
            self.before.replace(Some((glib::monotonic_time(), all(list).filter_map(was).collect())));
        }

        fn set_out(&self, when: i64, before: &HashMap<super::PlacedRow, Was>) {
            self.arrive();
            let list = self.list.borrow();
            let Some(list) = list.as_ref() else { return };
            let Some(sight) = self.sight(list) else { return };
            if before.is_empty() || glib::monotonic_time() - when > FORGETS {
                return;
            }
            let in_sight = |place: &Place| place.start < sight.end && place.end > sight.start;
            for row in all(list) {
                let Some(place) = place_of(&row, list) else { continue };
                let Some(was) = before.get(&row) else {
                    // Under the others, which make room for it.
                    come_up(&row, &Since::default());
                    self.rows.borrow_mut().push(row);
                    continue;
                };
                if in_sight(&place) || in_sight(&was.place) {
                    // From far away it comes in at the edge.
                    let from = was.place.start.clamp(sight.start - (place.end - place.start), sight.end);
                    let mut way = was.way;
                    way.left = f64::from(from - place.start);
                    row.imp().way.set(way);
                    self.rows.borrow_mut().push(row);
                }
            }
            for (row, was) in before.iter().filter(|(row, was)| row.parent().is_none() && in_sight(&was.place)) {
                let Some(drawn) = row.imp().drawn.take() else { continue };
                let (at, place) = ((was.left, was.place.start), was.place.clone());
                self.gone.borrow_mut().push(Gone { at, place, drawn, parts: Vec::new() });
            }
            self.arrange(list);
            let Some(clock) = self.obj().frame_clock() else { return };
            self.began.set(clock.frame_time());
            self.last.set(clock.frame_time());
            let ticking = self.obj().add_tick_callback(|places, clock| places.imp().tick(clock.frame_time()));
            self.ticking.replace(Some(ticking));
        }

        fn tick(&self, now: i64) -> glib::ControlFlow {
            let seconds = (now - self.last.replace(now)) as f64 / 1e6;
            let mut on_their_way = !self.gone.borrow().is_empty() && strong(now - self.began.get()) < 1.0;
            for row in self.rows.borrow().iter() {
                let mut way = row.imp().way.get();
                way.go_on(PULL, seconds);
                if way.is_done() {
                    way = Way::default();
                }
                on_their_way |= way != Way::default();
                row.imp().way.set(way);
            }
            if on_their_way {
                if let Some(list) = self.list.borrow().as_ref() {
                    self.arrange(list);
                }
                return glib::ControlFlow::Continue;
            }
            self.ticking.take();
            self.arrive();
            glib::ControlFlow::Break
        }

        /// All of them are where they belong.
        fn arrive(&self) {
            if let Some(ticking) = self.ticking.take() {
                ticking.remove();
            }
            for row in self.rows.take() {
                row.imp().way.take();
                row.imp().show(None);
            }
            if !self.gone.take().is_empty() {
                self.obj().queue_draw();
            }
        }

        fn draw_gone(&self, snapshot: &gtk::Snapshot) {
            let (list, gone) = (self.list.borrow(), self.gone.borrow());
            let Some(list) = list.as_ref().filter(|_| !gone.is_empty()) else { return };
            let Some(at) = list.compute_point(&*self.obj(), &graphene::Point::zero()) else { return };
            snapshot.save();
            snapshot.translate(&at);
            snapshot.push_opacity(1.0 - strong(self.last.get() - self.began.get()));
            for gone in gone.iter() {
                draw(snapshot, &gone.drawn, gone.at, &gone.parts);
            }
            snapshot.pop();
            snapshot.restore();
        }

        /// The row that's seen there, if it belongs somewhere else.
        fn passing(&self, y: f32) -> Option<super::PlacedRow> {
            let list = self.list.borrow();
            let list = list.as_ref()?;
            let y = self.obj().compute_point(list, &graphene::Point::new(0.0, y))?.y();
            let passes = |row: &&super::PlacedRow| {
                let (Some(place), shown) = (place_of(*row, list), row.imp().shown.borrow()) else { return false };
                let parts = shown.iter().flat_map(|(_, parts)| parts);
                !place.contains(&y) && parts.into_iter().any(|part| part.contains(&(y - place.start)))
            };
            self.rows.borrow().iter().find(passes).cloned()
        }

        /// What can be seen of the list.
        fn sight(&self, list: &gtk::ListBox) -> Option<Place> {
            let scroller = self.obj().ancestor(gtk::ScrolledWindow::static_type())?;
            place_of(&scroller, list)
        }

        /// How each of them is drawn, where they are now.
        fn arrange(&self, list: &gtk::ListBox) {
            let rows = self.rows.borrow();
            let scale = scale_of(&*self.obj());
            let now: Vec<(f32, Place)> = rows
                .iter()
                .map(|row| {
                    // On whole pixels, or words would quiver.
                    let left = ((row.imp().way.get().left * scale).round() / scale) as f32;
                    let place = place_of(row, list).unwrap_or_default();
                    (left, place.start + left..place.end + left)
                })
                .collect();
            for (row, (left, place)) in rows.iter().zip(&now) {
                let over = now.iter().filter(|(other, _)| is_over(*other, *left)).map(|(_, place)| place);
                let parts = uncovered(place.clone(), over);
                let whole = *left == 0.0 && parts.len() == 1 && parts[0] == *place;
                let top = place.start - left;
                let parts = parts.into_iter().map(|part| part.start - top..part.end - top).collect();
                row.imp().show((!whole).then_some((*left, parts)));
            }
            for gone in self.gone.borrow_mut().iter_mut() {
                gone.parts = uncovered(gone.place.clone(), now.iter().map(|(_, place)| place));
                self.obj().queue_draw();
            }
        }
    }

    fn all(list: &gtk::ListBox) -> impl Iterator<Item = super::PlacedRow> {
        let rows = std::iter::successors(list.first_child(), |row| row.next_sibling());
        rows.filter_map(|row| row.downcast::<super::PlacedRow>().ok()).filter(|row| row.is_mapped())
    }

    fn place_of(widget: &impl IsA<gtk::Widget>, list: &gtk::ListBox) -> Option<Place> {
        let area = widget.compute_bounds(list)?;
        Some(area.y()..area.y() + area.height())
    }

    #[derive(Default)]
    pub struct PlacedRow {
        pub way: Cell<Way>,
        /// How much lower it's drawn than it is, and which parts of it can be
        /// seen. Nothing while all of it is where it belongs.
        shown: RefCell<Option<(f32, Vec<Place>)>>,
        /// What it looked like last.
        pub drawn: RefCell<Option<gsk::RenderNode>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for PlacedRow {
        const NAME: &'static str = "TetherPlacedRow";
        type Type = super::PlacedRow;
        type ParentType = gtk::ListBoxRow;
    }

    impl ObjectImpl for PlacedRow {}

    impl WidgetImpl for PlacedRow {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let drawn = gtk::Snapshot::new();
            self.parent_snapshot(&drawn);
            let Some(drawn) = drawn.to_node() else { return };
            match self.shown.borrow().as_ref() {
                Some((lower, parts)) => draw(snapshot, &drawn, (0.0, *lower), parts),
                None => snapshot.append_node(&drawn),
            }
            self.drawn.replace(Some(drawn));
        }
    }

    impl ListBoxRowImpl for PlacedRow {}

    impl PlacedRow {
        /// How much lower it's drawn than it is.
        pub fn lower(&self) -> f32 {
            self.shown.borrow().as_ref().map_or(0.0, |(lower, _)| *lower)
        }

        pub fn show(&self, shown: Option<(f32, Vec<Place>)>) {
            if *self.shown.borrow() != shown {
                self.shown.replace(shown);
                self.obj().queue_draw();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_goes_far_passes_over_the_others() {
        // The fourth goes up to the top, and the others make room.
        assert!(is_over(174.0, -58.0));
        assert!(!is_over(-58.0, 174.0));
        assert!(is_over(-174.0, 58.0));
        // Two change places.
        assert!(is_over(58.0, -58.0));
        assert!(!is_over(-58.0, 58.0));
        // Side by side.
        assert!(!is_over(-58.0, -58.0));
        assert!(!is_over(0.0, 0.0));
    }

    #[test]
    fn whats_covered_isnt_drawn() {
        let under = |over: &[Place]| uncovered(58.0..116.0, over.iter());
        assert_eq!(under(&[]), [58.0..116.0]);
        assert_eq!(under(&[0.0..58.0, 116.0..174.0]), [58.0..116.0]);
        assert_eq!(under(&[20.0..78.0]), [78.0..116.0]);
        assert_eq!(under(&[100.0..158.0]), [58.0..100.0]);
        assert_eq!(under(&[70.0..80.0]), [58.0..70.0, 80.0..116.0]);
        assert_eq!(under(&[20.0..78.0, 100.0..158.0]), [78.0..100.0]);
        assert_eq!(under(&[58.0..116.0]), []);
    }
}
