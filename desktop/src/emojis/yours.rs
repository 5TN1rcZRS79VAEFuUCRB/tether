//! The page of the settings with this account's own emoji.

use std::rc::Rc;

use adw::prelude::*;
use gtk::{glib, glib::clone, pango};

use super::making;
use crate::{look, ui::Ui, zoom::px};

/// How large they are there.
const SIDE: i32 = 50;

/// All of them, and a tile to make another. `over`: the dialog it's in.
pub fn page(ui: &Rc<Ui>, over: &adw::Dialog) -> adw::NavigationPage {
    let grid = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .homogeneous(true)
        .min_children_per_line(2)
        .max_children_per_line(8)
        .row_spacing(px(9) as u32)
        .column_spacing(px(9) as u32)
        .css_classes(["own-emojis"])
        .build();
    let words = gtk::Label::builder().wrap(true).xalign(0.0).css_classes(["dim-label"]).build();
    let column = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(px(16))
        .margin_start(px(14))
        .margin_end(px(14))
        .margin_top(px(6))
        .margin_bottom(px(18))
        .build();
    column.append(&grid);
    column.append(&words);
    let scroller = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&column).build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&look::Melts::new(&scroller)));
    let page = adw::NavigationPage::builder().title("Your Emojis").child(&toolbar).build();

    let fill = clone!(
        #[weak]
        ui,
        #[weak]
        over,
        #[weak]
        grid,
        #[weak]
        words,
        move || fill(&ui, &over, &grid, &words)
    );
    fill();
    // Another device can add some, too.
    ui.emojis.when_changed(&grid, fill);
    page
}

fn fill(ui: &Rc<Ui>, over: &adw::Dialog, grid: &gtk::FlowBox, words: &gtk::Label) {
    look::turn(grid);
    let own = ui.emojis.own();
    grid.remove_all();
    let new = tile(&gtk::Image::builder().icon_name("list-add-symbolic").pixel_size(px(22)).build(), "New");
    new.add_css_class("new");
    new.connect_clicked(clone!(
        #[weak]
        ui,
        #[weak]
        over,
        move |_| making::make(&ui, over.upcast_ref(), "", |_| ())
    ));
    add(grid, &new);
    for emoji in own.iter() {
        let tile = tile(&ui.emojis.face(&ui.client, &emoji.id(), &emoji.name, px(SIDE)), &emoji.name);
        let emoji = emoji.clone();
        tile.connect_clicked(clone!(
            #[weak]
            ui,
            #[weak]
            over,
            move |_| making::change(&ui, over.upcast_ref(), &emoji)
        ));
        add(grid, &tile);
    }
    words.set_label(if own.is_empty() {
        "Pick a picture or a GIF and give it a name. Then you can use it in any chat, and as a reaction."
    } else {
        "Click one to change its name or delete it. They're on all your devices, end-to-end encrypted."
    });
}

fn tile(picture: &impl IsA<gtk::Widget>, name: &str) -> gtk::Button {
    let name = gtk::Label::builder().label(name).ellipsize(pango::EllipsizeMode::End).max_width_chars(1).build();
    let column = gtk::Box::new(gtk::Orientation::Vertical, px(8));
    picture.set_height_request(px(SIDE));
    picture.set_valign(gtk::Align::Center);
    column.append(picture);
    column.append(&name);
    column.set_valign(gtk::Align::Center);
    gtk::Button::builder().child(&column).width_request(px(108)).height_request(px(104)).build()
}

/// The buttons take the keyboard, not what's around each.
fn add(grid: &gtk::FlowBox, tile: &gtk::Button) {
    let around = gtk::FlowBoxChild::builder().child(tile).focusable(false).build();
    grid.append(&around);
}
