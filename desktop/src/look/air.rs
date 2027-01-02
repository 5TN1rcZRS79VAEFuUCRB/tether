//! What you send goes from where you've written or picked it to its place in
//! the chat. What flies is a copy, over the chat and over what's written in:
//! in the chat itself it only shows once it's there. The phones do the same.

use std::cell::{Cell, RefCell};

use gtk::{
    gdk, glib,
    graphene::{Point, Rect},
    gsk, pango,
    prelude::*,
    subclass::prelude::*,
};

use super::{GENTLY, Shade, Way, eased::strong};
use crate::zoom::px;

/// How long it takes until something looks as it does in the chat, and until
/// what doesn't fly is gone, in seconds.
const CHANGES: f32 = 0.14;
const FADES: f32 = 0.12;
/// How long what's only there now and then takes to come up.
const COMES: f32 = 0.1;
/// How long it takes until what's in its way is, and over how much of its way
/// that comes back.
const ASIDE: f32 = 0.08;
/// Nothing shows so close to words that go over it.
const CLEAR: i32 = 8;
/// So many frames may go by until its place has been drawn.
const PATIENCE: u32 = 6;
/// As round as photos and cards are in the chat, and what's picked over the
/// box.
pub const PHOTO: i32 = 13;
const CARD: i32 = 12;
pub const PICKED: i32 = 11;
/// Between the pages of an album.
const BESIDE: i32 = 8;

/// What of a message goes there by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    Words,
    /// What they answer.
    Answered,
    Pictures,
    /// Any other file, by its message.
    File(String),
}

/// Where something sets out from. All places are as seen from the air.
pub enum Start {
    Words(Words),
    /// All pictures and videos, which have one place, or another file.
    Picked(Vec<Tile>),
}

pub struct Words {
    /// Their upper left corner, and how high they are.
    pub at: Point,
    pub high: f32,
    lines: Vec<Line>,
    pub stands: Stands,
    /// How they look there, if they aren't only to come up on the way.
    pub before: Option<gsk::RenderNode>,
    /// In the chat they'll be written with the same letters.
    pub same: bool,
    /// They're much larger there.
    pub grow: Option<Small>,
    /// Where they show, if there's no room there for all of them.
    pub room: Option<Rect>,
}

impl Words {
    /// They only come up on the way from there.
    pub fn nowhere(at: Point) -> Self {
        let (before, grow, room) = (None, None, None);
        Self { at, high: 0.0, lines: Vec::new(), stands: Stands::First, before, same: false, grow, room }
    }

    /// Words that are written like this, with their upper left corner there.
    pub fn of(layout: &pango::Layout, colour: &gdk::RGBA, at: Point) -> Self {
        let (_, all) = layout.pixel_extents();
        let looks = gtk::Snapshot::new();
        looks.translate(&Point::new(at.x() - all.x() as f32, at.y() - all.y() as f32));
        looks.append_layout(layout, colour);
        Self { high: all.height() as f32, lines: lines_of(layout), before: looks.to_node(), ..Self::nowhere(at) }
    }
}

/// One line of words, seen from the upper end of all of them.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Line {
    /// With which of their letters it begins.
    begins: i32,
    top: f32,
    stands: f32,
    end: f32,
}

fn lines_of(layout: &pango::Layout) -> Vec<Line> {
    let (_, all) = layout.pixel_extents();
    let high = |y: i32| y as f32 / pango::SCALE as f32 - all.y() as f32;
    let (mut lines, mut iter) = (Vec::new(), layout.iter());
    loop {
        let (top, end) = iter.line_yrange();
        let begins = iter.line_readonly().map_or(0, |line| line.start_index());
        lines.push(Line { begins, top: high(top), stands: high(iter.baseline()), end: high(end) });
        if !iter.next_line() {
            return lines;
        }
    }
}

/// Which part of the words is where they set out from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stands {
    /// What their first line stands on.
    First,
    Middle,
    /// Below the last one.
    End,
}

impl Stands {
    /// How far that is below the upper end of these.
    fn down(self, lines: &[Line], high: f32) -> f32 {
        match self {
            Self::First => lines.first().map_or(0.0, |line| line.stands),
            Self::Middle => high / 2.0,
            Self::End => high,
        }
    }
}

/// How large words are where they're written.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Small {
    Wide(f32),
    /// Names in them are pictures in the chat.
    High(f32),
}

/// Something picked to send, as it's shown over the box.
pub struct Tile {
    /// All of it, and what's in view, as there can be more than there's room
    /// for side by side.
    pub all: Rect,
    pub shows: Rect,
    /// How it looks, as seen from its corner.
    pub looks: gsk::RenderNode,
    /// How large the picture on it is, if there's one.
    pub picture: Option<(f32, f32)>,
}

/// How that looks at the moment, as seen from its corner.
pub fn looks_of(widget: &impl IsA<gtk::Widget>) -> Option<gsk::RenderNode> {
    looked(&gtk::WidgetPaintable::new(Some(widget)))
}

/// What it looked like when it was drawn last. One that's made in time still
/// knows that after something has changed in the widget; GTK itself doesn't.
pub(super) fn looked(widget: &gtk::WidgetPaintable) -> Option<gsk::RenderNode> {
    let (image, widget) = (widget.current_image(), widget.widget()?);
    let snapshot = gtk::Snapshot::new();
    // The picture goes as far as its border does.
    snapshot.translate(&widget.compute_bounds(&widget)?.top_left());
    image.snapshot(&snapshot, image.intrinsic_width().into(), image.intrinsic_height().into());
    snapshot.to_node()
}

glib::wrapper! {
    /// A chat and what's written in. Over them flies what's sent.
    pub struct Air(ObjectSubclass<imp::Air>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Air {
    /// Nothing flies above the `list`. The `hint` is under the words where
    /// they set out: it doesn't come up through them. What they fly `past`
    /// isn't to be seen meanwhile.
    pub fn new(
        child: &impl IsA<gtk::Widget>,
        list: &impl IsA<gtk::Widget>,
        hint: &impl IsA<gtk::Widget>,
        past: &impl IsA<gtk::Widget>,
    ) -> Self {
        let air: Self = glib::Object::builder().property("overflow", gtk::Overflow::Hidden).build();
        child.as_ref().set_parent(&air);
        air.imp().list.set(Some(list.as_ref()));
        air.imp().hint.set(Some(hint.as_ref()));
        air.imp().past.set(Some(past.as_ref()));
        air
    }

    /// The first of these that's there gets the keyboard when what had it
    /// disappears. GTK would only look further on, and then from the window's
    /// first button on: Return on that one leaves the chat.
    pub fn keyboard_goes_to(&self, these: &[&gtk::Widget]) {
        *self.imp().takes.borrow_mut() = these.iter().map(|one| one.downgrade()).collect();
    }

    /// This has just been sent, as the messages with these ids. It stays where
    /// it was until it's in the chat.
    pub fn send(&self, ids: Vec<String>, pieces: Vec<(What, Start)>) {
        if pieces.is_empty() {
            return;
        }
        let pieces = pieces.into_iter().map(|(what, start)| Piece::new(what, start)).collect();
        self.imp().hops.borrow_mut().push(Hop { ids, pieces, ..Hop::default() });
        self.goes();
    }

    /// Something of that message is on its way.
    pub fn carries(&self, id: &str) -> bool {
        self.imp().hops.borrow().iter().any(|hop| hop.is_of(id))
    }

    /// What's `shown` of that message in the chat, to be put there. If it's
    /// yet to come it only shows once it has. `words`: they're in this label.
    pub fn place(&self, id: &str, what: &What, shown: gtk::Widget, words: Option<&gtk::Label>) -> gtk::Widget {
        let hops = self.imp().hops.borrow();
        let mut pieces = hops.iter().filter(|hop| hop.is_of(id)).flat_map(|hop| &hop.pieces);
        let Some(piece) = pieces.find(|piece| piece.what == *what) else { return shown };
        let place = Lands::new(&shown, words);
        piece.place.set(Some(&place));
        place.upcast()
    }

    /// All of that message, if some of it is on its way. What doesn't fly
    /// comes up there meanwhile.
    pub fn brings(&self, id: &str, message: &impl IsA<gtk::Widget>) -> bool {
        let mut hops = self.imp().hops.borrow_mut();
        let Some(hop) = hops.iter_mut().find(|hop| hop.is_of(id)) else { return false };
        message.set_opacity(hop.rest().into());
        hop.messages.push(message.as_ref().downgrade());
        true
    }

    /// Whatever isn't in the chat by now doesn't fly there: it's gone from
    /// where it was, but not from one frame to the next.
    pub fn give_up(&self) {
        let given_up: Vec<Hop> = self.imp().hops.borrow_mut().extract_if(.., |hop| !hop.is_placed()).collect();
        for piece in given_up.into_iter().flat_map(|hop| hop.pieces) {
            self.imp().fading.borrow_mut().push(Fading { piece, gone: 0.0 });
        }
    }

    /// These don't fly. They aren't just gone, though.
    pub fn fade(&self, pieces: Vec<(What, Start)>) {
        let pieces = pieces.into_iter().map(|(what, start)| Fading { piece: Piece::new(what, start), gone: 0.0 });
        self.imp().fading.borrow_mut().extend(pieces);
        self.goes();
    }

    /// There, or not any more, and neither from one frame to the next. It may
    /// be somewhere else the next time: it doesn't get in the way of itself.
    pub fn show(&self, widget: &impl IsA<gtk::Widget>, shown: bool) {
        let (imp, widget) = (self.imp(), widget.as_ref());
        if widget.get_visible() == shown {
            return;
        }
        let moves = self.is_mapped() && self.settings().is_gtk_enable_animations();
        if !shown && moves {
            self.leave(widget);
        }
        if shown && !imp.shows.borrow().iter().any(|one| one.widget().as_ref() == Some(widget)) {
            imp.shows.borrow_mut().push(gtk::WidgetPaintable::new(Some(widget)));
        }
        imp.coming.borrow_mut().retain(|(one, _)| one.upgrade().is_some_and(|one| one != *widget));
        widget.set_opacity(if shown && moves { 0.0 } else { 1.0 });
        widget.set_visible(shown);
        if shown && moves {
            imp.coming.borrow_mut().push((widget.downgrade(), 0.0));
            self.goes();
        }
    }

    /// This is about to be gone from where it is. What it looks like stays there
    /// and fades.
    pub fn leave(&self, widget: &impl IsA<gtk::Widget>) {
        if !self.is_mapped() || !self.settings().is_gtk_enable_animations() {
            return;
        }
        let shows =
            self.imp().shows.borrow().iter().find(|one| one.widget().as_ref() == Some(widget.as_ref())).cloned();
        let looks = shows.map_or_else(|| looks_of(widget), |shows| looked(&shows));
        if let (Some(looks), Some(at)) = (looks, widget.compute_point(self, &Point::zero())) {
            self.imp().leaving.borrow_mut().push(Leaving { looks, at, gone: 0.0 });
            self.goes();
        }
    }

    /// Something else is written now where words were still waiting: they'll be
    /// in the chat without having flown there.
    pub fn overwritten(&self) {
        self.imp().hops.borrow_mut().retain_mut(|hop| {
            if !hop.is_placed() {
                hop.pieces.retain(|piece| piece.what != What::Words);
            }
            !hop.pieces.is_empty()
        });
        self.queue_draw();
    }

    fn goes(&self) {
        let imp = self.imp();
        imp.make_way();
        self.queue_draw();
        if imp.ticking.borrow().is_some() {
            return;
        }
        imp.last.set(None);
        let ticking = self.add_tick_callback(|air, clock| air.imp().tick(clock.frame_time()));
        imp.ticking.replace(Some(ticking));
    }
}

/// Something that isn't there any more, as it was where it was.
struct Leaving {
    looks: gsk::RenderNode,
    at: Point,
    gone: f32,
}

glib::wrapper! {
    /// Where a part of a message belongs. It only shows once it's here.
    pub struct Lands(ObjectSubclass<imp::Lands>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Lands {
    fn new(shown: &gtk::Widget, words: Option<&gtk::Label>) -> Self {
        let lands: Self = glib::Object::new();
        shown.set_parent(&lands);
        lands.imp().words.set(words);
        lands
    }

    fn arrive(&self) {
        self.imp().here.set(true);
        self.imp().looks.take();
        self.queue_draw();
    }

    /// Where it is in here: all of it, or its words, and the lines of those.
    fn inside(&self) -> Option<(Rect, Vec<Line>)> {
        let Some(label) = self.imp().words.upgrade() else {
            return Some((self.first_child()?.compute_bounds(self)?, Vec::new()));
        };
        let ((left, top), layout) = (label.layout_offsets(), label.layout());
        let (_, all) = layout.pixel_extents();
        let corner = Point::new((left + all.x()) as f32, (top + all.y()) as f32);
        let corner = label.compute_point(self, &corner)?;
        let all = Rect::new(corner.x(), corner.y(), all.width() as f32, all.height() as f32);
        Some((all, lines_of(&layout)))
    }
}

/// A part of a message.
struct Piece {
    what: What,
    start: Start,
    /// Where it belongs, once that's in the chat.
    place: glib::WeakRef<Lands>,
    /// Where it set out from, as seen from there. That's known once it has
    /// been drawn in both places.
    from: Cell<Option<(f32, f32)>>,
    /// How far it has to go.
    far: Cell<Option<f32>>,
    /// How far down words reach by now, as seen from the air.
    end: Cell<f32>,
}

/// One message on its way, or several that were sent together.
#[derive(Default)]
struct Hop {
    ids: Vec<String>,
    /// Each lies over the ones before.
    pieces: Vec<Piece>,
    /// All of what they belong to in the chat.
    messages: Vec<glib::WeakRef<gtk::Widget>>,
    /// How much of the way it still has to go, as a part of all of it; that's
    /// all of it until it has set out.
    way: Option<Way>,
    /// For how many seconds it has flown.
    flown: f32,
    waited: u32,
}

/// Something that doesn't fly.
struct Fading {
    piece: Piece,
    gone: f32,
}

fn mix(a: f32, b: f32, part: f32) -> f32 {
    a + (b - a) * part
}

/// How much there is to see of what's under words once so much of their way,
/// or of the time they fade in, has gone: it comes up between these two.
fn clear(gone: f32, (from, to): (f32, f32)) -> f32 {
    ((gone - from) / (to - from)).clamp(0.0, 1.0)
}

fn moved(rect: &Rect, x: f32, y: f32) -> Rect {
    Rect::new(rect.x() + x, rect.y() + y, rect.width(), rect.height())
}

impl Hop {
    fn is_of(&self, id: &str) -> bool {
        self.ids.iter().any(|own| own == id)
    }

    /// It's in the chat.
    fn is_placed(&self) -> bool {
        self.pieces.iter().any(|piece| piece.place.upgrade().is_some())
    }

    fn left(&self) -> f32 {
        self.way.map_or(1.0, |way| way.left as f32)
    }

    /// That much later. Is it there, or can't it get there?
    fn step(&mut self, seconds: f64) -> bool {
        let places: Vec<_> = self.pieces.iter().filter_map(|piece| Some((piece.place.upgrade()?, piece))).collect();
        if places.is_empty() {
            // What was in the chat isn't any more. Otherwise it's yet to be there.
            return self.way.is_some();
        }
        // It sets out from where it has been drawn once.
        let far = places.iter().try_fold(0.0, |most: f32, (_, piece)| Some(most.max(piece.far.get()?)));
        let Some(far) = far else {
            self.waited += 1;
            return self.waited > PATIENCE;
        };
        let way = self.way.get_or_insert(Way::new(1.0));
        way.go_on(GENTLY, seconds);
        self.flown += seconds as f32;
        way.left as f32 * far < 0.5 || places.iter().any(|(place, _)| !place.is_mapped())
    }

    /// How much there is to see of the rest of the message. While what flies is
    /// further up than where it belongs, the rest would come right through it.
    fn rest(&self) -> f32 {
        let above = self.pieces.iter().filter_map(|piece| piece.from.get()).fold(0.0, |most: f32, (_, y)| most.max(-y));
        let shows = strong((self.flown * 1e6) as i64) as f32;
        // Out of what isn't to be seen at all nothing is drawn that could fly.
        shows.min(1.0 - above * self.left() / px(CLEAR) as f32).max(1.0 / 255.0)
    }

    fn land(self) {
        self.messages.iter().filter_map(glib::WeakRef::upgrade).for_each(|message| message.set_opacity(1.0));
        self.pieces.iter().filter_map(|piece| piece.place.upgrade()).for_each(|place| place.arrive());
    }
}

impl Piece {
    fn new(what: What, start: Start) -> Self {
        let (place, from, far, end) = (glib::WeakRef::new(), Cell::default(), Cell::default(), Cell::default());
        Self { what, start, place, from, far, end }
    }

    /// Where it sets out from.
    fn draw_before(&self, snapshot: &gtk::Snapshot, strong: f32) {
        match &self.start {
            Start::Words(words) => {
                let Some(before) = &words.before else { return };
                if let Some(room) = &words.room {
                    snapshot.push_clip(room);
                }
                show(snapshot, before, strong);
                if words.room.is_some() {
                    snapshot.pop();
                }
            }
            Start::Picked(tiles) => {
                for tile in tiles.iter().filter(|tile| tile.shows.width() > 0.0) {
                    snapshot.push_clip(&tile.shows);
                    let whole = Rect::new(0.0, 0.0, tile.all.width(), tile.all.height());
                    open(snapshot, &tile.looks, &whole, &tile.all, px(PICKED) as f32, strong);
                    snapshot.pop();
                }
            }
        }
    }

    /// On the way to its place, which may move meanwhile.
    fn draw(&self, snapshot: &gtk::Snapshot, air: &Air, hop: &Hop) {
        let Some(place) = self.place.upgrade() else {
            // It isn't in the chat as such.
            return self.draw_before(snapshot, 1.0 - hop.flown / FADES);
        };
        let (Some(corner), Some((inside, lines))) = (place.compute_point(air, &Point::zero()), place.inside()) else {
            return;
        };
        let looks = place.imp().looks.borrow();
        let (looks, left) = (looks.as_ref(), hop.left());
        // The place may not have been drawn yet in the very first frame.
        let changed = if looks.is_some() { (hop.flown / CHANGES).min(1.0) } else { 0.0 };
        match &self.start {
            Start::Words(words) => {
                let there = moved(&inside, corner.x(), corner.y());
                let looks = looks.map(|looks| (looks, &corner));
                self.draw_words(snapshot, words, (&there, &lines), looks, (left, changed));
            }
            Start::Picked(tiles) => {
                let there = moved(&inside, corner.x(), corner.y());
                self.draw_picked(snapshot, tiles, &there, looks.map(|looks| (looks, &inside)), (left, changed));
            }
        }
    }

    /// Every line goes to where it is in the chat, where they're further apart.
    /// `looks`: how they do there, and from where that's seen.
    fn draw_words(
        &self,
        snapshot: &gtk::Snapshot,
        words: &Words,
        (there, lines): (&Rect, &[Line]),
        looks: Option<(&gsk::RenderNode, &Point)>,
        (left, changed): (f32, f32),
    ) {
        // How far below its upper end that is of them which goes straight there.
        let (from, to) = (words.stands.down(&words.lines, words.high), words.stands.down(lines, there.height()));
        let off = self.sets_out(|| (words.at.x() - there.x(), words.at.y() + from - there.y() - to));
        let now = (there.x() + off.0 * left, there.y() + to + off.1 * left);
        let alike = words.grow.is_none() && !lines.is_empty() && lines.len() == words.lines.len();
        let pairs = || words.lines.iter().zip(lines).filter(|_| alike);
        let apart = pairs().map(|(old, new)| ((old.stands - from) - (new.stands - to)).abs()).fold(0.0, f32::max);
        self.far.set(Some(off.0.hypot(off.1) + apart));
        // Where a line stands now.
        let line = |(old, new): (&Line, &Line)| now.1 + mix(new.stands - to, old.stands - from, left);
        let end = pairs().next_back().map(|(old, new)| line((old, new)) + new.end - new.stands);
        self.end.set(end.unwrap_or(now.1 + mix(there.height() - to, words.high - from, left)));
        // What there was no room for comes out on the way.
        if let Some(room) = words.room {
            let first = pairs().next().map_or(now.1 - to, |(old, new)| line((old, new)) - new.stands + new.top);
            snapshot.push_clip(&Rect::new(-FAR, mix(first, room.y(), left), 2.0 * FAR, 2.0 * FAR));
        }
        let begins = |lines: &[Line]| lines.iter().map(|line| line.begins).collect::<Vec<_>>();
        let same = words.same && begins(&words.lines) == begins(lines);
        let strong = if same && looks.is_some() { 1.0 } else { changed };
        if let Some((looks, corner)) = looks {
            // As it lies in its place.
            let (x, y) = (there.x() - corner.x(), there.y() - corner.y());
            let small = match words.grow {
                Some(Small::Wide(wide)) => wide / there.width().max(1.0),
                Some(Small::High(high)) => high / there.height().max(1.0),
                None => 1.0,
            };
            let scale = mix(1.0, small, left);
            let strips = pairs().map(|(old, new)| (y + new.top, y + new.end, line((old, new)) - y - new.stands));
            let strips: Vec<_> = strips.collect();
            snapshot.save();
            snapshot.translate(&Point::new(now.0, 0.0));
            if alike {
                snapshot.translate(&Point::new(-x, 0.0));
                show_lines(snapshot, looks, &strips, strong);
            } else {
                snapshot.translate(&Point::new(0.0, now.1));
                snapshot.scale(scale, scale);
                snapshot.translate(&Point::new(-x, -y - to));
                show(snapshot, looks, strong);
            }
            snapshot.restore();
        }
        if let Some(before) = &words.before {
            let y = words.at.y();
            let strips = pairs().map(|(old, new)| (y + old.top, y + old.end, line((old, new)) - y - old.stands));
            let strips: Vec<_> = strips.collect();
            snapshot.save();
            snapshot.translate(&Point::new(now.0 - words.at.x(), 0.0));
            if alike {
                show_lines(snapshot, before, &strips, 1.0 - strong);
            } else {
                snapshot.translate(&Point::new(0.0, now.1 - y - from));
                show(snapshot, before, 1.0 - strong);
            }
            snapshot.restore();
        }
        if words.room.is_some() {
            snapshot.pop();
        }
    }

    /// Where it set out from, as seen from its place: that's how it was in the
    /// first frame.
    fn sets_out(&self, from: impl FnOnce() -> (f32, f32)) -> (f32, f32) {
        let from = self.from.get().unwrap_or_else(from);
        self.from.set(Some(from));
        from
    }

    /// The chat shows the first of several pictures, and the others go along
    /// beside it, out of sight, as they come when one leafs through them. A
    /// file opens, from its corner, until all of its card shows.
    fn draw_picked(
        &self,
        snapshot: &gtk::Snapshot,
        tiles: &[Tile],
        there: &Rect,
        looks: Option<(&gsk::RenderNode, &Rect)>,
        (left, changed): (f32, f32),
    ) {
        let Some(first) = tiles.first() else { return };
        let off = self.sets_out(|| (first.all.x() - there.x(), first.all.y() - there.y()));
        let grows = (first.all.width() - there.width()).abs().max((first.all.height() - there.height()).abs());
        self.far.set(Some(off.0.hypot(off.1).max(grows)));
        // On the way from that tile to that far beside the first one's place.
        let now = |tile: &Tile, beside: f32| {
            let from = (off.0 + tile.all.x() - first.all.x(), off.1 + tile.all.y() - first.all.y());
            Rect::new(
                there.x() + mix(beside, from.0, left),
                there.y() + mix(0.0, from.1, left),
                mix(there.width(), tile.all.width(), left),
                mix(there.height(), tile.all.height(), left),
            )
        };
        let whole = |tile: &Tile| Rect::new(0.0, 0.0, tile.all.width(), tile.all.height());
        // Between these they showed. The others come out from behind that.
        let start = tiles.iter().map(|tile| tile.shows.x()).fold(there.x(), f32::min);
        let end = tiles.iter().map(|tile| tile.shows.x() + tile.shows.width()).fold(0.0, f32::max);
        snapshot.push_clip(&Rect::new(start, -FAR, FAR, 2.0 * FAR));
        let room = now(first, 0.0);
        if self.what == What::Pictures {
            let round = px(PHOTO) as f32;
            let end = mix(there.x() + there.width(), end, left);
            snapshot.push_clip(&Rect::new(start, -FAR, end - start, 2.0 * FAR));
            for (at, tile) in tiles.iter().enumerate().skip(1) {
                let room = now(tile, at as f32 * (there.width() + px(BESIDE) as f32));
                let scale = (room.width() / tile.all.width()).max(room.height() / tile.all.height());
                fill(snapshot, &tile.looks, &whole(tile), &room, round, 1.0, scale);
            }
            snapshot.pop();
            // Before, it was a square out of the middle, and that lies right
            // over the same part of it all the way.
            let picture = first.picture.unwrap_or((there.width(), there.height()));
            let larger = larger(first.all.width().min(first.all.height()), picture, (there.width(), there.height()));
            let scale = mix(1.0, larger, left);
            if let Some((looks, inside)) = looks {
                fill(snapshot, looks, inside, &room, round, 1.0, scale);
            }
            if first.picture.is_some() {
                fill(snapshot, &first.looks, &whole(first), &room, round, 1.0 - changed, scale / larger);
            } else {
                open(snapshot, &first.looks, &whole(first), &room, round, 1.0 - changed);
            }
        } else {
            let round = px(CARD) as f32;
            snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(room, round));
            snapshot.append_color(&Shade::Up.rgba(), &room);
            snapshot.pop();
            if let Some((looks, inside)) = looks {
                open(snapshot, looks, inside, &room, round, changed);
            }
            open(snapshot, &first.looks, &whole(first), &room, round, 1.0 - changed);
        }
        snapshot.pop();
    }
}

/// Lines of words, each between which heights it is in `looks`, and how much
/// further down it goes. The first and the last may reach out of those.
fn show_lines(snapshot: &gtk::Snapshot, looks: &gsk::RenderNode, lines: &[(f32, f32, f32)], strong: f32) {
    if strong <= 0.0 {
        return;
    }
    if strong < 1.0 {
        snapshot.push_opacity(f64::from(strong));
    }
    for (at, &(top, end, down)) in lines.iter().enumerate() {
        let top = if at == 0 { -FAR } else { top };
        let end = if at + 1 == lines.len() { FAR } else { end };
        snapshot.save();
        snapshot.translate(&Point::new(0.0, down));
        snapshot.push_clip(&Rect::new(-FAR, top, 2.0 * FAR, end - top));
        snapshot.append_node(looks);
        snapshot.pop();
        snapshot.restore();
    }
    if strong < 1.0 {
        snapshot.pop();
    }
}

/// Further than anything is away.
const FAR: f32 = 10_000.0;

/// How large a picture is on a tile that it fills, seen from where all of it
/// shows.
fn larger(tile: f32, (wide, high): (f32, f32), there: (f32, f32)) -> f32 {
    tile / wide.min(high).max(1.0) / (there.0 / wide.max(1.0)).min(there.1 / high.max(1.0)).max(1e-3)
}

fn show(snapshot: &gtk::Snapshot, looks: &gsk::RenderNode, strong: f32) {
    if strong <= 0.0 {
        return;
    }
    if strong < 1.0 {
        snapshot.push_opacity(f64::from(strong));
    }
    snapshot.append_node(looks);
    if strong < 1.0 {
        snapshot.pop();
    }
}

/// That much larger, its middle in the middle of that `room`, which it doesn't
/// go beyond, and which has round corners. `inside`: where it is in `looks`.
fn fill(
    snapshot: &gtk::Snapshot,
    looks: &gsk::RenderNode,
    inside: &Rect,
    room: &Rect,
    round: f32,
    strong: f32,
    scale: f32,
) {
    if strong <= 0.0 {
        return;
    }
    let middle = inside.center();
    snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(*room, round));
    snapshot.save();
    snapshot.translate(&room.center());
    snapshot.scale(scale, scale);
    snapshot.translate(&Point::new(-middle.x(), -middle.y()));
    show(snapshot, looks, strong);
    snapshot.restore();
    snapshot.pop();
}

/// As large as it is, from its upper left corner on, as far as that `room`
/// goes.
fn open(snapshot: &gtk::Snapshot, looks: &gsk::RenderNode, inside: &Rect, room: &Rect, round: f32, strong: f32) {
    if strong <= 0.0 {
        return;
    }
    snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(*room, round));
    snapshot.save();
    snapshot.translate(&Point::new(room.x() - inside.x(), room.y() - inside.y()));
    show(snapshot, looks, strong);
    snapshot.restore();
    snapshot.pop();
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Air {
        pub list: glib::WeakRef<gtk::Widget>,
        pub hint: glib::WeakRef<gtk::Widget>,
        pub past: glib::WeakRef<gtk::Widget>,
        /// What gets the keyboard.
        pub takes: RefCell<Vec<glib::WeakRef<gtk::Widget>>>,
        pub(super) hops: RefCell<Vec<Hop>>,
        pub(super) fading: RefCell<Vec<Fading>>,
        pub(super) leaving: RefCell<Vec<Leaving>>,
        /// What comes up, and how much of it has by now.
        pub(super) coming: RefCell<Vec<(glib::WeakRef<gtk::Widget>, f32)>>,
        /// What comes and goes.
        pub(super) shows: RefCell<Vec<gtk::WidgetPaintable>>,
        pub ticking: RefCell<Option<gtk::TickCallbackId>>,
        /// When the last frame was.
        pub last: Cell<Option<i64>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Air {
        const NAME: &'static str = "TetherAir";
        type Type = super::Air;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_layout_manager_type::<gtk::BinLayout>();
        }
    }

    impl ObjectImpl for Air {
        fn dispose(&self) {
            if let Some(ticking) = self.ticking.take() {
                ticking.remove();
            }
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Air {
        fn unmap(&self) {
            // Nobody sees it any more: it's all there.
            self.fading.take();
            self.leaving.take();
            self.come(f32::INFINITY);
            self.hops.take().into_iter().for_each(Hop::land);
            self.make_way();
            self.parent_unmap();
        }

        fn grab_focus(&self) -> bool {
            let takes: Vec<gtk::Widget> = self.takes.borrow().iter().filter_map(glib::WeakRef::upgrade).collect();
            takes.iter().any(|one| one.is_mapped() && one.grab_focus())
                || self.obj().first_child().is_some_and(|child| child.child_focus(gtk::DirectionType::TabForward))
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            // That's when what belongs in the chat says how it looks.
            self.parent_snapshot(snapshot);
            let (air, hops, fading) = (self.obj(), self.hops.borrow(), self.fading.borrow());
            let leaving = self.leaving.borrow();
            if hops.is_empty() && fading.is_empty() && leaving.is_empty() {
                return;
            }
            let top = self.list.upgrade().and_then(|list| list.compute_bounds(&*air)).map_or(0.0, |list| list.y());
            snapshot.push_clip(&Rect::new(0.0, top, air.width() as f32, air.height() as f32 - top));
            for one in &*leaving {
                snapshot.save();
                snapshot.translate(&one.at);
                show(snapshot, &one.looks, 1.0 - one.gone);
                snapshot.restore();
            }
            for one in &*fading {
                one.piece.draw_before(snapshot, 1.0 - one.gone);
            }
            for hop in &*hops {
                let placed = hop.is_placed();
                for piece in &hop.pieces {
                    if placed { piece.draw(snapshot, &air, hop) } else { piece.draw_before(snapshot, 1.0) }
                }
            }
            snapshot.pop();
        }
    }

    impl Air {
        pub fn tick(&self, now: i64) -> glib::ControlFlow {
            let seconds = self.last.replace(Some(now)).map_or(0.0, |last| (now - last) as f64 / 1e6);
            let there: Vec<Hop> = self.hops.borrow_mut().extract_if(.., |hop| hop.step(seconds)).collect();
            there.into_iter().for_each(Hop::land);
            self.fading.borrow_mut().retain_mut(|one| {
                one.gone += seconds as f32 / FADES;
                one.gone < 1.0
            });
            self.leaving.borrow_mut().retain_mut(|one| {
                one.gone += seconds as f32 / FADES;
                one.gone < 1.0
            });
            self.come(seconds as f32 / COMES);
            self.make_way();
            self.obj().queue_draw();
            let still = self.hops.borrow().len() + self.fading.borrow().len() + self.leaving.borrow().len();
            if still == 0 && self.coming.borrow().is_empty() {
                self.ticking.take();
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        }

        /// That much more there is to see of what comes up.
        fn come(&self, more: f32) {
            let mut coming = self.coming.take();
            coming.retain_mut(|(widget, shows)| {
                let Some(widget) = widget.upgrade() else { return false };
                *shows = (*shows + more).min(1.0);
                widget.set_opacity((*shows).into());
                *shows < 1.0
            });
            self.coming.borrow_mut().append(&mut coming);
        }

        /// There's as much to see of the hint as the words leave of it. What's
        /// on their way is gone before they get there, and comes back once
        /// they're past it.
        pub fn make_way(&self) {
            let is_words = |piece: &Piece| piece.what == What::Words;
            let hint =
                self.hint.upgrade().and_then(|hint| hint.compute_bounds(&*self.obj())).map_or(0.0, |hint| hint.y());
            let hops = self.hops.borrow();
            let words =
                hops.iter().filter_map(|hop| Some((hop.left(), hop.pieces.iter().find(|piece| is_words(piece))?)));
            let flying = words.map(|(left, piece)| {
                clear(1.0 - left, (0.4, 0.8)).min(clear(hint - piece.end.get(), (0.0, px(CLEAR) as f32)))
            });
            let fading = self.fading.borrow();
            let fading = fading.iter().filter(|one| is_words(&one.piece)).map(|one| clear(one.gone, (0.7, 1.0)));
            let aside = |hop: &Hop| (1.0 - hop.flown / ASIDE).max((0.1 - hop.left()) / ASIDE).clamp(0.0, 1.0);
            let shows = |what: &glib::WeakRef<gtk::Widget>, strong: f32| {
                if let Some(what) = what.upgrade().filter(|what| what.opacity() != f64::from(strong)) {
                    what.set_opacity(strong.into());
                }
            };
            shows(&self.hint, flying.chain(fading).fold(1.0, f32::min));
            shows(&self.past, hops.iter().map(aside).fold(1.0, f32::min));
            for hop in &*hops {
                hop.messages.iter().for_each(|message| shows(message, hop.rest()));
            }
        }
    }

    #[derive(Default)]
    pub struct Lands {
        pub words: glib::WeakRef<gtk::Label>,
        /// It has come.
        pub here: Cell<bool>,
        /// How it looks, while it doesn't show here.
        pub looks: RefCell<Option<gsk::RenderNode>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Lands {
        const NAME: &'static str = "TetherLands";
        type Type = super::Lands;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_layout_manager_type::<gtk::BinLayout>();
        }
    }

    impl ObjectImpl for Lands {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Lands {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            if self.here.get() {
                return self.parent_snapshot(snapshot);
            }
            let looks = gtk::Snapshot::new();
            self.parent_snapshot(&looks);
            self.looks.replace(looks.to_node());
        }
    }
}
