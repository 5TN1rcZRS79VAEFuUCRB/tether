//! The ring round a picture, and the edge of a tile: round it, it goes from
//! one of somebody's colours to the other.

use gtk::{gdk, glib, graphene, gsk, prelude::*, subclass::prelude::*};

use super::{
    Hue, Ink, Whereabouts,
    line::Point,
    moving::{Moving, turn},
};
use crate::zoom::{px, zoom};

/// How thick it is beside a word or a name, and how far from the picture.
const THICK: f64 = 2.5;
const GAP: f64 = 2.0;
/// The same round a large picture that's there by itself.
const LARGE: (f64, f64) = (3.5, 3.0);
/// How much of it there is round whoever talks.
pub const SHINE: f32 = 0.28;

/// An edge that's `thick`, along the inside of that, with such round corners.
/// Round a picture all within it is `ground`; None: that's covered anyway.
pub fn edge(
    snapshot: &gtk::Snapshot,
    area: &graphene::Rect,
    corner: f64,
    thick: f64,
    ink: &Ink,
    ground: Option<gdk::RGBA>,
) {
    let (wide, high) = (area.width(), area.height());
    let (corner, thick) = ((corner as f32).min(wide.min(high) / 2.0), thick as f32);
    if wide <= 0.0 || high <= 0.0 || thick <= 0.0 {
        return;
    }
    let (x, y) = (area.x(), area.y());
    let inner = (corner - thick).max(0.0);
    let filled = |area: graphene::Rect, [upper, lower]: [f32; 2], fill: &dyn Fn(&graphene::Rect)| {
        let [upper, lower] = [upper, lower].map(|round| graphene::Size::new(round, round));
        snapshot.push_rounded_clip(&gsk::RoundedRect::new(area, upper, upper, lower, lower));
        fill(&area);
        snapshot.pop();
    };
    let dye = |area: &graphene::Rect| ink.fill(snapshot, area);
    let clear = |area: &graphene::Rect| {
        if let Some(ground) = ground {
            snapshot.append_color(&ground, area);
        }
    };
    let band = corner.max(thick);
    if band * 4.0 > high {
        filled(*area, [corner; 2], &dye);
        if ground.is_some() && wide.min(high) > thick * 2.0 {
            filled(area.inset_r(thick, thick), [inner; 2], &clear);
        }
        return;
    }
    // Round something large only where there's anything to be seen of it: two
    // sides, and what's above and below with the corners, which hides where
    // they meet unless one sees through it.
    let over = if ground.is_some() { 1.0 } else { 0.0 };
    for x in [x, x + wide - thick] {
        dye(&graphene::Rect::new(x, y + band - over, thick, high - 2.0 * (band - over)));
    }
    let (across, deep) = (wide - 2.0 * thick, band - thick);
    filled(graphene::Rect::new(x, y, wide, band), [corner, 0.0], &dye);
    filled(graphene::Rect::new(x, y + high - band, wide, band), [0.0, corner], &dye);
    if ground.is_some() && deep > 0.0 && across > 0.0 {
        filled(graphene::Rect::new(x + thick, y + thick, across, deep), [inner, 0.0], &clear);
        filled(graphene::Rect::new(x + thick, y + high - band, across, deep), [0.0, inner], &clear);
    }
}

/// The same over whatever is within it: along its sides and round its corners.
pub fn frame(
    widget: &impl IsA<gtk::Widget>,
    snapshot: &gtk::Snapshot,
    area: &graphene::Rect,
    corner: f64,
    thick: f64,
    ink: &Ink,
) {
    let [x, y, wide, high] = [area.x(), area.y(), area.width(), area.height()].map(f64::from);
    let corner = corner.min(wide / 2.0).min(high / 2.0).max(thick / 2.0);
    let side = |x: f64, y: f64, wide: f64, high: f64| {
        if wide > 0.0 && high > 0.0 {
            ink.fill(snapshot, &graphene::Rect::new(x as f32, y as f32, wide as f32, high as f32));
        }
    };
    for y in [y, y + high - thick] {
        side(x + corner, y, wide - 2.0 * corner, thick);
    }
    for x in [x, x + wide - thick] {
        side(x, y + corner, thick, high - 2.0 * corner);
    }
    let (right, lower) = (x + wide - corner, y + high - corner);
    let mut corners = Moving::default();
    for (at, middle) in
        [(right, y + corner), (right, lower), (x + corner, lower), (x + corner, y + corner)].into_iter().enumerate()
    {
        corners.line(turn(middle, corner - thick / 2.0, at), thick, ink.clone());
    }
    corners.show(widget, snapshot);
}

/// Somebody's, round a middle and `across` wide on its outside.
pub fn round(snapshot: &gtk::Snapshot, hue: Hue, middle: Point, across: f64, thick: f64, ground: gdk::RGBA) {
    let (half, ink) = (across / 2.0, Ink::round(hue, middle, (across, across)));
    edge(snapshot, &square(middle, across), half, thick.min(half), &ink, Some(ground));
}

/// Behind that, round whoever talks.
pub fn shine(snapshot: &gtk::Snapshot, hue: Hue, middle: Point, across: f64) {
    let (half, ink) = (across / 2.0, Ink::round(hue, middle, (across, across)).with_alpha(SHINE));
    edge(snapshot, &square(middle, across), half, half, &ink, None);
}

fn square((x, y): Point, across: f64) -> graphene::Rect {
    let half = across / 2.0;
    graphene::Rect::new((x - half) as f32, (y - half) as f32, across as f32, across as f32)
}

glib::wrapper! {
    /// Somebody's picture in their ring, as if they were on the line.
    pub struct Ring(ObjectSubclass<imp::Ring>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Ring {
    /// For a large picture that's there by itself.
    pub fn large(picture: &impl IsA<gtk::Widget>, hue: Hue) -> Self {
        let ring = Self::new(picture, hue);
        ring.imp().size.set(LARGE);
        ring
    }

    pub fn new(picture: &impl IsA<gtk::Widget>, hue: Hue) -> Self {
        let ring: Self = glib::Object::builder()
            .property("halign", gtk::Align::Center)
            .property("valign", gtk::Align::Center)
            .build();
        picture.set_parent(&ring);
        ring.set_hue(hue);
        ring
    }

    pub fn set_hue(&self, hue: Hue) {
        if self.imp().hue.replace(Some(hue)) != Some(hue) {
            super::wear(self, hue);
            self.queue_draw();
        }
    }

    /// Where their picture is, on `other`.
    pub fn whereabouts(&self, other: &impl IsA<gtk::Widget>) -> Option<Whereabouts> {
        let picture = self.first_child()?.compute_bounds(other)?;
        let (thick, gap) = self.imp().size.get();
        Some(Whereabouts { picture, thick: thick * zoom(), gap: gap * zoom() })
    }
}

mod imp {
    use std::cell::Cell;

    use super::*;

    pub struct Ring {
        pub hue: Cell<Option<Hue>>,
        /// How thick it is, and how far from the picture.
        pub size: Cell<(f64, f64)>,
    }

    impl Default for Ring {
        fn default() -> Self {
            Self { hue: Cell::default(), size: Cell::new((THICK, GAP)) }
        }
    }

    impl Ring {
        /// What's between the picture and everything else.
        fn room(&self) -> i32 {
            let (thick, gap) = self.size.get();
            px((thick + gap).ceil() as i32)
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Ring {
        const NAME: &'static str = "TetherRing";
        type Type = super::Ring;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_css_name("ring");
        }
    }

    impl ObjectImpl for Ring {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Ring {
        fn measure(&self, orientation: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            let long = self.obj().first_child().map_or(0, |picture| picture.measure(orientation, -1).1);
            (long + 2 * self.room(), long + 2 * self.room(), -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, _: i32) {
            let Some(picture) = self.obj().first_child() else { return };
            let room = self.room();
            let (wide, high) = ((width - 2 * room).max(0), (height - 2 * room).max(0));
            let at = graphene::Point::new(room as f32, room as f32);
            picture.allocate(wide, high, -1, Some(gsk::Transform::new().translate(&at)));
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let obj = self.obj();
            let (Some(picture), Some(hue)) = (obj.first_child(), self.hue.get()) else { return };
            let middle = (f64::from(obj.width()) / 2.0, f64::from(obj.height()) / 2.0);
            let (thick, gap) = self.size.get();
            let across = f64::from(picture.width()) + 2.0 * (gap + thick) * zoom();
            // What's behind it is its colour in the style sheet.
            round(snapshot, hue, middle, across, thick * zoom(), obj.color());
            obj.snapshot_child(&picture, snapshot);
        }
    }
}
