//! The name as it's drawn: one line ties both its t's together. The shapes
//! come from `design/icons/draw.mjs`.

use gtk::{gdk, glib, graphene, gsk, prelude::*, subclass::prelude::*};

use crate::zoom::px;

const DRAWN: &str = include_str!("../../data/name.txt");

const CREAM: gdk::RGBA = gdk::RGBA::new(0.953, 0.918, 0.851, 1.0);
const LINE: gdk::RGBA = gdk::RGBA::new(0.851, 0.51, 0.31, 1.0);

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Name {
        pub size: std::cell::Cell<(f32, f32)>,
        pub shapes: std::cell::RefCell<Vec<(gdk::RGBA, graphene::Point, gsk::Path)>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Name {
        const NAME: &'static str = "TetherName";
        type Type = super::Name;
        type Interfaces = (gdk::Paintable,);
    }

    impl ObjectImpl for Name {
        fn constructed(&self) {
            self.parent_constructed();
            for line in DRAWN.lines() {
                let parts: Vec<&str> = line.split('\t').collect();
                let number = |at: usize| parts.get(at).and_then(|part| part.parse::<f32>().ok()).unwrap_or_default();
                match parts[..] {
                    ["size", ..] => self.size.set((number(1), number(2))),
                    [paint, _, _, outline] => {
                        let Ok(path) = gsk::Path::parse(outline) else { continue };
                        let colour = if paint == "ink" { CREAM } else { LINE };
                        self.shapes.borrow_mut().push((colour, graphene::Point::new(number(1), number(2)), path));
                    }
                    _ => {}
                }
            }
        }
    }

    impl PaintableImpl for Name {
        fn flags(&self) -> gdk::PaintableFlags {
            gdk::PaintableFlags::STATIC_SIZE | gdk::PaintableFlags::STATIC_CONTENTS
        }

        fn intrinsic_aspect_ratio(&self) -> f64 {
            let (width, height) = self.size.get();
            f64::from(width / height)
        }

        fn snapshot(&self, snapshot: &gdk::Snapshot, width: f64, height: f64) {
            let Some(snapshot) = snapshot.downcast_ref::<gtk::Snapshot>() else { return };
            let (whole_width, whole_height) = self.size.get();
            snapshot.save();
            snapshot.scale(width as f32 / whole_width, height as f32 / whole_height);
            for (colour, at, path) in self.shapes.borrow().iter() {
                snapshot.save();
                snapshot.translate(at);
                #[expect(clippy::disallowed_methods)]
                snapshot.append_fill(path, gsk::FillRule::EvenOdd, colour);
                snapshot.restore();
            }
            snapshot.restore();
        }
    }
}

glib::wrapper! {
    pub struct Name(ObjectSubclass<imp::Name>) @implements gdk::Paintable;
}

/// The name, this many pixels high at 100 %.
pub fn name(height: i32) -> gtk::Widget {
    let drawn: Name = glib::Object::new();
    let height = px(height);
    let width = (f64::from(height) * drawn.intrinsic_aspect_ratio()).round() as i32;
    let picture = gtk::Picture::builder().paintable(&drawn).alternative_text("Tether").can_shrink(true).build();
    // The box alone says how big it is: a picture wants to be as wide as goes
    // with the height that's there.
    let room = gtk::Box::builder().width_request(width).height_request(height).build();
    let name = gtk::Overlay::builder().child(&room).halign(gtk::Align::Center).valign(gtk::Align::Center).build();
    name.add_overlay(&picture);
    name.upcast()
}
