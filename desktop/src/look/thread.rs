//! The line through a chat: from whoever it's with, through everybody who
//! wrote something, down to you. The messages stand beside it.

use adw::subclass::prelude::*;
use gtk::{gdk, glib, graphene, gsk, prelude::*};

use super::{
    Hue, STEP, Shade,
    line::Point,
    moving::{Ink, Moving, along, lasting_line},
};
use crate::{pictures, zoom::px};

/// How far from the left the line is: the middle of the pictures on it.
pub const LINE: i32 = 38;
/// How thick it is.
const THICK: f32 = 2.6;
/// Messages wider than this would be hard to read.
const WIDEST: i32 = 900;
/// How big the pictures are of those who have read up to somewhere.
const READER: i32 = 16;
/// How long one of them takes to move on, in microseconds, and how long nobody
/// does after the chat was opened.
const MOVING: i64 = 450_000;
const SETTLES: i64 = 1_000_000;

/// What the line runs through: somebody's picture, or a mark for a new day.
#[derive(Debug, Clone)]
pub struct Bead {
    /// The same for the same message, however often that's drawn anew.
    pub key: String,
    pub widget: gtk::Widget,
    pub hue: Hue,
}

/// How far somebody has read.
#[derive(Debug, Clone)]
pub struct Reader {
    pub id: String,
    pub name: String,
    pub picture: Option<gdk::Texture>,
    /// The last message they've read, and what shows it.
    pub message: String,
    pub row: gtk::Widget,
}

glib::wrapper! {
    pub struct Thread(ObjectSubclass<imp::Thread>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Thread {
    pub fn new(messages: &impl IsA<gtk::Widget>) -> Self {
        let thread: Self = glib::Object::new();
        messages.set_parent(&thread);
        thread.imp().messages.replace(Some(messages.clone().upcast()));
        thread
    }

    /// Which part of it can be seen: the line comes from right under the
    /// picture on top, wherever the messages are.
    pub fn follow(&self, view: &gtk::Adjustment) {
        view.connect_value_changed(glib::clone!(
            #[weak(rename_to = thread)]
            self,
            move |_| thread.queue_draw()
        ));
        self.imp().view.replace(Some(view.clone()));
    }

    /// The messages are so far below their place. Few of them can't get there
    /// by scrolling: there's nothing to scroll.
    pub fn set_under(&self, under: f64) {
        if self.imp().under.replace(under) != under {
            self.queue_allocate();
        }
    }

    pub fn under(&self) -> f64 {
        self.imp().under.get()
    }

    /// The colours it comes from above and goes on below in.
    pub fn set_ends(&self, above: Hue, below: Hue) {
        if self.imp().ends.replace(Some((above, below))) != Some((above, below)) {
            self.queue_allocate();
        }
    }

    /// What it runs through, from the top down.
    pub fn set_beads(&self, beads: Vec<Bead>) {
        let imp = self.imp();
        {
            // Which side each piece bends to stays as it is, wherever new
            // messages come in.
            let before = imp.sides.borrow();
            let mut sides: Vec<Option<bool>> = beads.iter().map(|bead| before.get(&bead.key).copied()).collect();
            if let Some(known) = sides.iter().position(Option::is_some) {
                for at in (0..known).rev() {
                    sides[at] = sides[at + 1].map(|side| !side);
                }
            }
            let mut last = true;
            let sides = beads.iter().zip(sides).map(|(bead, side)| {
                last = side.unwrap_or(!last);
                (bead.key.clone(), last)
            });
            let sides = sides.collect();
            drop(before);
            imp.sides.replace(sides);
        }
        imp.beads.replace(beads);
        self.queue_allocate();
    }

    /// What's above the first message, where the chat began.
    pub fn set_beginning(&self, beginning: Option<(gtk::Widget, gtk::Widget)>) {
        let imp = self.imp();
        if let Some(beginning) = &beginning {
            beginning.0.set_parent(self);
        }
        if let Some((before, _)) = imp.beginning.replace(beginning) {
            before.unparent();
        }
        self.queue_resize();
    }

    pub fn beginning(&self) -> Option<gtk::Widget> {
        self.imp().beginning.borrow().as_ref().map(|(all, _)| all.clone())
    }

    /// Small pictures on the line, as far down as everybody has read. They move
    /// there from the message they had read before, which `shows` finds.
    pub fn set_readers(&self, readers: Vec<Reader>, shows: impl Fn(&str) -> Option<gtk::Widget>) {
        let imp = self.imp();
        let mut marks = imp.marks.borrow_mut();
        let settled = glib::monotonic_time() - imp.since.get() > SETTLES;
        let moves = self.is_mapped() && settled && super::moves(self);
        marks.retain(|mark| {
            let stays = readers.iter().any(|reader| reader.id == mark.id);
            if !stays {
                mark.face.unparent();
            }
            stays
        });
        for (at, reader) in readers.into_iter().enumerate() {
            let known = marks.iter().position(|mark| mark.id == reader.id);
            let says = format!("{} has read this far", reader.name);
            if let Some(known) = known {
                let mark = &mut marks[known];
                // Another picture comes with other colours, and so does another
                // name.
                mark.face.set_text(Some(&reader.name));
                mark.face.set_tooltip_text(Some(&says));
                pictures::show(&mark.face, reader.picture.as_ref());
                super::wear(&mark.face, super::hue_of(&reader.name));
                // The same message may have been drawn anew.
                mark.row = reader.row.downgrade();
                if mark.message != reader.message {
                    let from = shows(&mark.message).filter(|_| moves);
                    mark.moving = from.map(|from| (None, from.downgrade()));
                    mark.message = reader.message;
                }
                mark.order = at;
                continue;
            }
            let face = pictures::avatar(READER, &reader.name, reader.picture.as_ref());
            face.add_css_class("reader");
            face.set_tooltip_text(Some(&says));
            face.set_parent(self);
            marks.push(imp::Mark {
                id: reader.id,
                face,
                message: reader.message,
                row: reader.row.downgrade(),
                order: at,
                moving: None,
            });
        }
        drop(marks);
        self.queue_allocate();
    }

    /// Something came or went at the lower end, and the line feels it.
    pub fn shake(&self, power: f64) {
        self.wave(power, false);
    }

    /// The same at the upper end.
    pub fn shake_from_above(&self, power: f64) {
        self.wave(power, true);
    }

    fn wave(&self, power: f64, from_above: bool) {
        if !self.is_mapped() || !super::moves(self) || !super::has_lines() {
            return;
        }
        let Some(clock) = self.frame_clock() else { return };
        self.imp().waves.borrow_mut().push(imp::Wave { since: clock.frame_time(), power, from_above });
        self.run();
    }

    /// Somebody's about to say something: the last piece trembles.
    pub fn tremble(&self, trembles: bool) {
        let imp = self.imp();
        if !trembles {
            if let Some(source) = imp.trembling.take() {
                source.remove();
                self.queue_draw();
            }
            return;
        }
        if imp.trembling.borrow().is_some() || !super::moves(self) || !super::has_lines() {
            return;
        }
        // It's slow, so this is often enough.
        let source = glib::timeout_add_local(
            std::time::Duration::from_millis(33),
            glib::clone!(
                #[weak(rename_to = thread)]
                self,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    if thread.is_mapped() {
                        thread.queue_draw();
                    }
                    glib::ControlFlow::Continue
                }
            ),
        );
        imp.trembling.replace(Some(source));
    }

    fn run(&self) {
        let imp = self.imp();
        if imp.ticking.borrow().is_some() {
            return;
        }
        let last = std::cell::Cell::new(0);
        let ticking = self.add_tick_callback(move |thread, clock| {
            let imp = thread.imp();
            let now = clock.frame_time();
            let mut moving = false;
            // Nobody moves on: only the line does, and not fast.
            let calm = imp.marks.borrow().iter().all(|mark| mark.moving.is_none());
            if calm && now - last.get() < STEP {
                return glib::ControlFlow::Continue;
            }
            last.set(now);
            // As long as it takes to get from one end of a tall screen to
            // the other, and to fade.
            imp.waves.borrow_mut().retain(|wave| now - wave.since < 2_600_000);
            for mark in imp.marks.borrow_mut().iter_mut() {
                if mark.moving.as_ref().is_some_and(|(since, _)| since.is_some_and(|since| now - since >= MOVING)) {
                    mark.moving = None;
                    thread.queue_allocate();
                }
                moving |= mark.moving.is_some();
            }
            if moving {
                thread.queue_allocate();
            }
            thread.queue_draw();
            if moving || !imp.waves.borrow().is_empty() {
                return glib::ControlFlow::Continue;
            }
            imp.ticking.take();
            glib::ControlFlow::Break
        });
        imp.ticking.replace(Some(ticking));
    }
}

/// A piece of the line that stays where it is, in the middle of its widget.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Shape {
    /// Straight down, from one end to the other.
    #[default]
    Straight,
    /// Wound round itself: a new day.
    Wound,
    /// A dot: something happened.
    Dot,
}

glib::wrapper! {
    pub struct Piece(ObjectSubclass<imp::Piece>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Piece {
    fn new(shape: Shape, hue: Hue, width: i32, height: i32) -> Self {
        let piece: Self = glib::Object::new();
        piece.imp().shape.set(shape);
        piece.imp().hue.set(Some(hue));
        piece.set_size_request(px(width), px(height));
        piece.set_can_target(false);
        piece
    }

    pub fn straight(hue: Hue) -> Self {
        Self::new(Shape::Straight, hue, 4, 0)
    }

    pub fn wound(hue: Hue) -> Self {
        Self::new(Shape::Wound, hue, 18, 20)
    }

    pub fn dot(hue: Hue) -> Self {
        Self::new(Shape::Dot, hue, 18, 12)
    }

    pub fn set_hue(&self, hue: Hue) {
        if self.imp().hue.replace(Some(hue)) != Some(hue) {
            self.queue_draw();
        }
    }
}

fn point(x: f32, y: f32) -> graphene::Point {
    graphene::Point::new(x, y)
}

fn stroke(thick: f32) -> gsk::Stroke {
    let stroke = crate::look::stroke(thick);
    stroke.set_line_cap(gsk::LineCap::Round);
    stroke
}

mod imp {
    use std::{
        cell::{Cell, RefCell},
        collections::HashMap,
    };

    use super::{
        Bead, Hue, Ink, LINE, MOVING, Moving, Point, READER, Shade, Shape, THICK, WIDEST, along, lasting_line, point,
        px, stroke,
    };
    use adw::subclass::prelude::*;
    use gtk::{glib, graphene, gsk, prelude::*};

    /// A small picture on the line.
    pub struct Mark {
        pub id: String,
        pub face: adw::Avatar,
        /// The message it's under, and what shows that.
        pub message: String,
        pub row: glib::WeakRef<gtk::Widget>,
        pub order: usize,
        /// When it set off from another message, if it has yet, and what shows
        /// that one: it may be somewhere else by then, as older ones come in
        /// on top.
        pub moving: Option<(Option<i64>, glib::WeakRef<gtk::Widget>)>,
    }

    /// The line was shaken at one of its ends.
    pub struct Wave {
        pub since: i64,
        pub power: f64,
        pub from_above: bool,
    }

    /// Where the line passes something.
    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Place {
        y: f64,
        hue: Hue,
        /// Where the piece that comes here bends to.
        side: bool,
    }

    #[derive(Default)]
    pub struct Thread {
        pub messages: RefCell<Option<gtk::Widget>>,
        /// All of it, and the picture in it that's on the line.
        pub beginning: RefCell<Option<(gtk::Widget, gtk::Widget)>>,
        pub beads: RefCell<Vec<Bead>>,
        pub sides: RefCell<HashMap<String, bool>>,
        pub ends: Cell<Option<(Hue, Hue)>>,
        pub view: RefCell<Option<gtk::Adjustment>>,
        pub waves: RefCell<Vec<Wave>>,
        pub ticking: RefCell<Option<gtk::TickCallbackId>>,
        pub trembling: RefCell<Option<glib::SourceId>>,
        pub marks: RefCell<Vec<Mark>>,
        /// When it was last opened.
        pub since: Cell<i64>,
        /// How far below their place the messages are.
        pub under: Cell<f64>,
        places: RefCell<Vec<Place>>,
        /// From where to where each of the beads is.
        spans: RefCell<Vec<(f64, f64)>>,
        /// The pieces between the places, as they were drawn last.
        drawn: RefCell<Vec<Option<gsk::RenderNode>>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Thread {
        const NAME: &'static str = "TetherThread";
        type Type = super::Thread;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_css_name("thread");
        }
    }

    impl ObjectImpl for Thread {
        fn dispose(&self) {
            if let Some(source) = self.trembling.take() {
                source.remove();
            }
            if let Some(ticking) = self.ticking.take() {
                ticking.remove();
            }
            for mark in self.marks.take() {
                mark.face.unparent();
            }
            if let Some((beginning, _)) = self.beginning.take() {
                beginning.unparent();
            }
            if let Some(messages) = self.messages.take() {
                messages.unparent();
            }
        }
    }

    impl Thread {
        /// What's above another: where the chat began, and the messages.
        fn parts(&self) -> impl Iterator<Item = gtk::Widget> {
            let beginning = self.beginning.borrow().as_ref().map(|(all, _)| all.clone());
            beginning.into_iter().chain(self.messages.borrow().clone())
        }

        /// Find everything on the line again, now that it has its place.
        fn look(&self, height: i32) {
            let obj = self.obj();
            let Some((above, below)) = self.ends.get() else { return };
            let mut spans = Vec::new();
            let mut middle = |widget: &gtk::Widget| {
                let bounds = widget.compute_bounds(&*obj)?;
                let (from, high) = (f64::from(bounds.y()), f64::from(bounds.height()));
                spans.push((from, from + high));
                Some(from + high / 2.0)
            };
            let beads = self.beads.borrow();
            let sides = self.sides.borrow();
            let mut places = vec![Place { y: 0.0, hue: above, side: true }];
            if let Some(y) = self.beginning.borrow().as_ref().and_then(|(_, picture)| middle(picture)) {
                places.push(Place { y, hue: above, side: true });
            }
            for bead in beads.iter() {
                if let Some(y) = middle(&bead.widget) {
                    places.push(Place { y, hue: bead.hue, side: sides.get(&bead.key).copied().unwrap_or(true) });
                }
            }
            self.spans.replace(spans);
            let side = places.last().is_none_or(|last| !last.side);
            places.push(Place { y: f64::from(height), hue: below, side });
            if *self.places.borrow() != places {
                self.drawn.replace(vec![None; places.len()]);
                self.places.replace(places);
                obj.queue_draw();
            }
        }

        /// Where there's room for a small picture right after the end of a
        /// message: between what's on the line there.
        fn free_place(&self, end: f64, half: f64) -> f64 {
            let wanted = end + f64::from(px(6));
            let gap = f64::from(px(2));
            let spans = self.spans.borrow();
            let next = spans.partition_point(|(from, _)| *from < end - half);
            let above = next.checked_sub(1).map_or(0.0, |at| spans[at].1 + gap + half);
            let below = spans.get(next).map_or(f64::MAX, |span| span.0 - gap - half);
            // Where there isn't, in the middle.
            if above > below { (above + below) / 2.0 } else { wanted.min(below).max(above) }
        }

        /// Whether that height can be seen.
        fn in_sight(&self, y: f64) -> bool {
            let view = self.view.borrow();
            view.as_ref().is_none_or(|view| (view.value()..view.value() + view.page_size()).contains(&y))
        }

        fn place_marks(&self) {
            let obj = self.obj();
            let now = obj.frame_clock().map_or(0, |clock| clock.frame_time());
            let half = f64::from(px(READER)) / 2.0;
            // Right under what shows a message.
            let under = |row: &glib::WeakRef<gtk::Widget>| {
                let row = row.upgrade().filter(|row| row.parent().is_some())?;
                let bounds = row.compute_bounds(&*obj)?;
                Some((self.free_place(f64::from(bounds.y() + bounds.height()), half) - half, row))
            };
            let mut on: HashMap<gtk::Widget, i32> = HashMap::new();
            let mut marks = self.marks.borrow_mut();
            marks.sort_by_key(|mark| mark.order);
            let mut sets_off = false;
            for mark in marks.iter_mut() {
                let Some((goal, row)) = under(&mark.row) else {
                    mark.face.set_child_visible(false);
                    mark.moving = None;
                    continue;
                };
                let before = on.entry(row).or_default();
                let place = *before;
                *before += 1;
                let x = f64::from(px(LINE)) - half + f64::from(place * px(11));
                let mut y = goal;
                if let Some((since, from)) = mark.moving.take()
                    && let Some((from_y, _)) = under(&from)
                    && (since.is_some() || self.in_sight(from_y))
                {
                    sets_off |= since.is_none();
                    let since = since.unwrap_or(now);
                    let gone = ((now - since) as f64 / MOVING as f64).clamp(0.0, 1.0);
                    y = goal - (goal - from_y) * (1.0 - gone).powi(3);
                    mark.moving = Some((Some(since), from));
                }
                // Beyond a few it would be over the words.
                mark.face.set_child_visible(place < 8);
                let _ = mark.face.measure(gtk::Orientation::Horizontal, -1);
                let there = gsk::Transform::new().translate(&point(x as f32, y as f32));
                mark.face.allocate(px(READER), px(READER), -1, Some(there));
            }
            if sets_off {
                // Not from inside of this.
                glib::idle_add_local_once(glib::clone!(
                    #[weak]
                    obj,
                    move || obj.run()
                ));
            }
        }

        /// The piece from one place to the next, as far as it's between
        /// `from` and `to`. It bends `aside` that far in its middle.
        fn piece(
            (a, b): (Place, Place),
            (from, to): (f64, f64),
            aside: f64,
            trembles: Option<f64>,
        ) -> ([Point; 4], Ink) {
            let x = f64::from(px(LINE));
            let long = to - from;
            let (upper, lower) = match trembles {
                Some(aside) => (aside, -aside * 0.6),
                None => (aside * 1.33, aside * 1.33),
            };
            let curve = [(x, from), (x + upper, from + long * 0.3), (x + lower, to - long * 0.3), (x, to)];
            (curve, Ink::between(((x, a.y), a.hue.line()), ((x, b.y), b.hue.line())))
        }

        fn draw_line(&self, snapshot: &gtk::Snapshot) {
            if !super::super::has_lines() {
                return;
            }
            let obj = self.obj();
            let places = self.places.borrow();
            let mut drawn = self.drawn.borrow_mut();
            let height = f64::from(obj.height());
            let (top, bottom) = match self.view.borrow().as_ref() {
                Some(view) if view.page_size() > 0.0 => (view.value(), (view.value() + view.page_size()).min(height)),
                _ => (0.0, height),
            };
            let now = obj.frame_clock().map_or(0, |clock| clock.frame_time());
            let waves = self.waves.borrow();
            let trembling = self.trembling.borrow().is_some();
            let thick = f64::from(THICK * px(100) as f32 / 100.0);
            let mut moving = Moving::default();
            for (at, pair) in places.windows(2).enumerate() {
                let (a, b) = (pair[0], pair[1]);
                if b.y < top - 20.0 || a.y > bottom + 20.0 || b.y - a.y < 1.0 {
                    continue;
                }
                let long = b.y - a.y;
                let side = if b.side { 1.0 } else { -1.0 };
                // It goes through the same place at the edges of what can be
                // seen: that's where the pieces outside of it begin.
                let from = if top > a.y + 2.0 && top < b.y - 2.0 { top } else { a.y };
                let to = if bottom > a.y + 2.0 && bottom < b.y - 2.0 { bottom } else { b.y };
                let long_here = to - from;
                let mut aside = side * (long_here * 0.055).min(6.5) * f64::from(px(100)) / 100.0;
                let middle = (from + to) / 2.0;
                let mut still = true;
                for wave in waves.iter() {
                    let way = if wave.from_above { middle - top } else { height - middle };
                    let since = (now - wave.since) as f64 / 1e6 - way.abs() / 1700.0;
                    if (0.0..1.6).contains(&since) {
                        let swing = (-since * 4.4).exp() * (since * 27.0).sin();
                        aside += wave.power * swing * side * (long_here / 60.0).min(1.0);
                        still = false;
                    }
                }
                let last = at + 2 == places.len();
                let trembles = (trembling && last).then(|| aside + (now as f64 / 90_000.0).sin() * 2.6);
                if still && trembles.is_none() && long_here == long {
                    let node = drawn[at].get_or_insert_with(|| {
                        let (curve, ink) = Self::piece((a, b), (a.y, b.y), aside, None);
                        lasting_line(curve, thick, ink).unwrap_or_else(|| gsk::ContainerNode::new(&[]).upcast())
                    });
                    snapshot.append_node(&*node);
                } else {
                    let (curve, ink) = Self::piece((a, b), (from, to), aside, trembles);
                    moving.line(along(curve), thick, ink);
                }
            }
            moving.show(&*obj, snapshot);
        }
    }

    impl WidgetImpl for Thread {
        fn map(&self) {
            self.parent_map();
            self.since.set(glib::monotonic_time());
        }

        fn request_mode(&self) -> gtk::SizeRequestMode {
            gtk::SizeRequestMode::HeightForWidth
        }

        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            let (mut least, mut natural) = (0, 0);
            for part in self.parts() {
                if orientation == gtk::Orientation::Horizontal {
                    let (minimum, wanted, ..) = part.measure(orientation, -1);
                    least = least.max(minimum);
                    natural = natural.max(wanted.min(px(WIDEST)).max(minimum));
                } else {
                    let width = if for_size < 0 { -1 } else { for_size.min(px(WIDEST)) };
                    let (minimum, wanted, ..) = part.measure(orientation, width);
                    least += minimum;
                    natural += wanted;
                }
            }
            (least, natural, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, _baseline: i32) {
            let width = width.min(px(WIDEST));
            let parts: Vec<_> = self.parts().collect();
            let high = |part: &gtk::Widget| part.measure(gtk::Orientation::Vertical, width).1;
            // Few messages are at the lower end, where they're written.
            let mut y = (height - parts.iter().map(high).sum::<i32>()).max(0) + self.under.get().round() as i32;
            for part in &parts {
                let tall = high(part);
                part.allocate(width, tall, -1, Some(gsk::Transform::new().translate(&point(0.0, y as f32))));
                y += tall;
            }
            self.look(height);
            self.place_marks();
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let obj = self.obj();
            self.draw_line(snapshot);
            for part in self.parts() {
                obj.snapshot_child(&part, snapshot);
            }
            for mark in self.marks.borrow().iter() {
                obj.snapshot_child(&mark.face, snapshot);
            }
        }
    }

    thread_local! {
        /// Three turns of the line round itself.
        static WRAPS: gsk::Path = {
            let wraps = gsk::PathBuilder::new();
            for y in [-5.5, 0.0, 5.5] {
                wraps.move_to(-3.4, y + 0.8);
                wraps.line_to(3.4, y - 0.8);
            }
            wraps.to_path()
        };
    }

    #[derive(Default)]
    pub struct Piece {
        pub(super) shape: Cell<Shape>,
        pub hue: Cell<Option<Hue>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Piece {
        const NAME: &'static str = "TetherPiece";
        type Type = super::Piece;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Piece {}

    impl WidgetImpl for Piece {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let obj = self.obj();
            let Some(hue) = self.hue.get() else { return };
            let (width, height) = (obj.width() as f32, obj.height() as f32);
            let colour = hue.line();
            let zoom = px(100) as f32 / 100.0;
            let thick = THICK * zoom;
            match self.shape.get() {
                Shape::Straight if !super::super::has_lines() => {}
                Shape::Straight => {
                    let area = graphene::Rect::new((width - thick) / 2.0, 0.0, thick, height);
                    snapshot.append_color(&colour, &area);
                }
                Shape::Wound => {
                    snapshot.save();
                    snapshot.translate(&point(width / 2.0, height / 2.0));
                    snapshot.scale(zoom, zoom);
                    snapshot.append_color(&Shade::Ground.rgba(), &graphene::Rect::new(-2.5, -9.5, 5.0, 19.0));
                    WRAPS.with(|wraps| {
                        #[expect(clippy::disallowed_methods)]
                        snapshot.append_stroke(wraps, &stroke(4.3), &colour);
                    });
                    snapshot.restore();
                }
                Shape::Dot => {
                    let side = 9.0 * zoom;
                    let area = graphene::Rect::new((width - side) / 2.0, (height - side) / 2.0, side, side);
                    snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(area, side / 2.0));
                    snapshot.append_color(&colour, &area);
                    snapshot.pop();
                }
            }
        }
    }
}
