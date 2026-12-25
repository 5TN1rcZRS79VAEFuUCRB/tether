//! Where the call's tiles go: everyone in a grid, one of them large with the
//! rest beside it, or just the two of you with one in the corner. Tiles glide
//! from one place to the next.

use std::cell::{Cell, RefCell};

use adw::{prelude::*, subclass::prelude::*};
use gtk::{glib, graphene, gsk};

use crate::zoom::{px, zoom};

/// Between tiles.
const GAP: f64 = 8.0;
/// Between the small tile and the edges.
const MARGIN: f64 = 12.0;
const WIDE: f64 = 16.0 / 9.0;
const GLIDE_MS: u32 = 220;
/// Moved less than this, it was a click.
const DRAG_FROM: f64 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Place {
    fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self { x, y, width, height }
    }

    fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }

    fn times(&self, zoom: f64) -> Place {
        Place::new(self.x * zoom, self.y * zoom, self.width * zoom, self.height * zoom)
    }

    fn towards(&self, to: Place, part: f64) -> Place {
        let mix = |from: f64, to: f64| from + (to - from) * part;
        Place::new(mix(self.x, to.x), mix(self.y, to.y), mix(self.width, to.width), mix(self.height, to.height))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}

/// How the tiles are laid out; numbers are places in the list of tiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Layout {
    /// Everyone the same size.
    #[default]
    Grid,
    /// One large, the others in a strip beside or under it.
    Spotlight(usize),
    /// One on the whole stage, the other small in a corner of it.
    Duo { large: usize, small: usize },
    /// Only this one.
    Only(usize),
}

/// Where each of `count` tiles goes; `None` for those out of sight.
pub fn places(width: f64, height: f64, count: usize, layout: Layout, corner: Corner) -> Vec<Option<Place>> {
    let whole = Place::new(0.0, 0.0, width, height);
    let mut places = vec![None; count];
    match layout {
        Layout::Grid => places = grid(width, height, count).into_iter().map(Some).collect(),
        Layout::Only(only) => places[only] = Some(whole),
        Layout::Duo { large, small } => {
            places[large] = Some(whole);
            places[small] = Some(in_corner(width, height, corner));
        }
        Layout::Spotlight(large) => {
            let others = count - 1;
            if others == 0 {
                places[large] = Some(whole);
                return places;
            }
            let gaps = GAP * (others - 1) as f64;
            let beside = width > height * 1.2;
            let (tile_width, tile_height) = if beside {
                let tile_width = (width * 0.2).clamp(120.0, 240.0);
                let tile_height = (tile_width / WIDE).min((height - gaps) / others as f64).max(1.0);
                (tile_height * WIDE, tile_height)
            } else {
                let tile_height = (height * 0.18).clamp(72.0, 150.0);
                let tile_width = (tile_height * WIDE).min((width - gaps) / others as f64).max(1.0);
                (tile_width, tile_width / WIDE)
            };
            places[large] = Some(if beside {
                Place::new(0.0, 0.0, (width - tile_width - GAP).max(1.0), height)
            } else {
                Place::new(0.0, 0.0, width, (height - tile_height - GAP).max(1.0))
            });
            let strip = if beside { tile_height } else { tile_width } * others as f64 + gaps;
            let start = (if beside { height } else { width } - strip) / 2.0;
            for (nth, index) in (0..count).filter(|index| *index != large).enumerate() {
                let nth = nth as f64;
                places[index] = Some(if beside {
                    Place::new(width - tile_width, start + nth * (tile_height + GAP), tile_width, tile_height)
                } else {
                    Place::new(start + nth * (tile_width + GAP), height - tile_height, tile_width, tile_height)
                });
            }
        }
    }
    places
}

/// The columns that show wide pictures largest; a short last row is centred.
fn grid(width: f64, height: f64, count: usize) -> Vec<Place> {
    let cell = |columns: usize| {
        let rows = count.div_ceil(columns);
        (
            ((width - GAP * (columns - 1) as f64) / columns as f64).max(1.0),
            ((height - GAP * (rows - 1) as f64) / rows as f64).max(1.0),
        )
    };
    let shown = |columns: usize| {
        let (cell_width, cell_height) = cell(columns);
        cell_width.min(cell_height * WIDE)
    };
    let columns = (1..=count).max_by(|a, b| shown(*a).total_cmp(&shown(*b))).unwrap_or(1);
    let (cell_width, cell_height) = cell(columns);
    // Fill the cell, within reason: neither strips nor towers.
    let tile_width = cell_width.min(cell_height * 1.9);
    let tile_height = cell_height.min(tile_width * 1.2);
    let rows = count.div_ceil(columns);
    let top = (height - tile_height * rows as f64 - GAP * (rows - 1) as f64) / 2.0;
    (0..count)
        .map(|index| {
            let (row, column) = (index / columns, index % columns);
            let in_row = if row == rows - 1 { count - row * columns } else { columns };
            let left = (width - tile_width * in_row as f64 - GAP * (in_row - 1) as f64) / 2.0;
            Place::new(
                left + column as f64 * (tile_width + GAP),
                top + row as f64 * (tile_height + GAP),
                tile_width,
                tile_height,
            )
        })
        .collect()
}

fn in_corner(width: f64, height: f64, corner: Corner) -> Place {
    let tile_width = (width * 0.24).clamp(128.0, 280.0).min((width - 2.0 * MARGIN).max(1.0));
    let tile_height = tile_width / WIDE;
    let (right, bottom) = (width - tile_width - MARGIN, height - tile_height - MARGIN);
    let (x, y) = match corner {
        Corner::TopLeft => (MARGIN, MARGIN),
        Corner::TopRight => (right, MARGIN),
        Corner::BottomLeft => (MARGIN, bottom),
        Corner::BottomRight => (right, bottom),
    };
    Place::new(x, y, tile_width, tile_height)
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Stage {
        pub tiles: RefCell<Vec<gtk::Widget>>,
        pub layout: Cell<Layout>,
        pub corner: Cell<Corner>,
        /// How far the small tile has been dragged from its corner.
        pub dragged: Cell<(f64, f64)>,
        /// Where each tile is, and where it was when the layout changed.
        pub now: RefCell<Vec<(gtk::Widget, Place)>>,
        pub from: RefCell<Vec<(gtk::Widget, Place)>>,
        /// How much of the way there they are.
        pub part: Cell<f64>,
        pub glide: RefCell<Option<adw::TimedAnimation>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Stage {
        const NAME: &'static str = "TetherCallStage";
        type Type = super::Stage;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Stage {
        fn constructed(&self) {
            self.parent_constructed();
            self.part.set(1.0);
            let stage = self.obj();
            stage.set_overflow(gtk::Overflow::Hidden);
            stage.set_hexpand(true);
            stage.set_vexpand(true);
            stage.add_drag();
        }

        fn dispose(&self) {
            self.glide.take();
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl WidgetImpl for Stage {
        fn measure(&self, _: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            (px(200), px(320), -1, -1)
        }

        fn size_allocate(&self, width: i32, height: i32, _: i32) {
            let tiles = self.tiles.borrow();
            let layout = self.layout.get();
            let zoom = zoom();
            let (width, height) = (f64::from(width) / zoom, f64::from(height) / zoom);
            let places = places(width, height, tiles.len(), layout, self.corner.get());
            let from = self.from.borrow();
            let mut now = Vec::with_capacity(tiles.len());
            for (index, (tile, place)) in tiles.iter().zip(places).enumerate() {
                tile.set_child_visible(place.is_some());
                let Some(mut place) = place.map(|place| place.times(zoom)) else { continue };
                if matches!(layout, Layout::Duo { small, .. } if small == index) {
                    let (x, y) = self.dragged.get();
                    place.x += x;
                    place.y += y;
                }
                if self.part.get() < 1.0
                    && let Some((_, from)) = from.iter().find(|(widget, _)| widget == tile)
                {
                    place = from.towards(place, self.part.get());
                }
                now.push((tile.clone(), place));
                let least = |orientation| tile.measure(orientation, -1).0;
                let to = gsk::Transform::new()
                    .translate(&graphene::Point::new(place.x.round() as f32, place.y.round() as f32));
                tile.allocate(
                    (place.width.round() as i32).max(least(gtk::Orientation::Horizontal)),
                    (place.height.round() as i32).max(least(gtk::Orientation::Vertical)),
                    -1,
                    Some(to),
                );
            }
            self.now.replace(now);
        }
    }
}

glib::wrapper! {
    pub struct Stage(ObjectSubclass<imp::Stage>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Stage {
    pub fn new() -> Self {
        glib::Object::new()
    }

    /// Show these tiles, laid out like this. Those already here glide to
    /// their new place.
    pub fn arrange(&self, tiles: Vec<gtk::Widget>, layout: Layout) {
        let imp = self.imp();
        if *imp.tiles.borrow() == tiles && imp.layout.get() == layout {
            return;
        }
        for gone in imp.tiles.borrow().iter().filter(|tile| !tiles.contains(tile)) {
            gone.unparent();
        }
        for tile in &tiles {
            if tile.parent().is_none() {
                tile.set_parent(self);
            }
        }
        if let Layout::Duo { small, .. } = layout {
            // Drawn last: over the large one.
            tiles[small].insert_before(self, None::<&gtk::Widget>);
        }
        imp.tiles.replace(tiles);
        imp.layout.set(layout);
        self.glide();
    }

    /// From where the tiles are now to where they belong.
    fn glide(&self) {
        let imp = self.imp();
        if let Some(before) = imp.glide.take() {
            before.pause();
        }
        imp.from.replace(imp.now.borrow().clone());
        imp.part.set(0.0);
        let target = adw::CallbackAnimationTarget::new(glib::clone!(
            #[weak(rename_to = stage)]
            self,
            move |part| {
                stage.imp().part.set(part);
                stage.queue_allocate();
            }
        ));
        let glide = adw::TimedAnimation::new(self, 0.0, 1.0, GLIDE_MS, target);
        glide.set_easing(adw::Easing::EaseOutCubic);
        glide.play();
        imp.glide.replace(Some(glide));
        self.queue_allocate();
    }

    /// The small tile can be dragged to another corner.
    fn add_drag(&self) {
        // On the stage, not the tile: that moves along with the pointer.
        let drag = gtk::GestureDrag::new();
        drag.connect_drag_begin(glib::clone!(
            #[weak(rename_to = stage)]
            self,
            move |drag, x, y| {
                if !stage.small().is_some_and(|small| small.contains(x, y)) {
                    drag.set_state(gtk::EventSequenceState::Denied);
                }
            }
        ));
        drag.connect_drag_update(glib::clone!(
            #[weak(rename_to = stage)]
            self,
            move |drag, x, y| {
                let imp = stage.imp();
                if imp.dragged.get() == (0.0, 0.0) && x.hypot(y) < DRAG_FROM {
                    return;
                }
                // Now it's no click on the tile any more.
                drag.set_state(gtk::EventSequenceState::Claimed);
                imp.dragged.set((x, y));
                stage.queue_allocate();
            }
        ));
        drag.connect_drag_end(glib::clone!(
            #[weak(rename_to = stage)]
            self,
            move |_, _, _| {
                let imp = stage.imp();
                if imp.dragged.get() == (0.0, 0.0) {
                    return;
                }
                if let Some(small) = stage.small() {
                    let left = small.x + small.width / 2.0 < f64::from(stage.width()) / 2.0;
                    let top = small.y + small.height / 2.0 < f64::from(stage.height()) / 2.0;
                    imp.corner.set(match (top, left) {
                        (true, true) => Corner::TopLeft,
                        (true, false) => Corner::TopRight,
                        (false, true) => Corner::BottomLeft,
                        (false, false) => Corner::BottomRight,
                    });
                }
                imp.dragged.set((0.0, 0.0));
                stage.glide();
            }
        ));
        self.add_controller(drag);
    }

    /// Where the small tile is, if there's one.
    fn small(&self) -> Option<Place> {
        let imp = self.imp();
        let Layout::Duo { small, .. } = imp.layout.get() else { return None };
        let tile = imp.tiles.borrow().get(small)?.clone();
        imp.now.borrow().iter().find(|(widget, _)| *widget == tile).map(|(_, place)| *place)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inside(place: &Place, width: f64, height: f64) -> bool {
        place.x >= -0.01
            && place.y >= -0.01
            && place.x + place.width <= width + 0.01
            && place.y + place.height <= height + 0.01
    }

    fn apart(a: &Place, b: &Place) -> bool {
        a.x + a.width <= b.x || b.x + b.width <= a.x || a.y + a.height <= b.y || b.y + b.height <= a.y
    }

    #[test]
    fn tiles_fit_and_keep_off_each_other() {
        for (width, height) in [(1100.0, 700.0), (360.0, 600.0), (1920.0, 1080.0), (700.0, 300.0)] {
            for count in 1..=12 {
                for layout in [Layout::Grid, Layout::Spotlight(0), Layout::Spotlight(count - 1)] {
                    let places: Vec<Place> =
                        places(width, height, count, layout, Corner::default()).into_iter().flatten().collect();
                    assert_eq!(places.len(), count);
                    for (index, place) in places.iter().enumerate() {
                        assert!(inside(place, width, height), "{layout:?} {count} in {width}x{height}: {place:?}");
                        assert!(places[index + 1..].iter().all(|other| apart(place, other)), "{layout:?} {count}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_short_last_row_is_centred() {
        let places = grid(1200.0, 700.0, 3);
        assert_eq!(places[0].y, places[1].y);
        assert!(places[2].y > places[0].y);
        assert!((places[2].x + places[2].width / 2.0 - 600.0).abs() < 0.01);
    }

    #[test]
    fn the_small_one_sits_in_its_corner() {
        let duo = Layout::Duo { large: 0, small: 1 };
        let places = places(1000.0, 600.0, 2, duo, Corner::TopLeft);
        assert_eq!(places[0], Some(Place::new(0.0, 0.0, 1000.0, 600.0)));
        let small = places[1].unwrap();
        assert_eq!((small.x, small.y), (MARGIN, MARGIN));
    }

    #[test]
    fn only_one_is_shown_in_full_screen() {
        let places = places(800.0, 600.0, 3, Layout::Only(1), Corner::default());
        assert_eq!(places.iter().flatten().count(), 1);
        assert!(places[1].is_some());
    }
}
