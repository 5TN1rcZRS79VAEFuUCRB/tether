//! Everybody on one line: pictures to click, or to pull at.

use std::{cell::RefCell, rc::Rc};

use gtk::{gdk, glib, graphene, gsk, prelude::*, subclass::prelude::*};

use super::{
    Hue, STEP, Shade,
    line::{Gliding, Line, Point, Rows, Seat, Tied},
    moves,
    moving::{Ink, Moving, around},
    pages::Whereabouts,
    ring,
};
use crate::{pictures, zoom::px};

/// How long they sway by themselves after somebody looked at them. All the
/// time would be nice to look at, but would keep the computer busy.
const SWAY: f64 = 14.0;

/// One on the line.
#[derive(Clone, PartialEq)]
pub struct Mate {
    pub id: String,
    pub name: String,
    /// Whose letters stand for a picture: not those of "You".
    pub letters: String,
    /// Under the name; empty for nothing.
    pub said: String,
    pub picture: Option<gdk::Texture>,
    pub hue: Hue,
    /// Not a person but room for one more: a circle of dots with a plus.
    pub room: bool,
}

struct Shown {
    mate: Mate,
    button: gtk::Button,
    /// None for the free place.
    avatar: Option<adw::Avatar>,
    tag: gtk::Box,
    name: gtk::Label,
    said: gtk::Label,
    /// What was drawn of them last, without what's under them.
    looks: RefCell<Option<gsk::RenderNode>>,
}

/// Somebody who was there until now, or whom there's no room for any more.
struct Gone {
    looks: gsk::RenderNode,
    at: Point,
    /// How much there is of them, from 1 to 0.
    left: f64,
}

/// How long it takes them to go, in seconds.
const GOES: f64 = 0.18;

/// From somebody's picture to the name under it.
const NAME_GAP: i32 = 9;

/// What a click on somebody does, with who it was.
type Clicked = Rc<dyn Fn(&str)>;

/// A label that hangs from the piece between two of them.
struct Hanging {
    button: gtk::Button,
    /// Whom it's about.
    people: Vec<String>,
    hue: Hue,
    /// How far it's let down, and whether it's pulled up again, for good.
    down: Gliding,
    goes: bool,
}

/// Where something that hangs at `x`, that high and that wide to each side,
/// covers none of the rings beside it. In the middle, where there's no room.
fn between_rings(x: f64, (top, bottom): (f64, f64), half: f64, rings: &[(Point, f64)]) -> f64 {
    let (mut least, mut most) = (f64::NEG_INFINITY, f64::INFINITY);
    for ((middle, height), radius) in rings {
        let off = (top - height).max(height - bottom).max(0.0);
        if off >= *radius {
            continue;
        }
        let reach = (radius * radius - off * off).sqrt() + half;
        if *middle < x {
            least = least.max(middle + reach);
        } else {
            most = most.min(middle - reach);
        }
    }
    if least > most { (least + most) / 2.0 } else { x.clamp(least, most) }
}

/// What somebody at rest takes up, with the name under them.
#[derive(Clone, Copy)]
struct Taken {
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
}

/// How low a label that size hangs from the line between two who sit side by
/// side, if there isn't room for it between them and their names: under those,
/// unless the others are in its way there.
fn under_names(pair: [Taken; 2], others: &[Taken], (wide, high): Point) -> Option<f64> {
    let [left, right] = if pair[0].left <= pair[1].left { pair } else { [pair[1], pair[0]] };
    let one_row = left.top < right.bottom && right.top < left.bottom;
    let gap = f64::from(px(6));
    if !one_row || right.left - left.right >= wide + gap * 2.0 {
        return None;
    }
    let (top, middle) = (left.bottom.max(right.bottom) + gap, (left.left + right.right) / 2.0);
    let covered = |other: &Taken| {
        other.left < middle + wide / 2.0
            && other.right > middle - wide / 2.0
            && other.top < top + high + gap
            && other.bottom > top
    };
    (!others.iter().any(covered)).then_some(top)
}

mod imp {
    use super::*;

    pub struct Rope {
        pub(super) line: RefCell<Line>,
        pub(super) shown: RefCell<Vec<Shown>>,
        pub(super) hanging: RefCell<Option<Hanging>>,
        pub(super) gone: RefCell<Vec<Gone>>,
        /// How wide each of them is, on the way to what they should be.
        pub(super) wide: std::cell::Cell<Gliding>,
        pub(super) wider: std::cell::Cell<f64>,
        pub ticking: RefCell<Option<gtk::TickCallbackId>>,
        pub last: std::cell::Cell<i64>,
        /// How long they've been swaying without anybody looking.
        pub alone: std::cell::Cell<f64>,
        pub pointer: std::cell::Cell<Option<Point>>,
        pub(super) clicked: RefCell<Option<Clicked>>,
        pub size: std::cell::Cell<(i32, i32)>,
        pub always: std::cell::Cell<usize>,
    }

    impl Default for Rope {
        fn default() -> Self {
            Self {
                line: RefCell::new(Line::new(f64::from(px(5)), 1.1, Shade::Ground.rgba())),
                shown: RefCell::default(),
                hanging: RefCell::default(),
                gone: RefCell::default(),
                wide: Default::default(),
                wider: Default::default(),
                ticking: RefCell::default(),
                last: Default::default(),
                alone: Default::default(),
                pointer: Default::default(),
                clicked: RefCell::default(),
                size: Default::default(),
                always: Default::default(),
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Rope {
        const NAME: &'static str = "TetherRope";
        type Type = super::Rope;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_css_name("rope");
            class.set_accessible_role(gtk::AccessibleRole::Group);
        }
    }

    impl ObjectImpl for Rope {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().listen();
        }

        fn dispose(&self) {
            if let Some(ticking) = self.ticking.take() {
                ticking.remove();
            }
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Rope {
        fn measure(&self, orientation: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            for shown in self.shown.borrow().iter() {
                shown.button.measure(orientation, -1);
                shown.tag.measure(orientation, -1);
            }
            if let Some(hanging) = self.hanging.borrow().as_ref() {
                hanging.button.measure(orientation, -1);
            }
            let least = px(if orientation == gtk::Orientation::Horizontal { 280 } else { 150 });
            (least, least, -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, _: i32) {
            if self.size.replace((width, height)) != (width, height) {
                self.obj().seat();
                self.obj().go_on();
            }
            self.place_children();
        }

        fn map(&self) {
            self.parent_map();
            self.obj().start();
        }

        fn unmap(&self) {
            self.parent_unmap();
            if let Some(ticking) = self.ticking.take() {
                ticking.remove();
            }
            self.settle();
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let obj = self.obj();
            let shown = self.shown.borrow();
            let there = || shown.iter().filter(|shown| shown.button.is_child_visible());
            for Gone { looks, at: (x, y), left } in self.gone.borrow().iter() {
                snapshot.save();
                snapshot.translate(&graphene::Point::new(*x as f32, *y as f32));
                snapshot.scale(*left as f32, *left as f32);
                snapshot.translate(&graphene::Point::new(-*x as f32, -*y as f32));
                snapshot.push_opacity(*left);
                snapshot.append_node(looks);
                snapshot.pop();
                snapshot.restore();
            }
            let mut moving = Moving::default();
            for shown in there() {
                let one = gtk::Snapshot::new();
                self.draw_ring(&one, &mut moving, &shown.mate);
                obj.snapshot_child(&shown.button, &one);
                let looks = one.to_node();
                if let Some(looks) = &looks {
                    snapshot.append_node(looks);
                }
                shown.looks.replace(looks);
            }
            self.line.borrow_mut().draw(&*obj, snapshot, moving);
            for shown in there() {
                obj.snapshot_child(&shown.tag, snapshot);
            }
            if let Some(Hanging { button, hue, down, .. }) = self.hanging.borrow().as_ref()
                && button.is_child_visible()
                && let Some((from, _, grown)) = self.hangs_from()
            {
                // To begin with it's only the point it hangs from, which grows.
                let thick = self.line.borrow().thick * (grown * down.at * 3.0).clamp(0.0, 1.0);
                let colour = hue.line();
                let area = button.compute_bounds(&*obj).unwrap_or(graphene::Rect::zero());
                let to = (f64::from(area.x() + area.width() / 2.0), f64::from(area.y() + 4.0));
                let mut moving = Moving::default();
                moving.line(vec![from, to], thick * 0.7, Ink::One(colour));
                moving.show(&*obj, snapshot);
                let round = (thick * 0.95) as f32;
                let dot = graphene::Rect::new(from.0 as f32 - round, from.1 as f32 - round, round * 2.0, round * 2.0);
                snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(dot, round));
                snapshot.append_color(&colour, &dot);
                snapshot.pop();
                obj.snapshot_child(button, snapshot);
            }
        }
    }

    impl Rope {
        /// Whether the label is being let down or pulled up.
        pub(super) fn label_moves(&self) -> bool {
            self.hanging.borrow().as_ref().is_some_and(|hanging| hanging.goes || hanging.down.at != 1.0)
        }

        /// Whether it isn't there yet, or not quite gone.
        pub(super) fn move_label(&self, passed: f64) -> bool {
            let busy = self.hanging.borrow_mut().as_mut().is_some_and(|hanging| {
                hanging.down.go_on(if hanging.goes { 0.0 } else { 1.0 }, 15.0, passed.min(0.03))
            });
            if !busy {
                self.settle_label();
            }
            busy
        }

        /// It hangs as it should, or is gone.
        pub(super) fn settle_label(&self) {
            let gone = self.hanging.borrow_mut().take_if(|hanging| {
                hanging.down = Gliding::from(1.0);
                hanging.goes
            });
            if let Some(gone) = gone {
                gone.button.unparent();
            }
        }

        /// Whether they aren't as wide yet as they'll be, or some aren't quite
        /// gone.
        pub(super) fn is_changing(&self) -> bool {
            self.wide.get().at != self.wider.get() || !self.gone.borrow().is_empty()
        }

        /// The same after that time.
        pub(super) fn change(&self, passed: f64) -> bool {
            let (mut wide, to) = (self.wide.get(), self.wider.get());
            self.wide.set(if wide.go_on(to, 18.0, passed.min(0.03)) { wide } else { Gliding::from(to) });
            self.gone.borrow_mut().retain_mut(|gone| {
                gone.left -= passed / GOES;
                gone.left > 0.0
            });
            self.is_changing()
        }

        pub(super) fn settle(&self) {
            self.wide.set(Gliding::from(self.wider.get()));
            self.gone.borrow_mut().clear();
        }

        /// They aren't there any more: they get smaller where they were.
        pub(super) fn let_go(&self, shown: &Shown) {
            let at = self.line.borrow().place(&shown.mate.id).map(|place| place.at);
            let seen = self.obj().is_mapped() && moves(&*self.obj());
            if let (true, Some(looks), Some(at)) = (seen, shown.looks.take(), at) {
                self.gone.borrow_mut().push(Gone { looks, at, left: 1.0 });
            }
        }

        /// The two the label hangs between: both of them it's about, or else
        /// one of them.
        fn hangs_between(&self) -> Option<(String, String)> {
            let hanging = self.hanging.borrow();
            let people = &hanging.as_ref()?.people;
            let is = |id: &String| u8::from(people.contains(id));
            let pairs = self.line.borrow().pairs();
            pairs.into_iter().rev().max_by_key(|(a, b)| is(a) + is(b)).filter(|(a, b)| is(a) + is(b) > 0)
        }

        /// The middle of the piece it hangs from.
        fn hangs_from(&self) -> Option<(Point, f64, f64)> {
            let (one, other) = self.hangs_between()?;
            self.line.borrow().between(&one, &other)
        }

        /// How low it hangs where there's no room right under the line.
        fn hangs_low(&self, size: Point) -> Option<f64> {
            let (one, other) = self.hangs_between()?;
            let (line, wide) = (self.line.borrow(), self.wide.get().at);
            let (mut pair, mut others) = (Vec::with_capacity(2), Vec::new());
            // They swing together: so does it.
            let mut moved = 0.0;
            for shown in self.shown.borrow().iter() {
                let id = &shown.mate.id;
                let (Some(seat), Some(place)) = (line.seat(id), line.place(id)) else { continue };
                let (_, name, ..) = shown.tag.measure(gtk::Orientation::Horizontal, -1);
                let (_, high, ..) = shown.tag.measure(gtk::Orientation::Vertical, name);
                let ((x, y), half) = (seat.at, (seat.width / 2.0).max(f64::from(name) / 2.0));
                let taken = Taken {
                    left: x - half,
                    right: x + half,
                    top: y - wide / 2.0,
                    bottom: y + wide / 2.0 + f64::from(px(NAME_GAP) + high),
                };
                if *id == one || *id == other {
                    pair.push(taken);
                    moved += (place.at.1 - y) / 2.0;
                } else {
                    others.push(taken);
                }
            }
            Some(under_names(pair.try_into().ok()?, &others, size)? + moved)
        }

        pub(super) fn place_children(&self) {
            let across = self.wide.get().at;
            for shown in self.shown.borrow().iter() {
                self.line.borrow_mut().set_size(&shown.mate.id, (across, across));
            }
            let line = self.line.borrow();
            let gap = f64::from(px(NAME_GAP));
            for shown in self.shown.borrow().iter() {
                let Some(place) = line.place(&shown.mate.id) else { continue };
                let (x, y) = place.at;
                // They're laid out as they'll be, and drawn as they are.
                let inside = |across: f64| (across - line.thick * 2.0 - f64::from(px(6))).max(1.0);
                let side = inside(place.width);
                let scale = (place.scale * inside(across) / side).max(0.001);
                let transform = gsk::Transform::new()
                    .translate(&graphene::Point::new(x as f32, y as f32))
                    .scale(scale as f32, scale as f32)
                    .translate(&graphene::Point::new(-side as f32 / 2.0, -side as f32 / 2.0));
                shown.button.measure(gtk::Orientation::Horizontal, -1);
                shown.button.allocate(side as i32, side as i32, -1, Some(transform));
                let (_, wide, ..) = shown.tag.measure(gtk::Orientation::Horizontal, -1);
                let (_, high, ..) = shown.tag.measure(gtk::Orientation::Vertical, wide);
                let at = graphene::Point::new((x - f64::from(wide) / 2.0) as f32, (y + across / 2.0 + gap) as f32);
                shown.tag.set_opacity(place.scale.clamp(0.0, 1.0));
                shown.tag.allocate(wide, high, -1, Some(gsk::Transform::new().translate(&at)));
            }
            drop(line);
            let from = self.hangs_from();
            if let Some(Hanging { button, down, .. }) = self.hanging.borrow().as_ref() {
                button.set_child_visible(from.is_some());
                let Some(((x, y), speed, grown)) = from else { return };
                let grown = grown * down.at.max(0.0);
                let (_, wide, ..) = button.measure(gtk::Orientation::Horizontal, -1);
                let (_, high, ..) = button.measure(gtk::Orientation::Vertical, wide);
                let room = f64::from(wide) / 2.0 + 8.0;
                let low = self.hangs_low((f64::from(wide), f64::from(high))).unwrap_or(y + f64::from(px(14)));
                let y = y + (low - y) * grown;
                let line = self.line.borrow();
                let shown = self.shown.borrow();
                let rings = shown.iter().filter_map(|shown| line.place(&shown.mate.id));
                let rings: Vec<_> = rings.map(|place| (place.at, across / 2.0 + line.thick)).collect();
                let x = between_rings(x, (y, y + f64::from(high)), f64::from(wide) / 2.0, &rings);
                let x = x.clamp(room, (f64::from(self.size.get().0) - room).max(room));
                let turn = (-speed * 0.0011).clamp(-0.3, 0.3).to_degrees();
                let transform = gsk::Transform::new()
                    .translate(&graphene::Point::new(x as f32, y as f32))
                    .rotate(turn as f32)
                    .scale(grown.max(0.001) as f32, grown.max(0.001) as f32)
                    .translate(&graphene::Point::new(-wide as f32 / 2.0, 0.0));
                button.allocate(wide, high, -1, Some(transform));
            }
        }

        fn draw_ring(&self, snapshot: &gtk::Snapshot, moving: &mut Moving, mate: &Mate) {
            let line = self.line.borrow();
            let Some(place) = line.place(&mate.id) else { return };
            let across = self.wide.get().at * place.scale;
            if mate.room {
                let (thick, half) = (f64::from(px(2)), (across / 2.0 - 1.0).max(0.0));
                let circle = around((place.at.0 - half, place.at.1 - half), (half * 2.0, half * 2.0), half);
                // As many at every size it has on its way.
                let dashes = ((f64::from(px(6)) - thick) * place.scale, (f64::from(px(5)) + thick) * place.scale);
                moving.dashes(&circle, dashes, thick, Ink::One(Shade::Faint.rgba()));
                return;
            }
            // Whoever talks has a shine around them.
            if place.loud > 0.01 {
                ring::shine(snapshot, mate.hue, place.at, across + place.loud * f64::from(px(9)) * 2.0);
            }
            ring::round(snapshot, mate.hue, place.at, across, line.thick * place.scale, Shade::Ground.rgba());
        }
    }
}

glib::wrapper! {
    pub struct Rope(ObjectSubclass<imp::Rope>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for Rope {
    fn default() -> Self {
        glib::Object::builder()
            .property("hexpand", true)
            .property("vexpand", true)
            .property("overflow", gtk::Overflow::Hidden)
            .build()
    }
}

impl Rope {
    /// What a click on somebody does.
    pub fn connect_clicked(&self, clicked: impl Fn(&str) + 'static) {
        self.imp().clicked.replace(Some(Rc::new(clicked)));
    }

    /// Who's on it now, in their order. Where there isn't room for all, some
    /// are left out before the last `always`.
    pub fn set(&self, mates: Vec<Mate>, always: usize) {
        let imp = self.imp();
        imp.always.set(always);
        let mut before = imp.shown.take();
        let mut now = Vec::with_capacity(mates.len());
        let mut last: Option<gtk::Widget> = None;
        for mate in mates {
            let known = before.iter().position(|shown| shown.mate.id == mate.id).map(|at| before.swap_remove(at));
            let shown = match known {
                Some(mut shown) => {
                    if shown.mate != mate {
                        shown.fill(&mate);
                        shown.mate = mate;
                    }
                    shown
                }
                None => {
                    let shown = Shown::new(self, mate);
                    shown.button.set_parent(self);
                    shown.tag.set_parent(self);
                    shown
                }
            };
            // Tab goes from one to the next.
            shown.button.insert_after(self, last.as_ref());
            last = Some(shown.button.clone().upcast());
            now.push(shown);
        }
        for gone in before {
            imp.let_go(&gone);
            gone.button.unparent();
            gone.tag.unparent();
        }
        *imp.shown.borrow_mut() = now;
        self.seat();
        self.queue_allocate();
        self.start();
    }

    /// A label that hangs from the line where these people are, or none. It's
    /// let down from there, and pulled up again.
    pub fn hang(&self, label: Option<(gtk::Button, Vec<String>, Hue)>) {
        let imp = self.imp();
        if let Some((button, people, hue)) = label {
            let before = imp.hanging.take();
            if let Some(before) = &before {
                before.button.unparent();
            }
            // The same one only says something else now.
            let down = before.filter(|before| before.hue == hue).map(|before| before.down).unwrap_or_default();
            button.add_css_class("knot");
            button.set_parent(self);
            *imp.hanging.borrow_mut() = Some(Hanging { button, people, hue, down, goes: false });
        } else if let Some(hanging) = imp.hanging.borrow_mut().as_mut() {
            hanging.button.set_can_target(false);
            hanging.button.set_can_focus(false);
            hanging.goes = true;
        }
        if !self.is_mapped() || !moves(self) {
            imp.settle_label();
        }
        self.queue_allocate();
        self.start();
    }

    /// Where everybody belongs in the room there is.
    fn seat(&self) {
        let imp = self.imp();
        let (width, height) = imp.size.get();
        if width == 0 || height == 0 {
            return;
        }
        let size = (f64::from(width), f64::from(height));
        let (per, rows) = room(width, height);
        let all = imp.shown.borrow();
        let always = imp.always.get().min(all.len());
        let others = (per * rows).saturating_sub(always).min(all.len() - always);
        let mut shown = Vec::with_capacity(others + always);
        for (at, one) in all.iter().enumerate() {
            let there = at < others || at >= all.len() - always;
            if !there && one.button.is_child_visible() {
                imp.let_go(one);
            }
            one.button.set_child_visible(there);
            one.tag.set_child_visible(there);
            if there {
                shown.push(one);
            }
        }
        let narrow = width < px(560);
        let rows = Rows {
            per,
            side: f64::from(px(if narrow { 4 } else { 30 })),
            top: f64::from(px(4)),
            bottom: f64::from(px(6)),
            uneven: f64::from(px(if narrow { 5 } else { 12 })),
            row: f64::from(px(262)),
            ..Rows::default()
        };
        let ((wide, high), seats) = rows.seats(shown.len(), size);
        let part = if narrow { 0.62 } else { 0.56 };
        let across = f64::from(px(116)).min(wide * part).min((high - f64::from(px(50))) * 0.66).max(f64::from(px(40)));
        let across = across.round();
        let people: Vec<(Tied, Seat)> = shown
            .iter()
            .zip(seats)
            .map(|(shown, seat)| {
                let tied = Tied { id: shown.mate.id.clone(), hue: Some(shown.mate.hue), away: shown.mate.room };
                let at = (seat.at.0, seat.at.1 - f64::from(px(20)));
                (tied, Seat { at, width: across, ..seat })
            })
            .collect();
        for shown in &shown {
            shown.resize(across - f64::from(px(5)) * 2.0 - f64::from(px(6)));
        }
        let before = imp.wider.replace(across);
        if before == 0.0 || !self.is_mapped() || !moves(self) {
            imp.settle();
        }
        let from = people.first().map(|(_, seat)| ((f64::from(-px(12)), seat.at.1 - f64::from(px(26))), None));
        imp.line.borrow_mut().set(size, &people, from, None, !moves(self));
    }

    /// Something happened: sway again for a while.
    fn start(&self) {
        self.imp().alone.set(0.0);
        self.go_on();
    }

    /// Move, as long as there's something that does.
    fn go_on(&self) {
        let imp = self.imp();
        if !self.is_mapped() || imp.ticking.borrow().is_some() {
            return;
        }
        if !moves(self) {
            imp.line.borrow_mut().settle();
            imp.settle_label();
            imp.settle();
            self.queue_allocate();
            return;
        }
        imp.last.set(0);
        let ticking = self.add_tick_callback(|rope, clock| rope.tick(clock.frame_time()));
        imp.ticking.replace(Some(ticking));
    }

    fn tick(&self, now: i64) -> glib::ControlFlow {
        let imp = self.imp();
        if !moves(self) {
            // That was switched off just now.
            imp.line.borrow_mut().settle();
            imp.settle_label();
            imp.settle();
            imp.place_children();
            self.queue_draw();
            imp.ticking.take();
            return glib::ControlFlow::Break;
        }
        let last = imp.last.get();
        let quick = imp.line.borrow().is_quick() || imp.label_moves() || imp.is_changing();
        if last != 0 && now - last < STEP && !quick {
            return glib::ControlFlow::Continue;
        }
        imp.last.set(now);
        let passed = if last == 0 { 1.0 / 60.0 } else { (now - last) as f64 / 1e6 };
        let alone = imp.alone.get() + passed;
        imp.alone.set(alone);
        // The last seconds of it, less and less.
        let sway = ((SWAY - alone) / 5.0).clamp(0.0, 1.0);
        let moves = imp.line.borrow_mut().step(passed, sway * sway * (3.0 - 2.0 * sway));
        let busy = imp.move_label(passed) | imp.change(passed) | moves;
        imp.place_children();
        self.queue_draw();
        if busy {
            return glib::ControlFlow::Continue;
        }
        imp.ticking.take();
        glib::ControlFlow::Break
    }

    fn listen(&self) {
        // The pointer sets the line trembling, and who's under it stands out.
        let motion = gtk::EventControllerMotion::new();
        motion.connect_motion(glib::clone!(
            #[weak(rename_to = rope)]
            self,
            move |_, x, y| {
                let imp = rope.imp();
                let before = imp.pointer.replace(Some((x, y)));
                let under = rope.under(x, y);
                let mut line = imp.line.borrow_mut();
                let other = line.set_over(under.as_deref());
                if let Some(before) = before
                    && under.is_none()
                {
                    line.crossed(before, (x, y));
                }
                drop(line);
                // GTK also says so when something moved under a still pointer.
                if before != Some((x, y)) {
                    rope.start();
                } else if other {
                    rope.go_on();
                }
            }
        ));
        motion.connect_leave(glib::clone!(
            #[weak(rename_to = rope)]
            self,
            move |_| {
                rope.imp().pointer.set(None);
                rope.imp().line.borrow_mut().set_over(None);
                rope.start();
            }
        ));
        self.add_controller(motion);
        // Before the buttons: once somebody is pulled at, it's no click.
        let pull = gtk::GestureDrag::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        let held: Rc<RefCell<Option<(String, Point)>>> = Rc::default();
        pull.connect_drag_begin(glib::clone!(
            #[weak(rename_to = rope)]
            self,
            #[strong]
            held,
            move |_, x, y| {
                let under = rope.under(x, y).and_then(|id| {
                    let at = rope.imp().line.borrow().place(&id)?.at;
                    Some((id, (at.0 - x, at.1 - y)))
                });
                *held.borrow_mut() = under;
            }
        ));
        pull.connect_drag_update(glib::clone!(
            #[weak(rename_to = rope)]
            self,
            #[strong]
            held,
            move |pull, x, y| {
                let held = held.borrow();
                let (Some((id, off)), Some((from_x, from_y))) = (held.as_ref(), pull.start_point()) else { return };
                let claimed = pull
                    .current_sequence()
                    .is_some_and(|sequence| pull.sequence_state(&sequence) == gtk::EventSequenceState::Claimed);
                if !claimed && x.hypot(y) < 6.0 {
                    return;
                }
                pull.set_state(gtk::EventSequenceState::Claimed);
                rope.set_cursor_from_name(Some("grabbing"));
                rope.imp().line.borrow_mut().hold(id, Some((from_x + x + off.0, from_y + y + off.1)));
                rope.start();
            }
        ));
        let let_go = glib::clone!(
            #[weak(rename_to = rope)]
            self,
            #[strong]
            held,
            move || {
                if let Some((id, _)) = held.take() {
                    rope.imp().line.borrow_mut().hold(&id, None);
                    rope.set_cursor(None);
                    rope.start();
                }
            }
        );
        pull.connect_drag_end(glib::clone!(
            #[strong]
            let_go,
            move |_, _, _| let_go()
        ));
        pull.connect_cancel(move |_, _| let_go());
        self.add_controller(pull);
    }

    /// Where somebody is, on `other`.
    pub fn whereabouts(&self, id: &str, other: &impl IsA<gtk::Widget>) -> Option<Whereabouts> {
        let imp = self.imp();
        let shown = imp.shown.borrow();
        let one = shown.iter().find(|shown| shown.mate.id == id && shown.button.is_child_visible())?;
        let picture = one.button.compute_bounds(other)?;
        let line = imp.line.borrow();
        let place = line.place(id)?;
        let thick = line.thick * place.scale;
        let gap = (imp.wide.get().at * place.scale - f64::from(picture.width())) / 2.0 - thick;
        Some(Whereabouts { picture, thick, gap: gap.max(0.0) })
    }

    /// Who's there.
    fn under(&self, x: f64, y: f64) -> Option<String> {
        let (line, wide) = (self.imp().line.borrow(), self.imp().wide.get().at);
        self.imp().shown.borrow().iter().map(|shown| &shown.mate.id).find_map(|id| {
            let place = line.place(id)?;
            ((place.at.0 - x).hypot(place.at.1 - y) < wide / 2.0).then(|| id.clone())
        })
    }
}

/// How many beside each other, and how many rows, there's room for.
fn room(width: i32, height: i32) -> (usize, usize) {
    let per = match width {
        width if width < px(360) => 2,
        width if width < px(560) => 3,
        width if width < px(1240) => 4,
        width => usize::try_from(width / px(270)).unwrap_or(4),
    };
    let rows = usize::try_from(height / px(196)).unwrap_or(1).max(1);
    (per, rows)
}

impl Shown {
    fn new(rope: &Rope, mate: Mate) -> Self {
        let button = gtk::Button::builder().css_classes(["mate", "flat"]).overflow(gtk::Overflow::Hidden).build();
        let avatar = (!mate.room).then(|| pictures::avatar(80, &mate.letters, mate.picture.as_ref()));
        match &avatar {
            Some(avatar) => button.set_child(Some(avatar)),
            None => button.set_child(Some(&gtk::Image::from_icon_name("list-add-symbolic"))),
        }
        let name = gtk::Label::builder()
            .css_classes(["name"])
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .max_width_chars(16)
            .build();
        let said = gtk::Label::builder()
            .css_classes(["said"])
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .max_width_chars(20)
            .build();
        let tag = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(px(1))
            .css_classes(["tag"])
            .can_target(false)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build();
        if mate.room {
            tag.add_css_class("plain");
        }
        tag.append(&name);
        tag.append(&said);
        let id = mate.id.clone();
        button.connect_clicked(glib::clone!(
            #[weak]
            rope,
            move |_| {
                rope.imp().line.borrow_mut().pluck(&id, 260.0);
                rope.start();
                let clicked = rope.imp().clicked.borrow().clone();
                if let Some(clicked) = clicked {
                    clicked(&id);
                }
            }
        ));
        let shown = Self { mate: mate.clone(), button, avatar, tag, name, said, looks: RefCell::default() };
        shown.fill(&mate);
        shown
    }

    fn fill(&self, mate: &Mate) {
        super::wear(&self.button, mate.hue);
        super::wear(&self.tag, mate.hue);
        if let Some(avatar) = &self.avatar {
            avatar.set_text(Some(&mate.letters));
            crate::pictures::show(avatar, mate.picture.as_ref());
            super::wear(avatar, mate.hue);
        }
        self.name.set_label(&mate.name);
        if !mate.room {
            super::dye(&self.name, mate.hue, true);
        }
        self.said.set_label(&mate.said);
        self.said.set_visible(!mate.said.is_empty());
        let whole = if mate.said.is_empty() { mate.name.clone() } else { format!("{}, {}", mate.name, mate.said) };
        self.button.update_property(&[gtk::accessible::Property::Label(&whole)]);
    }

    fn resize(&self, side: f64) {
        match &self.avatar {
            Some(avatar) => avatar.set_size(side as i32),
            None => {
                self.button.set_size_request(side as i32, side as i32);
                if let Some(icon) = self.button.child().and_downcast::<gtk::Image>() {
                    icon.set_pixel_size((side * 0.3) as i32);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Taken, between_rings, px, under_names};

    #[test]
    fn a_label_hangs_beside_the_rings_not_over_them() {
        let rings = [((100.0, 100.0), 50.0), ((300.0, 130.0), 50.0)];
        // Room enough to both sides: right under the line.
        assert_eq!(between_rings(200.0, (150.0, 180.0), 30.0, &rings), 200.0);
        // As wide as the gap, and the right one hangs lower: more to the left.
        let x = between_rings(200.0, (140.0, 170.0), 60.0, &rings);
        assert!((190.0..200.0).contains(&x), "{x}");
        let right = 300.0 - (50.0_f64.powi(2) - 10.0_f64.powi(2)).sqrt();
        assert!(x + 60.0 <= right + 1e-9, "{x}");
        // Too wide for it: over both the same.
        let x = between_rings(200.0, (100.0, 130.0), 90.0, &rings);
        assert!((x - 200.0).abs() < 1.0, "{x}");
        // Under all of them, they don't matter.
        assert_eq!(between_rings(120.0, (190.0, 220.0), 60.0, &rings), 120.0);
    }

    #[test]
    fn a_label_hangs_under_the_names_where_there_is_no_room_beside_them() {
        let one = |x: f64, y: f64| Taken { left: x - 50.0, right: x + 50.0, top: y - 50.0, bottom: y + 80.0 };
        let (left, right) = (one(100.0, 100.0), one(300.0, 120.0));
        let gap = f64::from(px(6));
        // A hundred between them: that's enough for the first of these.
        let low = Some(200.0 + gap);
        for pair in [[left, right], [right, left]] {
            assert_eq!(under_names(pair, &[], (100.0 - gap * 2.0, 30.0)), None);
            assert_eq!(under_names(pair, &[], (101.0 - gap * 2.0, 30.0)), low);
        }
        // Somebody in the next row is under it: only that far away it's fine.
        let next = 200.0 + gap + 30.0 + gap + 50.0;
        assert_eq!(under_names([left, right], &[one(200.0, next - 1.0)], (150.0, 30.0)), None);
        assert_eq!(under_names([left, right], &[one(200.0, next)], (150.0, 30.0)), low);
        // To its sides they don't matter; nor do those above.
        let around = [one(0.0, 270.0), one(400.0, 270.0), one(200.0, 0.0)];
        assert_eq!(under_names([left, right], &around, (150.0, 30.0)), low);
        // Where the line turns to the next row, there are no names beside it.
        assert_eq!(under_names([left, one(100.0, 340.0)], &[], (150.0, 30.0)), None);
    }
}
