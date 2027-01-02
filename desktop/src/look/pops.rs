//! Menus and whatever else opens over the rest are windows of their own. Some
//! desktops fade those themselves. Elsewhere they'd be there from one frame to
//! the next, and gone again the same way.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use adw::prelude::*;
use gtk::{gdk, glib, glib::clone, graphene::Point, gsk, subclass::prelude::*};

use super::air::looked;

/// How long that takes, in microseconds. How they come is in the style.
const GOES: f32 = 110_000.0;

/// KDE fades what opens, as long as nobody has switched that off.
fn desktop_does() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|all| all.split(':').any(|one| one == "KDE"))
}

/// This comes up gently, and leaves the same way. Once for each of them.
pub fn pops(popover: &impl IsA<gtk::Popover>) {
    let popover = popover.as_ref();
    if popover.has_css_class("pops") || desktop_does() {
        return;
    }
    popover.add_css_class("pops");
    popover.connect_map(|popover| popover.add_css_class("coming"));
    // Once it's closed, GTK doesn't know any more what it looked like or where.
    let (looks, last) = (gtk::WidgetPaintable::new(Some(popover)), Rc::new(RefCell::new(None)));
    looks.connect_invalidate_contents(clone!(
        #[weak]
        popover,
        #[strong]
        last,
        move |looks| {
            if popover.is_mapped() && popover.is_visible() {
                last.replace(looked(looks).zip(place(&popover)));
            }
        }
    ));
    popover.connect_closed(move |popover| {
        let _ = &looks;
        popover.remove_css_class("coming");
        if let Some((looks, at)) = last.take() {
            leave(popover, looks, at);
        }
    });
}

/// All that open from something in here, as a list of choices does.
pub fn pops_in(widget: &impl IsA<gtk::Widget>) {
    let mut next = widget.as_ref().first_child();
    while let Some(child) = next {
        match child.downcast_ref::<gtk::Popover>() {
            Some(popover) => pops(popover),
            None => pops_in(&child),
        }
        next = child.next_sibling();
    }
}

/// What it looked like stays in the window for a moment.
fn leave(popover: &gtk::Popover, looks: gsk::RenderNode, at: Point) {
    if !popover.settings().is_gtk_enable_animations() {
        return;
    }
    let window = popover.root().and_downcast::<adw::ApplicationWindow>();
    let Some(layers) = window.filter(|window| window.is_mapped()).and_then(|window| window.child()) else { return };
    let going: Going = glib::Object::new();
    going.set_can_target(false);
    going.set_can_focus(false);
    going.imp().shows.replace(Some((looks, at)));
    going.insert_before(&layers, None::<&gtk::Widget>);
    // With the window, if that goes first.
    let with = Cell::new(Some(layers.connect_destroy(clone!(
        #[weak]
        going,
        move |_| going.unparent()
    ))));
    going.add_tick_callback(move |going, clock| {
        let now = clock.frame_time();
        let began = going.imp().began.get().unwrap_or(now);
        going.imp().began.set(Some(began));
        let gone = (now - began) as f32 / GOES;
        if gone >= 1.0 {
            if let (Some(layers), Some(with)) = (going.parent(), with.take()) {
                layers.disconnect(with);
            }
            going.unparent();
            return glib::ControlFlow::Break;
        }
        going.imp().gone.set(gone);
        going.queue_draw();
        glib::ControlFlow::Continue
    });
}

/// Where its upper left corner was, as seen from the window.
fn place(popover: &gtk::Popover) -> Option<Point> {
    let popup = popover.surface()?.downcast::<gdk::Popup>().ok()?;
    let (left, top) = popover.surface_transform();
    let (x, y) = (popup.position_x() as f64 + left, popup.position_y() as f64 + top);
    let under = popover.parent()?.native()?;
    // One that opened on another.
    if let Some(under) = under.downcast_ref::<gtk::Popover>() {
        let (left, top) = under.surface_transform();
        let at = place(under)?;
        return Some(Point::new(at.x() + (x - left) as f32, at.y() + (y - top) as f32));
    }
    let (left, top) = under.surface_transform();
    Some(Point::new((x - left) as f32, (y - top) as f32))
}

glib::wrapper! {
    /// What's left of it.
    pub struct Going(ObjectSubclass<imp::Going>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Going {
        pub shows: RefCell<Option<(gsk::RenderNode, Point)>>,
        pub began: Cell<Option<i64>>,
        pub gone: Cell<f32>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Going {
        const NAME: &'static str = "TetherGoing";
        type Type = super::Going;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_accessible_role(gtk::AccessibleRole::Presentation);
        }
    }

    impl ObjectImpl for Going {}

    impl WidgetImpl for Going {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let Some((looks, at)) = &*self.shows.borrow() else { return };
            snapshot.push_opacity((1.0 - self.gone.get()).into());
            snapshot.translate(at);
            snapshot.append_node(looks);
            snapshot.pop();
        }
    }
}
