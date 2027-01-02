//! Where photos and videos have their place on the window's pages. One that's
//! opened grows out of it, and goes back into it.

use std::{cell::RefCell, rc::Rc};

use gtk::{gdk, glib, graphene::Rect, prelude::*};

struct Known {
    /// What it is: the same wherever it's shown.
    what: String,
    widget: glib::WeakRef<gtk::Widget>,
    corner: f32,
    /// Has the page show that place.
    bring: Option<Rc<dyn Fn()>>,
}

thread_local! {
    static KNOWN: RefCell<Vec<Known>> = const { RefCell::new(Vec::new()) };
}

/// This is the place of `what` on its page, with corners that round.
pub fn remember(widget: &impl IsA<gtk::Widget>, what: &str, corner: i32) {
    KNOWN.with_borrow_mut(|known| {
        known.retain(|known| known.widget.upgrade().is_some_and(|other| other != *widget.as_ref()));
        let widget = widget.as_ref().downgrade();
        known.push(Known { what: what.to_owned(), widget, corner: corner as f32, bring: None });
    });
}

/// That shows this place on its page if it's out of sight there.
pub fn brought_by(widget: &impl IsA<gtk::Widget>, bring: impl Fn() + 'static) {
    KNOWN.with_borrow_mut(|known| {
        let mut all = known.iter_mut();
        if let Some(known) = all.find(|known| known.widget.upgrade().as_ref() == Some(widget.as_ref())) {
            known.bring = Some(Rc::new(bring));
        }
    });
}

/// Somebody looks at `what`, and nobody at the page: it can show that, so that
/// it has a place to go back to.
pub fn bring(what: &str, page: &impl IsA<gtk::Widget>, over: &impl IsA<gtk::Widget>) {
    if Place::find(what, page, over).is_some() {
        return;
    }
    let bring = KNOWN.with_borrow(|known| {
        let here = |widget: gtk::Widget| widget.is_mapped() && widget.is_ancestor(page);
        let known = known.iter().find(|known| known.what == what && known.widget.upgrade().is_some_and(here));
        known.and_then(|known| known.bring.clone())
    });
    if let Some(bring) = bring {
        bring();
    }
}

/// It has no place any more that it could go back into.
pub fn forget(what: &str) {
    KNOWN.with_borrow_mut(|known| known.retain(|known| known.what != what));
}

/// Where a picture lies, as seen from what's over the whole window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lies {
    /// All of its place, and what's to be seen of that: the rest may be under
    /// the edge of a list.
    pub all: Rect,
    pub seen: Rect,
    /// How round its corners are.
    pub corner: f32,
    /// The picture fills it, or else it's whole in the middle of it.
    pub fills: bool,
}

/// Something's place on a page.
#[derive(Debug, Clone)]
pub struct Place {
    widget: gtk::Widget,
    corner: f32,
}

impl Place {
    /// The one of `what` on that page of which there's most to see: none if
    /// that's so little that nobody would know where it goes.
    pub fn find(what: &str, page: &impl IsA<gtk::Widget>, over: &impl IsA<gtk::Widget>) -> Option<Self> {
        let places: Vec<Self> = KNOWN.with_borrow(|known| {
            let same = known.iter().filter(|known| known.what == what);
            same.filter_map(|known| Some(Self { widget: known.widget.upgrade()?, corner: known.corner })).collect()
        });
        let size = |rect: &Rect| rect.width() * rect.height();
        let here = places.into_iter().filter(|place| place.widget.is_mapped() && place.widget.is_ancestor(page));
        let seen = here.filter_map(|place| {
            let lies = place.lies(over)?;
            (size(&lies.seen) >= size(&lies.all) / 4.0).then(|| (size(&lies.seen), place))
        });
        seen.max_by(|one, other| one.0.total_cmp(&other.0)).map(|(_, place)| place)
    }

    /// Where it is at the moment.
    pub fn lies(&self, over: &impl IsA<gtk::Widget>) -> Option<Lies> {
        let all = self.widget.compute_bounds(over).filter(|all| all.width() > 0.0 && all.height() > 0.0)?;
        let mut seen = all;
        let mut around = self.widget.parent();
        while let Some(parent) = around {
            if parent.overflow() == gtk::Overflow::Hidden {
                seen = seen.intersection(&parent.compute_bounds(over)?)?;
            }
            around = parent.parent();
        }
        let picture = self.widget.downcast_ref::<gtk::Picture>();
        let fills = picture.is_some_and(|picture| picture.content_fit() == gtk::ContentFit::Cover);
        Some(Lies { all, seen, corner: self.corner, fills })
    }

    /// It's empty while what belongs there is somewhere else.
    pub fn show(&self, there: bool) {
        self.widget.set_opacity(f64::from(u8::from(there)));
    }

    pub fn is_there(&self) -> bool {
        self.widget.is_mapped()
    }

    /// What's to be seen in it at the moment: something that moves isn't at
    /// its beginning.
    pub fn picture(&self) -> Option<gdk::Texture> {
        self.widget.downcast_ref::<gtk::Picture>()?.paintable().and_downcast()
    }
}
