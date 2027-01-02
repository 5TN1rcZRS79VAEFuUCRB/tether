//! Looking for a message in the open conversation: Ctrl+F, the newest match
//! first, and up and down through the rest.

use super::*;

/// More matches than this aren't counted.
const MOST: usize = 500;
/// How long typing pauses before it looks.
const PAUSE: Duration = Duration::from_millis(150);

pub(super) struct Finding {
    pub bar: look::Eased,
    entry: gtk::SearchEntry,
    count: gtk::Label,
    /// It comes in beside the entry, which makes room for it.
    counts: gtk::Revealer,
    older: gtk::Button,
    newer: gtk::Button,
    /// What was found, the newest first, and which of them is shown.
    hits: RefCell<Vec<String>>,
    at: Cell<usize>,
    /// Counts the searches: an answer to an old one is thrown away.
    asked: Cell<u64>,
    open: Cell<bool>,
}

impl Finding {
    pub fn new() -> Self {
        let entry = gtk::SearchEntry::builder().placeholder_text("Search in This Chat").search_delay(0).build();
        entry.set_hexpand(true);
        // As wide as what it may say, so that the entry holds still meanwhile.
        let count =
            gtk::Label::builder().css_classes(["dim-label", "numeric"]).width_chars(12).margin_start(px(6)).build();
        let counts =
            gtk::Revealer::builder().child(&count).transition_type(gtk::RevealerTransitionType::SlideLeft).build();
        let button = |icon: &str, tip: &str| {
            let button = gtk::Button::builder().icon_name(icon).tooltip_text(tip).css_classes(["flat"]).build();
            button.update_property(&[gtk::accessible::Property::Label(tip)]);
            button
        };
        let older = button("go-up-symbolic", "Older");
        let newer = button("go-down-symbolic", "Newer");
        let line = gtk::Box::builder().spacing(px(6)).css_classes(["finding"]).build();
        for widget in [entry.upcast_ref::<gtk::Widget>(), counts.upcast_ref(), older.upcast_ref(), newer.upcast_ref()] {
            line.append(widget);
        }
        // What's typed right after Ctrl+F arrives, as it has the keyboard from
        // the beginning.
        let bar = look::Eased::new(&adw::Clamp::builder().maximum_size(600).child(&line).build());
        bar.reveal(false);
        let (hits, at, asked, open) = (RefCell::default(), Cell::new(0), Cell::new(0), Cell::new(false));
        Self { bar, entry, count, counts, older, newer, hits, at, asked, open }
    }

    fn show_count(&self) {
        let found = self.hits.borrow().len();
        let looking = !self.entry.text().trim().is_empty();
        self.counts.set_reveal_child(looking);
        if looking {
            self.count.set_label(&match found {
                0 => "Nothing found".to_owned(),
                MOST => format!("{} of {MOST}+", self.at.get() + 1),
                _ => format!("{} of {found}", self.at.get() + 1),
            });
        }
        self.older.set_sensitive(self.at.get() + 1 < found);
        self.newer.set_sensitive(self.at.get() > 0);
    }
}

impl ConversationView {
    pub(super) fn add_finding(self: &Rc<Self>) {
        let finding = &self.finding;
        finding.show_count();
        finding.entry.connect_search_changed(clone!(
            #[weak(rename_to = view)]
            self,
            move |_| view.find()
        ));
        finding.entry.connect_stop_search(clone!(
            #[weak(rename_to = view)]
            self,
            move |_| view.close_find()
        ));
        // What was looked for goes with the bar, and is only forgotten then.
        finding.entry.connect_unmap(clone!(
            #[weak(rename_to = view)]
            self,
            move |entry| {
                if !view.finding.open.get() {
                    entry.set_text("");
                }
            }
        ));
        for (button, by) in [(&finding.older, 1), (&finding.newer, -1)] {
            button.connect_clicked(clone!(
                #[weak(rename_to = view)]
                self,
                move |_| view.find_step(by)
            ));
        }
        // Enter for the one before it, Shift+Enter back; the arrows too.
        let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
        keys.connect_key_pressed(clone!(
            #[weak(rename_to = view)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, state| {
                let shift = state.contains(gdk::ModifierType::SHIFT_MASK);
                match key {
                    gdk::Key::Return | gdk::Key::KP_Enter => view.find_step(if shift { -1 } else { 1 }),
                    gdk::Key::Up => view.find_step(1),
                    gdk::Key::Down => view.find_step(-1),
                    _ => return glib::Propagation::Proceed,
                }
                glib::Propagation::Stop
            }
        ));
        finding.entry.add_controller(keys);
    }

    pub fn open_find(&self) {
        self.finding.open.set(true);
        self.finding.bar.reveal(true);
        self.finding.entry.grab_focus();
        self.finding.entry.select_region(0, -1);
    }

    pub fn close_find(&self) {
        self.finding.open.set(false);
        self.finding.asked.set(self.finding.asked.get() + 1);
        self.finding.bar.reveal(false);
        self.focus_composer();
    }

    fn find(self: &Rc<Self>) {
        let asked = self.finding.asked.get() + 1;
        self.finding.asked.set(asked);
        let query = self.finding.entry.text().trim().to_owned();
        if query.is_empty() {
            self.finding.hits.borrow_mut().clear();
            self.finding.at.set(0);
            return self.finding.show_count();
        }
        glib::spawn_future_local(clone!(
            #[weak(rename_to = view)]
            self,
            async move {
                glib::timeout_future(PAUSE).await;
                let Some(ui) = view.ui.upgrade().filter(|_| view.finding.asked.get() == asked) else { return };
                let (client, id) = (ui.client.clone(), view.id.clone());
                // A long conversation takes a moment to go through.
                let found = gio::spawn_blocking(move || client.search(&query, Some(&id), MOST)).await;
                if view.finding.asked.get() != asked {
                    return;
                }
                match found {
                    Ok(Ok(hits)) => {
                        *view.finding.hits.borrow_mut() = hits.into_iter().map(|hit| hit.message.id).collect();
                        view.finding.at.set(0);
                        view.finding.show_count();
                        let first = view.finding.hits.borrow().first().cloned();
                        if let Some(first) = first {
                            view.show_message(&first);
                        }
                    }
                    Ok(Err(error)) => ui.toast(&error.to_string()),
                    Err(_) => {}
                }
            }
        ));
    }

    /// `by` more matches back in time.
    fn find_step(self: &Rc<Self>, by: isize) {
        let next = {
            let hits = self.finding.hits.borrow();
            // The first match is shown already, but may have been scrolled away from.
            self.finding.at.get().checked_add_signed(by).filter(|at| *at < hits.len()).map(|at| (at, hits[at].clone()))
        };
        if let Some((at, id)) = next {
            self.finding.at.set(at);
            self.finding.show_count();
            self.show_message(&id);
        }
    }
}
