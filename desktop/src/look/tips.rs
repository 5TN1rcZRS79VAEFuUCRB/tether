//! Tooltips that know when to stay away.

use gtk::prelude::*;

/// Whether a menu or a list is open over `widget`'s window: it has the focus
/// then.
pub fn is_covered(widget: &impl IsA<gtk::Widget>) -> bool {
    let focus = widget.root().and_then(|window| window.focus());
    focus.is_some_and(|there| there.ancestor(gtk::Popover::static_type()).is_some())
}

/// Say this about `widget` while the pointer rests on it. GTK's own tooltips
/// come up over a menu that was opened there, too.
pub fn tip(widget: &impl IsA<gtk::Widget>, text: &str) {
    let text = text.to_owned();
    widget.set_has_tooltip(true);
    widget.connect_query_tooltip(move |widget, _, _, _, tooltip| {
        tooltip.set_text(Some(&text));
        !is_covered(widget)
    });
}
