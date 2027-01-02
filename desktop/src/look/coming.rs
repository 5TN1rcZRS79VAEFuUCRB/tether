//! A picture that was waited for comes up gently out of the room that was kept
//! for it, and a button that there's nothing for at the moment goes the same way.

use std::cell::Cell;

use gtk::{gdk, glib, prelude::*, subclass::prelude::*};

use super::eased::strong;

/// How long it takes until something is there instead of something else, in
/// milliseconds.
const SWAPS: u32 = 120;

/// It's here now. `there`: so is all of it to see, or something else shows.
pub fn arrive(picture: &gtk::Picture, texture: &gdk::Texture, there: impl Fn(&gtk::Picture) + 'static) {
    if !picture.is_mapped() || !picture.settings().is_gtk_enable_animations() {
        picture.set_paintable(Some(texture));
        return there(picture);
    }
    let coming: Coming = glib::Object::new();
    coming.imp().texture.replace(Some(texture.clone()));
    picture.set_paintable(Some(&coming));
    let (began, texture) = (Cell::new(None), texture.clone());
    picture.add_tick_callback(move |picture, clock| {
        if picture.paintable().as_ref() != Some(coming.upcast_ref()) {
            there(picture);
            return glib::ControlFlow::Break;
        }
        let now = clock.frame_time();
        let since = began.get().unwrap_or(now);
        began.set(Some(since));
        let shows = strong(now - since);
        if shows < 1.0 {
            coming.imp().shows.set(shows);
            coming.invalidate_contents();
            return glib::ControlFlow::Continue;
        }
        picture.set_paintable(Some(&texture));
        there(picture);
        glib::ControlFlow::Break
    });
}

/// There, or not for now: its place stays empty then, and nobody can press it.
pub fn fade(widget: &impl IsA<gtk::Widget>, shown: bool) {
    widget.add_css_class("fades");
    if shown {
        widget.remove_css_class("gone");
    } else {
        widget.add_css_class("gone");
    }
    widget.set_can_target(shown);
    widget.set_can_focus(shown);
    widget.as_ref().update_state(&[gtk::accessible::State::Hidden(!shown)]);
}

/// One of several things in the same place: one goes as the next one comes.
pub fn swaps(these: &[&gtk::Widget]) -> gtk::Stack {
    let swaps =
        gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).transition_duration(SWAPS).build();
    for one in these {
        swaps.add_child(*one);
    }
    swaps
}

glib::wrapper! {
    /// As much of a picture as there is to see by now.
    pub struct Coming(ObjectSubclass<imp::Coming>) @implements gdk::Paintable;
}

mod imp {
    use std::cell::RefCell;

    use super::*;

    #[derive(Default)]
    pub struct Coming {
        pub texture: RefCell<Option<gdk::Texture>>,
        pub shows: Cell<f64>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Coming {
        const NAME: &'static str = "TetherComing";
        type Type = super::Coming;
        type Interfaces = (gdk::Paintable,);
    }

    impl ObjectImpl for Coming {}

    impl PaintableImpl for Coming {
        fn flags(&self) -> gdk::PaintableFlags {
            gdk::PaintableFlags::STATIC_SIZE
        }

        fn intrinsic_width(&self) -> i32 {
            self.texture.borrow().as_ref().map_or(0, |texture| texture.width())
        }

        fn intrinsic_height(&self) -> i32 {
            self.texture.borrow().as_ref().map_or(0, |texture| texture.height())
        }

        fn snapshot(&self, snapshot: &gdk::Snapshot, width: f64, height: f64) {
            let Some(texture) = &*self.texture.borrow() else { return };
            let Some(on) = snapshot.downcast_ref::<gtk::Snapshot>() else { return };
            on.push_opacity(self.shows.get());
            texture.snapshot(snapshot, width, height);
            on.pop();
        }
    }
}
