//! The line through a chat: from whoever it's with, through everybody who
//! wrote something, down to you. The messages stand beside it.

use adw::subclass::prelude::*;
use gtk::{gdk, glib, graphene, gsk, prelude::*};

use super::{
    Hue, STEP, Shade,
    colour::under,
    line::{Point, mix},
    moving::{Fine, Lasting, Moving},
    turns::{Kind, Place, Turns, home},
};
use crate::{pictures, zoom::px};

/// How far from the left the line is: the middle of the pictures on it.
pub const LINE: i32 = 38;
/// How thick it is.
const THICK: f32 = 3.5;
/// Messages wider than this would be hard to read.
const WIDEST: i32 = 900;
/// How big the pictures are of those who have read up to somewhere.
const READER: i32 = 16;
/// How long one of them takes to move on, in microseconds, and how long nobody
/// does after the chat was opened.
const MOVING: i64 = 450_000;
const SETTLES: i64 = 1_000_000;

/// What the line runs through: somebody's picture, a sign of something that
/// happened, or the mark over a new day.
#[derive(Debug, Clone)]
pub struct Bead {
    pub widget: gtk::Widget,
    pub hue: Hue,
    /// Somebody else's in the chat.
    pub other: Hue,
    pub kind: Kind,
}

/// One of them, where it is on the line.
#[derive(Debug, Clone)]
pub struct Strung {
    /// The same for the same message, however often that's drawn anew.
    pub key: String,
    pub bead: Bead,
    /// What the same person says right after that.
    pub more: Vec<gtk::Widget>,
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
        let moved = glib::clone!(
            #[weak(rename_to = thread)]
            self,
            move |_: &gtk::Adjustment| {
                thread.queue_draw();
                thread.imp().tell();
            }
        );
        view.connect_value_changed(moved.clone());
        view.connect_page_size_notify(moved);
        self.imp().view.replace(Some(view.clone()));
    }

    /// The pieces of the line over and under what can be seen of it: they go
    /// on in the colours it has there.
    pub fn leads(&self, over: &Piece, under: &Piece) {
        self.imp().beyond.replace(Some((over.downgrade(), under.downgrade())));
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
            self.imp().forget();
            self.queue_allocate();
        }
    }

    /// What it runs through, from the top down.
    pub fn set_beads(&self, beads: Vec<Strung>) {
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
        imp.trembles.set(trembles && super::moves(self) && super::has_lines());
        if !imp.trembles.get() || imp.trembling.borrow().is_some() {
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
                    let imp = thread.imp();
                    // Little by little, and it comes to rest like that.
                    let (power, goal) = (imp.power.get(), if imp.trembles.get() { 1.0 } else { 0.0 });
                    imp.power.set(power + (goal - power).clamp(-0.1, 0.1));
                    if thread.is_mapped() {
                        thread.queue_draw();
                    }
                    if imp.trembles.get() || power > 0.0 {
                        return glib::ControlFlow::Continue;
                    }
                    imp.trembling.take();
                    glib::ControlFlow::Break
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
    fn new(shape: Shape, colours: &[gdk::RGBA], width: i32, height: i32) -> Self {
        let piece: Self = glib::Object::new();
        piece.imp().shape.set(shape);
        piece.imp().colours.replace(colours.iter().map(|colour| (0.0, *colour)).collect());
        piece.set_size_request(px(width), px(height));
        piece.set_can_target(false);
        piece
    }

    /// Over or under a thread (see [`Thread::leads`]).
    pub fn straight() -> Self {
        Self::new(Shape::Straight, &[], 4, 0)
    }

    /// Each turn is in the next of these.
    pub fn wound(colours: &[gdk::RGBA; 3]) -> Self {
        Self::new(Shape::Wound, colours, 18, 20)
    }

    pub fn dot(hue: Hue) -> Self {
        Self::new(Shape::Dot, &[hue.line()], 18, 12)
    }

    /// What it goes through, each with how far down it is.
    fn set_colours(&self, colours: Vec<(f32, gdk::RGBA)>) {
        if *self.imp().colours.borrow() != colours {
            self.imp().colours.replace(colours);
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
        Fine, Hue, Kind, LINE, Lasting, MOVING, Moving, Place, Point, READER, Shade, Shape, Strung, THICK, Turns,
        WIDEST, home, mix, point, px, stroke, under,
    };
    use adw::subclass::prelude::*;
    use gtk::{gdk, glib, graphene, gsk, prelude::*};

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

    /// A piece from one place to the next, as it has been drawn.
    struct Drawn {
        turns: Turns,
        /// All of it, where it was in sight and nothing shook it.
        whole: Option<Lasting>,
    }

    #[derive(Default)]
    pub struct Thread {
        pub messages: RefCell<Option<gtk::Widget>>,
        /// All of it, and the picture in it that's on the line.
        pub beginning: RefCell<Option<(gtk::Widget, gtk::Widget)>>,
        pub beads: RefCell<Vec<Strung>>,
        pub sides: RefCell<HashMap<String, bool>>,
        pub ends: Cell<Option<(Hue, Hue)>>,
        pub view: RefCell<Option<gtk::Adjustment>>,
        pub waves: RefCell<Vec<Wave>>,
        pub ticking: RefCell<Option<gtk::TickCallbackId>>,
        /// Whether the last piece trembles, how much by now, and what makes it.
        pub trembles: Cell<bool>,
        pub power: Cell<f64>,
        pub trembling: RefCell<Option<glib::SourceId>>,
        pub marks: RefCell<Vec<Mark>>,
        /// When it was last opened.
        pub since: Cell<i64>,
        /// How far below their place the messages are.
        pub under: Cell<f64>,
        /// The pieces over and under what can be seen.
        pub beyond: RefCell<Option<(glib::WeakRef<super::Piece>, glib::WeakRef<super::Piece>)>>,
        /// Where the line passes something, from the top down, and where it
        /// ends.
        places: RefCell<Vec<Place>>,
        end: Cell<f64>,
        /// The pieces down to each of them, and the one down to the end.
        drawn: RefCell<Vec<Option<Drawn>>>,
        fine: Cell<Option<Fine>>,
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
            let spans = |widget: &gtk::Widget| {
                let bounds = widget.compute_bounds(&*obj)?;
                Some((f64::from(bounds.y()), f64::from(bounds.height())))
            };
            let mut places = Vec::new();
            if let Some((from, high)) = self.beginning.borrow().as_ref().and_then(|(_, picture)| spans(picture)) {
                let (y, half) = (from + high / 2.0, high / 2.0);
                places.push(Place {
                    y,
                    half,
                    hue: above,
                    other: below,
                    kind: Kind::Said,
                    right: true,
                    more: Vec::new(),
                });
            }
            let sides = self.sides.borrow();
            for Strung { key, bead, more } in self.beads.borrow().iter() {
                let Some((from, high)) = spans(&bead.widget) else { continue };
                places.push(Place {
                    y: from + high / 2.0,
                    half: high / 2.0,
                    hue: bead.hue,
                    other: bead.other,
                    kind: bead.kind,
                    right: sides.get(key).copied().unwrap_or(true),
                    more: more.iter().filter_map(|widget| Some(spans(widget)?.0)).collect(),
                });
            }
            let end = f64::from(height);
            let ends_there = self.end.replace(end) == end;
            let before = self.places.replace(places);
            let places = self.places.borrow();
            if *places != before || !ends_there {
                // What's above whatever changed stays as it is.
                let same = before.iter().zip(places.iter()).take_while(|(before, now)| before == now).count();
                let mut drawn = self.drawn.borrow_mut();
                drawn.truncate(same);
                drawn.resize_with(places.len() + 1, || None);
                obj.queue_draw();
            }
        }

        /// It's in other colours from now on.
        pub fn forget(&self) {
            self.drawn.borrow_mut().iter_mut().for_each(|piece| *piece = None);
            self.obj().queue_draw();
        }

        /// From where to where a piece goes, and whether it bends to the right.
        fn way(&self, at: usize) -> Option<(f64, f64, bool)> {
            let places = self.places.borrow();
            let before = at.checked_sub(1).and_then(|before| places.get(before));
            let from = before.map_or(0.0, |before| before.y);
            match places.get(at) {
                Some(place) => Some((from, place.y, place.right)),
                None if at == places.len() => Some((from, self.end.get(), before.is_none_or(|before| !before.right))),
                None => None,
            }
        }

        /// What colours it has.
        fn turns(&self, at: usize) -> Option<Turns> {
            let (above, mine) = self.ends.get()?;
            let places = self.places.borrow();
            let before = at.checked_sub(1).and_then(|before| places.get(before));
            let nobody =
                Place { y: 0.0, half: 0.0, hue: above, other: mine, kind: Kind::Said, right: true, more: Vec::new() };
            Some(match (before, places.get(at)) {
                (None, Some(first)) => Turns::down_to(first),
                (Some(before), Some(next)) => Turns::between(before, next),
                (before, None) => Turns::to_you(before.unwrap_or(&nobody), mine, self.end.get()),
            })
        }

        /// What can be seen of it.
        fn view(&self) -> (f64, f64) {
            let height = f64::from(self.obj().height());
            match self.view.borrow().as_ref() {
                Some(view) if view.page_size() > 0.0 => (view.value(), (view.value() + view.page_size()).min(height)),
                _ => (0.0, height),
            }
        }

        /// What the line is like at that height.
        fn colour_at(&self, y: f64) -> Option<gdk::RGBA> {
            let at = self.places.borrow().partition_point(|place| place.y < y);
            let mut drawn = self.drawn.borrow_mut();
            let piece = drawn.get_mut(at)?;
            if piece.is_none() {
                *piece = Some(Drawn { turns: self.turns(at)?, whole: None });
            }
            Some(piece.as_ref()?.turns.at(y))
        }

        /// Let the pieces over and under what can be seen go on from it.
        pub(super) fn tell(&self) {
            let Some((above, mine)) = self.ends.get() else { return };
            let beyond = self.beyond.borrow();
            let Some((over, below)) = beyond.as_ref() else { return };
            let (top, bottom) = self.view();
            if let (Some(over), Some(colour)) = (over.upgrade(), self.colour_at(top)) {
                over.set_colours(vec![(0.0, under(above)), (1.0, colour)]);
            }
            if let (Some(below), Some(colour)) = (below.upgrade(), self.colour_at(bottom)) {
                below.set_colours(home(colour, mine));
            }
        }

        /// Where there's room for a small picture right after the end of a
        /// message: between what's on the line there.
        fn free_place(&self, end: f64, half: f64) -> f64 {
            let wanted = end + f64::from(px(6));
            let gap = f64::from(px(2));
            let places = self.places.borrow();
            let next = places.partition_point(|place| place.y - place.half < end - half);
            let above = next.checked_sub(1).map_or(0.0, |at| places[at].y + places[at].half + gap + half);
            let below = places.get(next).map_or(f64::MAX, |place| place.y - place.half - gap - half);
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

        /// A piece from one height to another, `aside` that far in its middle.
        /// The closer to 1 an end of it is, the straighter it goes on there.
        fn bend((from, to): (f64, f64), aside: f64, (above, below): (f64, f64)) -> Vec<Point> {
            let x = f64::from(px(LINE));
            let count = ((to - from) / 5.0).clamp(8.0, 200.0) as usize;
            let on = (0..=count).map(|step| step as f64 / count as f64);
            on.map(|on| {
                let out = 4.0 * on * (1.0 - on);
                (x + aside * out * mix(1.0, out, mix(above, below, on)), mix(from, to, on))
            })
            .collect()
        }

        fn draw_line(&self, snapshot: &gtk::Snapshot) {
            if !super::super::has_lines() {
                return;
            }
            let obj = self.obj();
            let Some(fine) = Fine::of(&*obj) else { return };
            let mut drawn = self.drawn.borrow_mut();
            if self.fine.replace(Some(fine)) != Some(fine) {
                drawn.iter_mut().flatten().for_each(|piece| piece.whole = None);
            }
            let height = f64::from(obj.height());
            let (top, bottom) = self.view();
            let now = obj.frame_clock().map_or(0, |clock| clock.frame_time());
            let waves = self.waves.borrow();
            let trembling = self.power.get() * 2.6;
            let (x, zoom) = (f64::from(px(LINE)), f64::from(px(100)) / 100.0);
            let thick = f64::from(THICK) * zoom;
            let mut moving = Moving::default();
            let count = drawn.len();
            for (at, piece) in drawn.iter_mut().enumerate() {
                let Some((start, end, right)) = self.way(at) else { continue };
                if end < top - 20.0 || start > bottom + 20.0 || end - start < 1.0 {
                    // Nobody will look at what's far away for a while.
                    let page = bottom - top;
                    if let Some(piece) = piece.as_mut().filter(|_| end < top - page || start > bottom + page) {
                        piece.whole = None;
                    }
                    continue;
                }
                let long = end - start;
                let side = if right { 1.0 } else { -1.0 };
                // It goes through the same place at the edges of what can be
                // seen, straight down: that's where the pieces outside of it
                // are.
                let from = if top > start + 2.0 && top < end - 2.0 { top } else { start };
                let to = if bottom > start + 2.0 && bottom < end - 2.0 { bottom } else { end };
                let (first, last) = (at == 0, at + 1 == count);
                let past = |cut: f64| (cut / 40.0).min(1.0);
                let straight = (if first { 1.0 } else { past(from - start) }, if last { 1.0 } else { past(end - to) });
                let long_here = to - from;
                let mut aside = side * (long_here * 0.055).min(6.5) * zoom;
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
                if last && trembling > 0.0 {
                    aside += (now as f64 / 90_000.0).sin() * trembling;
                    still = false;
                }
                if piece.is_none() {
                    *piece = self.turns(at).map(|turns| Drawn { turns, whole: None });
                }
                let Some(Drawn { turns, whole }) = piece else { continue };
                let way = || Self::bend((from, to), aside, straight);
                if still && long_here == long {
                    if whole.is_none() {
                        *whole = Lasting::new(way(), thick, turns.ink(x, (from, to)), fine);
                    }
                    if let Some(whole) = whole {
                        whole.show(snapshot);
                    }
                } else {
                    moving.line(way(), thick, turns.ink(x, (from, to)));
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
            self.tell();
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
        static TURNS: [gsk::Path; 3] = [-5.5, 0.0, 5.5].map(|y| {
            let turn = gsk::PathBuilder::new();
            turn.move_to(-3.4, y + 0.8);
            turn.line_to(3.4, y - 0.8);
            turn.to_path()
        });
    }

    #[derive(Default)]
    pub struct Piece {
        pub(super) shape: Cell<Shape>,
        pub colours: RefCell<Vec<(f32, gdk::RGBA)>>,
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
            let colours = self.colours.borrow();
            let Some((_, colour)) = colours.first() else { return };
            let (width, height) = (obj.width() as f32, obj.height() as f32);
            let zoom = px(100) as f32 / 100.0;
            let thick = THICK * zoom;
            match self.shape.get() {
                Shape::Straight if !super::super::has_lines() => {}
                Shape::Straight => {
                    let area = graphene::Rect::new((width - thick) / 2.0, 0.0, thick, height);
                    let stops: Vec<_> = colours.iter().map(|(at, colour)| gsk::ColorStop::new(*at, *colour)).collect();
                    snapshot.append_linear_gradient(&area, &point(0.0, 0.0), &point(0.0, height), &stops);
                }
                Shape::Wound => {
                    snapshot.save();
                    snapshot.translate(&point(width / 2.0, height / 2.0));
                    snapshot.scale(zoom, zoom);
                    snapshot.append_color(&Shade::Ground.rgba(), &graphene::Rect::new(-2.5, -9.5, 5.0, 19.0));
                    TURNS.with(|turns| {
                        for (turn, (_, colour)) in turns.iter().zip(colours.iter()) {
                            #[expect(clippy::disallowed_methods)]
                            snapshot.append_stroke(turn, &stroke(4.3), colour);
                        }
                    });
                    snapshot.restore();
                }
                Shape::Dot => {
                    let side = 9.0 * zoom;
                    let area = graphene::Rect::new((width - side) / 2.0, (height - side) / 2.0, side, side);
                    snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(area, side / 2.0));
                    snapshot.append_color(colour, &area);
                    snapshot.pop();
                }
            }
        }
    }
}
