//! Emoji that people made themselves: what they look like, wherever one is
//! shown. All places that show the same one share its picture, so one that
//! moves is played once and does so in step.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    ops::Range,
    rc::Rc,
};

use gtk::{gdk, gio, glib, graphene, gsk, pango, prelude::*, subclass::prelude::*};
use tether_core::{Client, CustomEmoji, EmojiPicture, Offered, Reaction};

use crate::{look, moving, pictures, zoom::among_letters};

mod making;
mod panel;
mod yours;

pub use making::{make, save};
pub use panel::{Panel, drawn_until};
pub use yours::page;

/// As many as stay when nothing shows them any more: a message that's drawn
/// again has them at once then.
const KEPT: usize = 120;
/// About as large as the largest and the smallest are shown, in pixels at
/// 100 %.
const LONGEST: i32 = 56;
const SMALLEST: i32 = 19;
/// The most memory for one that moves. What needs more is read again each
/// time around.
const FRAMES: usize = 6_000_000;

/// What somebody reacts with: a usual emoji, or one that somebody made.
#[derive(Clone)]
pub struct Sign {
    pub text: String,
    pub custom: Option<CustomEmoji>,
}

impl Sign {
    pub fn usual(text: &str) -> Self {
        Self { text: text.to_owned(), custom: None }
    }

    /// What the core knows it by.
    pub fn id(&self) -> String {
        self.custom.as_ref().map_or_else(|| self.text.clone(), CustomEmoji::id)
    }
}

impl PartialEq for Sign {
    fn eq(&self, other: &Self) -> bool {
        // With or without the mark that makes it a picture it's the same one.
        let bare = |sign: &Self| sign.id().replace('\u{FE0F}', "");
        bare(self) == bare(other)
    }
}

impl From<&Reaction> for Sign {
    fn from(reaction: &Reaction) -> Self {
        Self { text: reaction.emoji.clone(), custom: reaction.custom.clone() }
    }
}

impl From<&Offered> for Sign {
    fn from(offered: &Offered) -> Self {
        Self { text: offered.text.clone(), custom: offered.custom.clone() }
    }
}

/// How one looks, in several sizes: see `pictures::halves`.
type Sizes = Vec<gdk::Texture>;
/// What's in a file: how it looks, or begins, and the file again if it moves.
type Read = (Sizes, Option<glib::Bytes>);

/// What's there of one.
#[derive(Default, Clone)]
enum Looks {
    #[default]
    Coming,
    Here(Sizes),
    /// It can't be had any more: its name has to do.
    Gone,
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Made {
        pub(super) looks: RefCell<Looks>,
        /// Its file, if it moves.
        pub(super) moves: RefCell<Option<glib::Bytes>>,
        pub(super) playing: Cell<bool>,
        /// As long as it has to be at least, in pixels.
        pub(super) longest: Cell<usize>,
        /// How many pixels of the monitor there are for one of the window's.
        pub(super) scale: Cell<f64>,
        /// Everything that shows it.
        pub(super) shown_by: RefCell<Vec<glib::WeakRef<gtk::Image>>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Made {
        const NAME: &'static str = "TetherEmoji";
        type Type = super::Made;
        type Interfaces = (gdk::Paintable,);
    }

    impl ObjectImpl for Made {}

    impl Made {
        fn size(&self) -> (i32, i32) {
            match &*self.looks.borrow() {
                Looks::Here(sizes) => sizes.first().map_or((0, 0), |picture| (picture.width(), picture.height())),
                _ => (0, 0),
            }
        }
    }

    impl PaintableImpl for Made {
        fn intrinsic_width(&self) -> i32 {
            self.size().0
        }

        fn intrinsic_height(&self) -> i32 {
            self.size().1
        }

        fn snapshot(&self, snapshot: &gdk::Snapshot, width: f64, height: f64) {
            let looks = self.looks.borrow();
            let (Some(snapshot), Looks::Here(sizes)) = (snapshot.downcast_ref::<gtk::Snapshot>(), &*looks) else {
                return;
            };
            // The smallest that needn't be stretched.
            let pixels = (width * self.scale.get()).round() as i32;
            let Some(picture) = sizes.iter().rfind(|size| size.width() >= pixels).or(sizes.first()) else { return };
            let area = graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
            snapshot.append_scaled_texture(picture, gsk::ScalingFilter::Linear, &area);
        }
    }

    #[derive(Default)]
    pub struct Said {
        pub(super) label: std::cell::OnceCell<gtk::Label>,
        pub(super) pieces: RefCell<Vec<Piece>>,
        pub(super) big: Cell<bool>,
        /// The size of letters the emoji fit to, as Pango counts.
        pub(super) letters: Cell<i32>,
        /// What's coloured in.
        pub(super) marks: RefCell<Option<pango::AttrList>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Said {
        const NAME: &'static str = "TetherSaid";
        type Type = super::Said;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_css_name("said");
            class.set_accessible_role(gtk::AccessibleRole::Presentation);
        }
    }

    impl ObjectImpl for Said {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl Said {
        pub(super) fn label(&self) -> &gtk::Label {
            self.label.get().expect("made with one")
        }
    }

    impl WidgetImpl for Said {
        fn request_mode(&self) -> gtk::SizeRequestMode {
            self.label().request_mode()
        }

        fn measure(&self, orientation: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            self.label().measure(orientation, for_size)
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            let label = self.label();
            label.allocate(width, height, baseline, None);
            let layout = label.layout();
            let (left, top) = label.layout_offsets();
            let pixels = |size: i32| size as f32 / pango::SCALE as f32;
            for piece in &*self.pieces.borrow() {
                let side = piece.picture.pixel_size();
                let place = layout.index_to_pos(piece.place.start as i32);
                // Backwards where the text goes from right to left.
                let from = place.x().min(place.x() + place.width());
                let x = left as f32 + pixels(from) + (pixels(place.width().abs()) - side as f32) / 2.0;
                let y = top as f32 + pixels(place.y()) + (pixels(place.height()) - side as f32) / 2.0;
                // GTK insists on being asked before.
                piece.picture.measure(gtk::Orientation::Horizontal, -1);
                let there = gsk::Transform::new().translate(&graphene::Point::new(x.round(), y.round()));
                piece.picture.allocate(side, side, -1, Some(there));
            }
            // Somebody wants larger letters since then.
            if self.letters.get() != self.obj().size_of_letters() {
                let said = self.obj().downgrade();
                glib::idle_add_local_once(move || {
                    if let Some(said) = said.upgrade() {
                        said.fit();
                    }
                });
            }
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let (said, drawn) = (self.obj(), gtk::Snapshot::new());
            said.snapshot_child(self.label(), &drawn);
            if let Some(words) = drawn.to_node().and_then(without_drawings) {
                snapshot.append_node(&words);
            }
            for piece in &*self.pieces.borrow() {
                said.snapshot_child(&piece.picture, snapshot);
            }
        }

        fn root(&self) {
            self.parent_root();
            // Only now it's known how large its letters are.
            self.obj().fit();
        }
    }
}

/// What a label draws, without what it draws for the letters that a picture
/// stands for: nothing, but on a canvas as large as all of the text for each
/// of them, which can fill the graphics card's memory.
fn without_drawings(node: gsk::RenderNode) -> Option<gsk::RenderNode> {
    let node = match node.downcast::<gsk::ContainerNode>() {
        Ok(all) => {
            let kept: Vec<_> = (0..all.n_children()).filter_map(|at| without_drawings(all.child(at))).collect();
            return (!kept.is_empty()).then(|| gsk::ContainerNode::new(&kept).upcast());
        }
        Err(node) => node,
    };
    let node = match node.downcast::<gsk::TransformNode>() {
        Ok(moved) => {
            let inside = without_drawings(moved.child())?;
            return Some(gsk::TransformNode::new(&inside, Some(&moved.transform())).upcast());
        }
        Err(node) => node,
    };
    // What's selected is drawn again, in other colours.
    let node = match node.downcast::<gsk::ClipNode>() {
        Ok(cut) => return Some(gsk::ClipNode::new(&without_drawings(cut.child())?, &cut.clip()).upcast()),
        Err(node) => node,
    };
    (!node.is::<gsk::CairoNode>()).then_some(node)
}

glib::wrapper! {
    /// What one of them looks like, for everything that shows it.
    pub struct Made(ObjectSubclass<imp::Made>) @implements gdk::Paintable;
}

impl Made {
    /// It's shown at most `side` pixels high at 100 %.
    fn new(side: i32) -> Self {
        let made: Self = glib::Object::new();
        made.imp().longest.set(pixels(side));
        made.imp().scale.set(sharpest());
        made
    }

    /// One that isn't anybody's yet.
    fn alone((looks, moves): Read, side: i32) -> Self {
        let made = Self::new(side);
        made.look(Looks::Here(looks));
        made.imp().moves.replace(moves);
        made
    }

    /// A widget that shows it, this high.
    fn image(&self, side: i32, role: gtk::AccessibleRole) -> gtk::Image {
        let picture = gtk::Image::builder().paintable(self).pixel_size(side).accessible_role(role).build();
        self.shown_by(&picture);
        picture
    }

    pub fn is_gone(&self) -> bool {
        matches!(*self.imp().looks.borrow(), Looks::Gone)
    }

    fn look(&self, looks: Looks) {
        let was = (self.intrinsic_width(), self.intrinsic_height(), self.is_gone());
        self.imp().looks.replace(looks);
        if was != (self.intrinsic_width(), self.intrinsic_height(), self.is_gone()) {
            self.invalidate_size();
        }
        self.invalidate_contents();
        if was.2 != self.is_gone() {
            let shown_by = self.imp().shown_by.borrow().clone();
            shown_by.iter().filter_map(glib::WeakRef::upgrade).for_each(|picture| self.settle(&picture));
        }
    }

    /// Have its name stand where the picture would be if there's none, and
    /// the other way round.
    fn settle(&self, picture: &gtk::Image) {
        let there = !self.is_gone();
        if let Some(said) = picture.parent().and_downcast::<Said>() {
            picture.set_child_visible(there);
            said.dress();
        } else if let Some(name) = picture.next_sibling().and_downcast::<gtk::Label>() {
            picture.set_visible(there);
            name.set_visible(!there);
        }
    }

    fn shown_by(&self, picture: &gtk::Image) {
        let mut all = self.imp().shown_by.borrow_mut();
        all.retain(|picture| picture.upgrade().is_some());
        all.push(picture.downgrade());
        drop(all);
        self.play();
    }

    /// Have it move as long as something shows it.
    fn play(&self) {
        let imp = self.imp();
        let shown = imp.shown_by.borrow().iter().any(|widget| widget.upgrade().is_some());
        let Some(bytes) = imp.moves.borrow().clone().filter(|_| shown && !imp.playing.get()) else { return };
        imp.playing.set(true);
        let longest = imp.longest.get();
        let (seen, made) = (self.downgrade(), self.downgrade());
        glib::spawn_future_local(async move {
            let seen = move || {
                let shown_by = seen.upgrade()?.imp().shown_by.borrow().clone();
                let mut there = shown_by.iter().filter_map(glib::WeakRef::upgrade).peekable();
                there.peek()?;
                Some(there.any(|picture| moving::seen(picture.upcast_ref())))
            };
            let make = move |frame| {
                let looks = sizes(pictures::texture(frame, longest));
                let memory = looks.iter().map(pictures::size_of).sum();
                (looks, memory)
            };
            let show = |looks| {
                if let Some(made) = made.upgrade() {
                    made.look(Looks::Here(looks));
                }
            };
            moving::go_on(seen, async || Some(bytes.clone()), (make, FRAMES), show).await;
            if let Some(made) = made.upgrade() {
                made.imp().playing.set(false);
            }
        });
    }
}

/// The scale of the sharpest monitor.
fn sharpest() -> f64 {
    let monitors = gdk::Display::default().map(|display| display.monitors());
    let scales = monitors.iter().flatten().filter_map(|monitor| monitor.ok().and_downcast::<gdk::Monitor>());
    scales.map(|monitor| monitor.scale()).fold(1.0, f64::max)
}

/// How many pixels that has for something this large at 100 %.
fn pixels(side: i32) -> usize {
    (f64::from(among_letters(side)) * sharpest()).ceil() as usize
}

/// The same as small as it's shown anywhere, too.
fn sizes(picture: gdk::Texture) -> Sizes {
    pictures::halves(picture, SMALLEST as usize)
}

fn read(file: Vec<u8>, longest: usize) -> Option<Read> {
    let file = glib::Bytes::from_owned(file);
    let looks = sizes(pictures::little(&file, longest)?);
    Some((looks, tether_core::shape::moves(&file).then_some(file)))
}

/// All that are shown or were lately, by their ids, and this account's own.
#[derive(Default)]
pub struct Emojis {
    known: RefCell<HashMap<String, glib::WeakRef<Made>>>,
    recent: RefCell<VecDeque<Made>>,
    own: RefCell<Rc<Vec<CustomEmoji>>>,
    /// Counts how often those were asked for: only the last answer is right.
    asked: Cell<u32>,
    /// What to do when they change, as long as that widget is there.
    watched: RefCell<Vec<Watched>>,
}

type Watched = (glib::WeakRef<gtk::Widget>, Rc<dyn Fn()>);

impl Emojis {
    /// This account's own, the last one added first.
    pub fn own(&self) -> Rc<Vec<CustomEmoji>> {
        self.own.borrow().clone()
    }

    /// Read them again.
    pub async fn read_own(&self, client: Client) {
        let asked = self.asked.get() + 1;
        self.asked.set(asked);
        let own = match gio::spawn_blocking(move || client.own_emojis()).await {
            Ok(Ok(own)) => own,
            Ok(Err(error)) => return tracing::warn!("couldn't read the account's own emoji: {error}"),
            Err(_) => return,
        };
        if self.asked.get() != asked || **self.own.borrow() == own {
            return;
        }
        *self.own.borrow_mut() = Rc::new(own);
        let mut watched = self.watched.take();
        watched.retain(|(widget, _)| widget.upgrade().is_some());
        watched.iter().for_each(|(_, then)| then());
        self.watched.borrow_mut().append(&mut watched);
    }

    /// Do that whenever they changed, as long as `widget` is there.
    pub fn when_changed(&self, widget: &impl IsA<gtk::Widget>, then: impl Fn() + 'static) {
        self.watched.borrow_mut().push((widget.upcast_ref().downgrade(), Rc::new(then)));
    }

    fn made(&self, client: &Client, id: &str) -> Made {
        let known = self.known.borrow().get(id).and_then(glib::WeakRef::upgrade);
        let made = known.unwrap_or_else(|| {
            let made = Made::new(LONGEST);
            let mut known = self.known.borrow_mut();
            known.retain(|_, made| made.upgrade().is_some());
            known.insert(id.to_owned(), made.downgrade());
            drop(known);
            load(client, id, &made);
            made
        });
        let mut recent = self.recent.borrow_mut();
        if recent.back() != Some(&made) {
            recent.retain(|other| *other != made);
            recent.push_back(made.clone());
            if recent.len() > KEPT {
                recent.pop_front();
            }
        }
        made
    }

    /// Of one that's shown somewhere: its picture can't be had.
    pub fn is_gone(&self, id: &str) -> bool {
        self.known.borrow().get(id).and_then(glib::WeakRef::upgrade).is_some_and(|made| made.is_gone())
    }

    /// Its picture is here now, or can't be had.
    pub fn changed(&self, client: &Client, id: &str) {
        let known = self.known.borrow().get(id).and_then(glib::WeakRef::upgrade);
        if let Some(made) = known.filter(|made| !matches!(*made.imp().looks.borrow(), Looks::Here(_))) {
            load(client, id, &made);
        }
    }

    /// One of them, `side` pixels high. There's room for its picture while
    /// that's coming, and its name if it can't be had.
    pub fn face(&self, client: &Client, id: &str, name: &str, side: i32) -> gtk::Box {
        let made = self.made(client, id);
        let picture = made.image(side, gtk::AccessibleRole::Img);
        picture.update_property(&[gtk::accessible::Property::Label(name)]);
        let words = gtk::Label::builder()
            .label(format!(":{name}:"))
            .ellipsize(pango::EllipsizeMode::End)
            .max_width_chars(18)
            .visible(false)
            .build();
        let face = gtk::Box::builder().halign(gtk::Align::Center).valign(gtk::Align::Center).build();
        face.append(&picture);
        face.append(&words);
        made.settle(&picture);
        face
    }

    /// A message's text with pictures in it: `emojis` says where in the label's
    /// text the names are that they stand for. `big`: it's nothing but a few
    /// emoji.
    pub fn said(&self, client: &Client, label: &gtk::Label, emojis: Vec<(Range<usize>, String)>, big: bool) -> Said {
        let said: Said = glib::Object::new();
        let imp = said.imp();
        imp.label.set(label.clone()).expect("it's new");
        imp.big.set(big);
        label.set_parent(&said);
        said.set_hexpand(label.hexpands());
        let text = label.text();
        for (place, id) in emojis {
            if text.get(place.clone()).is_none_or(|name| !name.starts_with(':')) {
                continue;
            }
            // The text says its name already, and is what's selected.
            let picture = self.made(client, &id).image(0, gtk::AccessibleRole::Presentation);
            picture.set_can_target(false);
            picture.set_parent(&said);
            imp.pieces.borrow_mut().push(Piece { place, picture });
        }
        // What to type for one that's under the pointer.
        said.set_has_tooltip(true);
        said.connect_query_tooltip(|said, x, y, _, tooltip| {
            if look::is_covered(said) {
                return false;
            }
            let at = graphene::Point::new(x as f32, y as f32);
            let area = |piece: &Piece| piece.picture.compute_bounds(said).filter(|area| area.contains_point(&at));
            let pieces = said.imp().pieces.borrow();
            let Some((piece, area)) = pieces.iter().find_map(|piece| Some((piece, area(piece)?))) else { return false };
            tooltip.set_text(Some(&said.imp().label().text()[piece.place.clone()]));
            let (left, top) = (area.x() as i32, area.y() as i32);
            tooltip.set_tip_area(&gdk::Rectangle::new(left, top, area.width() as i32, area.height() as i32));
            true
        });
        said
    }
}

/// Find out what one looks like.
fn load(client: &Client, id: &str, made: &Made) {
    let (client, id, made, longest) = (client.clone(), id.to_owned(), made.downgrade(), made.imp().longest.get());
    glib::spawn_future_local(async move {
        let looked = gio::spawn_blocking(move || match client.emoji_picture(&id) {
            Ok(EmojiPicture::Here { bytes, .. }) => match read(bytes, longest) {
                Some((looks, moves)) => (Looks::Here(looks), moves),
                None => (Looks::Gone, None),
            },
            Ok(EmojiPicture::Coming) => (Looks::Coming, None),
            Ok(EmojiPicture::Gone) => (Looks::Gone, None),
            Err(error) => {
                tracing::warn!("couldn't read an emoji: {error}");
                (Looks::Gone, None)
            }
        });
        let (Ok((looks, moves)), Some(made)) = (looked.await, made.upgrade()) else { return };
        // Its picture came while this was looking.
        if matches!((&looks, &*made.imp().looks.borrow()), (Looks::Coming, Looks::Here(_))) {
            return;
        }
        made.look(looks);
        made.imp().moves.replace(moves);
        made.play();
    });
}

/// An emoji in a text: where its name is, in bytes, and what's shown there.
pub(crate) struct Piece {
    place: Range<usize>,
    picture: gtk::Image,
}

impl Piece {
    fn is_gone(&self) -> bool {
        self.picture.paintable().and_downcast::<Made>().is_some_and(|made| made.is_gone())
    }
}

glib::wrapper! {
    /// A label with pictures in it. In the text they're still their names,
    /// which is what's copied and what a screen reader says.
    pub struct Said(ObjectSubclass<imp::Said>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

/// What shows this message's text: the label, or what it's in if it has
/// pictures.
pub fn around(label: &gtk::Label) -> gtk::Widget {
    Said::of(label).map_or_else(|| label.clone().upcast(), Said::upcast)
}

impl Said {
    /// What this label belongs to, if there are pictures in it.
    pub fn of(label: &gtk::Label) -> Option<Self> {
        label.parent().and_downcast()
    }

    fn size_of_letters(&self) -> i32 {
        self.imp().label().pango_context().font_description().map_or(0, |font| font.size())
    }

    /// Have the pictures be as large as the letters ask for.
    fn fit(&self) {
        let (imp, letters) = (self.imp(), self.size_of_letters());
        if imp.letters.replace(letters) == letters {
            return;
        }
        // As large as a usual one is: see `words::formatted`.
        let side = f64::from(letters) / f64::from(pango::SCALE) * if imp.big.get() { 3.4 } else { 1.45 };
        for piece in &*imp.pieces.borrow() {
            piece.picture.set_pixel_size(side.round() as i32);
        }
        self.dress();
    }

    /// Colour in some of it, or nothing.
    pub fn mark(&self, marks: Option<pango::AttrList>) {
        if *self.imp().marks.borrow() == marks {
            return;
        }
        self.imp().marks.replace(marks);
        self.dress();
    }

    /// The label's attributes: room for the pictures, and what's coloured in.
    fn dress(&self) {
        let imp = self.imp();
        let label = imp.label();
        crate::selection::plain_again(label);
        let all = imp.marks.borrow().as_ref().and_then(pango::AttrList::copy).unwrap_or_default();
        let context = label.pango_context();
        let metrics = context.metrics(context.font_description().as_ref(), None);
        for piece in &*imp.pieces.borrow() {
            if piece.is_gone() {
                // Its name instead, no larger than any other word.
                let mut size = pango::AttrFloat::new_scale(1.0);
                size.set_start_index(piece.place.start as u32);
                size.set_end_index(piece.place.end as u32);
                all.insert(size);
                continue;
            }
            let side = piece.picture.pixel_size() * pango::SCALE;
            // Lines are no higher for one that's between words.
            let (up, high) = if imp.big.get() {
                (side * 4 / 5, side)
            } else {
                (metrics.ascent(), metrics.ascent() + metrics.descent())
            };
            // Pango gives each of the name's letters that much room: only the
            // first gets any.
            for at in piece.place.clone() {
                let wide = if at == piece.place.start { side + side / 16 } else { 0 };
                let room = pango::Rectangle::new(0, -up, wide, high);
                let mut shape = pango::AttrShape::new(&room, &room);
                shape.set_start_index(at as u32);
                shape.set_end_index(at as u32 + 1);
                all.insert(shape);
            }
        }
        label.set_attributes(Some(&all));
    }

    /// The same part of the text, or more of it if an emoji's name would be cut.
    pub fn whole(&self, (mut start, mut end): (usize, usize)) -> (usize, usize) {
        for piece in self.imp().pieces.borrow().iter().filter(|piece| !piece.is_gone()) {
            let inside = |at: usize| piece.place.start < at && at < piece.place.end;
            if inside(start) {
                start = piece.place.start;
            }
            if inside(end) {
                end = piece.place.end;
            }
        }
        (start, end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn custom(name: &str, id: u8) -> CustomEmoji {
        CustomEmoji::called(name.to_owned(), &format!("{id:02x}").repeat(32))
    }

    #[test]
    fn nothing_is_drawn_for_a_hidden_letter() {
        let area = graphene::Rect::new(0.0, 0.0, 100.0, 20.0);
        let words = || gsk::ColorNode::new(&gdk::RGBA::WHITE, &area).upcast();
        let hidden = || gsk::CairoNode::new(&area).upcast();
        let all = |of: &[gsk::RenderNode]| gsk::ContainerNode::new(of).upcast();
        let there = gsk::Transform::new().translate(&graphene::Point::new(3.0, 4.0));
        let moved = |node: gsk::RenderNode| gsk::TransformNode::new(&node, Some(&there)).upcast();
        let cut = |node: gsk::RenderNode| gsk::ClipNode::new(&node, &area).upcast();

        let label = all(&[
            moved(all(&[words(), hidden(), hidden(), words()])),
            cut(all(&[words(), moved(all(&[hidden(), words()]))])),
            moved(hidden()),
        ]);
        let wanted = all(&[moved(all(&[words(), words()])), cut(all(&[words(), moved(all(&[words()]))]))]);
        assert_eq!(without_drawings(label).unwrap().serialize(), wanted.serialize());
        assert!(without_drawings(cut(all(&[hidden(), hidden()]))).is_none());
    }

    #[test]
    fn a_sign_is_the_same_with_and_without_the_picture_mark() {
        assert!(Sign::usual("❤") == Sign::usual("❤\u{FE0F}"));
        assert!(Sign::usual("👍") != Sign::usual("👍🏽"));
    }

    #[test]
    fn a_sign_is_its_picture_not_its_name() {
        let sign = |emoji: CustomEmoji| Sign { text: format!(":{}:", emoji.name), custom: Some(emoji) };
        // Two people have made one with that name.
        assert!(sign(custom("toast", 1)) != sign(custom("toast", 2)));
        // Somebody calls the same one something else.
        assert!(sign(custom("toast", 1)) == sign(custom("bread", 1)));
        assert_eq!(sign(custom("toast", 1)).id(), custom("toast", 1).id());
        assert!(sign(custom("toast", 1)) != Sign::usual(":toast:"));
    }
}
