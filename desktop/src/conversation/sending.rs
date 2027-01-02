//! Sending what's written and picked. It flies from there to its place in the
//! chat, and it's back where it was if it can't be sent.

use gtk::{
    graphene::{Point, Rect},
    pango,
};
use look::{Shade, Small, Stands, Start, Tile, What, Words};

use super::*;

/// Files are in the chat once they're encrypted.
const FILES: Duration = Duration::from_millis(2500);
/// With more lines than that, of so many letters, words would be all there is
/// to see on their way.
const LINES: usize = 30;
const LETTERS: usize = 45;
/// From so far above the end of the chat what's sent still flies there. From
/// further up all the others would pass right through it.
const NEARLY: i32 = 30;

/// What was sent, until it's in the chat.
pub(super) struct Going {
    /// The ids of its messages: one for each file.
    ids: Vec<String>,
    text: String,
    picked: Vec<Pending>,
    answered: Option<Message>,
}

impl ConversationView {
    pub(super) fn send_text(self: &Rc<Self>) {
        if let Some(recorder) = self.stop_recording() {
            return self.send_recording(recorder);
        }
        let Some(ui) = self.ui.upgrade() else { return };
        let buffer = self.input.buffer();
        let (start, end) = buffer.bounds();
        let text = buffer.text(&start, &end, false).trim().to_owned();
        let files = self.picked.borrow().len();
        if text.is_empty() && files == 0 {
            return;
        }
        let ids: Vec<String> = (0..files.max(1)).map(|_| format!("{:032x}", rand::random::<u128>())).collect();
        self.fly(&ui, &ids, &text);
        self.expect(if files > 0 { FILES } else { PATIENCE });
        buffer.set_text("");
        let picked = self.picked.take();
        if files > 0 {
            self.show_picked();
        }
        self.down_to_what_goes();
        let answered = self.answered();
        self.keep_draft();
        let going = Going { ids, text, picked, answered };
        glib::spawn_future_local(self.clone().send(ui, going));
    }

    /// Files go in the order they were picked; what's written goes with the
    /// last, right under them all.
    async fn send(self: Rc<Self>, ui: Rc<Ui>, going: Going) {
        let (client, id, ids, text) = (ui.client.clone(), self.id.clone(), going.ids.clone(), going.text.clone());
        let reply_to = going.answered.as_ref().map(|message| message.id.clone());
        let file = |Pending { name, mime, bytes, .. }: &Pending| {
            let content = Content::Bytes(bytes.to_vec());
            NewFile { name: name.clone(), mime: mime.clone(), content }
        };
        let files: Vec<NewFile> = going.picked.iter().map(file).collect();
        self.going.borrow_mut().push(going);
        let (sent, only_text) = (ids.clone(), files.is_empty());
        let result = rt::run(async move {
            let reply_to = reply_to.as_deref();
            if only_text {
                return client.send_as(sent.first().map(String::as_str), &id, &text, reply_to).await.map(drop);
            }
            let caption = (!text.is_empty()).then_some(text.as_str());
            client.send_files_as(&sent, &id, files, caption, reply_to).await
        })
        .await;
        let left = {
            let mut all = self.going.borrow_mut();
            all.iter().position(|going| going.ids == ids).map(|at| all.remove(at))
        };
        let Err(error) = result else { return };
        ui.toast(&if only_text { format!("Not sent: {error}") } else { error.to_string() });
        // Otherwise the chat says so, and offers to try again.
        let there = |id: &String| ui.client.message(&self.id, id).is_ok_and(|message| message.is_some());
        if let Some(going) = left.filter(|going| !going.ids.iter().any(there)) {
            self.give_back(going);
        }
    }

    /// What couldn't be sent is where it was again, before what has been
    /// written and picked since.
    fn give_back(self: &Rc<Self>, Going { text, picked, answered, .. }: Going) {
        let buffer = self.input.buffer();
        let (start, end) = buffer.bounds();
        let since = buffer.text(&start, &end, false);
        let both: Vec<&str> = [text.as_str(), &since].into_iter().filter(|text| !text.trim().is_empty()).collect();
        if !text.is_empty() {
            buffer.set_text(&both.join("\n"));
        }
        if !picked.is_empty() {
            self.picked.borrow_mut().splice(0..0, picked);
            self.show_picked();
        }
        if self.replying_to.borrow().is_none()
            && let Some(answered) = answered
        {
            self.set_reply(Some(&answered));
        }
        self.wait(false);
        self.air.give_up();
        if self.left.get() {
            self.stash();
        } else {
            self.keep_draft();
        }
    }

    /// These are in the chat now.
    pub(super) fn went(&self, shown: impl Fn(&str) -> bool) {
        self.going.borrow_mut().retain(|going| !going.ids.iter().any(|id| shown(id)));
    }

    /// The picture that was picked and sent as that message, small: it's here
    /// already.
    pub(super) fn sent_picture(&self, id: &str) -> Option<gdk::Texture> {
        let all = self.going.borrow();
        let of = |going: &Going| going.picked.get(going.ids.iter().position(|own| own == id)?)?.picture.clone();
        all.iter().find_map(of)
    }

    /// Something's being sent, and will be the newest message in a moment.
    /// Until then what it was written in doesn't get lower: the messages would
    /// drop into that room, only to be pushed up again right away.
    pub(super) fn expect(self: &Rc<Self>, patience: Duration) {
        let this = self.sent.get().wrapping_add(1);
        self.sent.set(this);
        self.wait(true);
        self.gently(true);
        let view = Rc::downgrade(self);
        glib::timeout_add_local_once(patience, move || {
            if let Some(view) = view.upgrade()
                && view.sent.get() == this
            {
                view.wait(false);
                view.air.give_up();
            }
        });
    }

    pub(super) fn wait(&self, waits: bool) {
        self.below().iter().for_each(|one| one.wait(waits));
    }

    /// Whether what's below the messages goes along with something that's sent.
    pub(super) fn gently(&self, gently: bool) {
        self.below().iter().for_each(|one| one.gently(gently));
    }

    /// Down to what's being sent, also from further up.
    pub(super) fn down_to_what_goes(self: &Rc<Self>) {
        self.new_from.take();
        self.head_for_newest();
        self.gentle.set(true);
    }

    /// The message that what's being sent answers; the next one doesn't.
    pub(super) fn answered(&self) -> Option<Message> {
        let answered = self.replying_to.borrow().clone();
        self.set_reply(None);
        answered
    }

    /// All that's to be sent sets out from where it is now, if things move
    /// here.
    fn fly(&self, ui: &Ui, ids: &[String], text: &str) {
        if !self.air.is_mapped() || !look::moves(&self.air) {
            return;
        }
        let mut pieces = Vec::new();
        if self.replying_to.borrow().is_some() {
            // Their name is where it's in the bar then, with their picture
            // before it.
            let at = Point::new(-px(23) as f32, self.reply_who.height() as f32 / 2.0);
            if let Some(at) = self.reply_who.compute_point(&self.air, &at) {
                let mut quote = Words::nowhere(at);
                quote.stands = Stands::Middle;
                pieces.push((What::Answered, Start::Words(quote)));
            }
        }
        let (mut shown, mut others) = (Vec::new(), Vec::new());
        for ((id, pending), tile) in ids.iter().zip(&*self.picked.borrow()).zip(self.tiles()) {
            if files::shows(&pending.mime, pending.bytes.len() as u64) {
                shown.push(tile);
            } else {
                others.push((What::File(id.clone()), Start::Picked(vec![tile])));
            }
        }
        if !shown.is_empty() {
            pieces.push((What::Pictures, Start::Picked(shown)));
        }
        pieces.append(&mut others);
        let near = self.until.get().is_none() && self.at() > self.end() - f64::from(px(NEARLY));
        let mut fades = Vec::new();
        if !text.is_empty()
            && let Some((words, flies)) = self.written(ui, text)
        {
            if flies { &mut pieces } else { &mut fades }.push((What::Words, Start::Words(words)));
        }
        if near {
            self.air.send(ids.to_vec(), pieces);
        } else {
            fades.append(&mut pieces);
        }
        self.air.fade(fades);
    }

    /// What's picked, as it's shown over the box, but without what takes it
    /// out again.
    fn tiles(&self) -> Vec<Tile> {
        let room = self.picked_row.ancestor(gtk::ScrolledWindow::static_type());
        let room = room.and_then(|room| room.compute_bounds(&self.air));
        let tile = |pending: &Pending, tile: gtk::Widget| {
            let all = tile.compute_bounds(&self.air)?;
            let looks = gtk::Snapshot::new();
            looks.append_color(&Shade::Higher.rgba(), &Rect::new(0.0, 0.0, all.width(), all.height()));
            let shown = tile.first_child()?;
            looks.translate(&shown.compute_point(&tile, &Point::zero())?);
            if let Some(shown) = look::looks_of(&shown) {
                looks.append_node(&shown);
            }
            let size = |picture: &gdk::Texture| (picture.width() as f32, picture.height() as f32);
            Some(Tile {
                all,
                shows: room.and_then(|room| room.intersection(&all)).unwrap_or(Rect::zero()),
                looks: looks.to_node()?,
                picture: pending.picture.as_ref().map(size),
            })
        };
        let shown = |pending: &Pending| pending.tile.borrow().as_ref()?.child();
        self.picked.borrow().iter().filter_map(|pending| tile(pending, shown(pending)?)).collect()
    }

    /// The words as they stand in the box, and whether they can fly.
    fn written(&self, ui: &Ui, text: &str) -> Option<(Words, bool)> {
        let (input, air) = (&self.input, &self.air);
        let room = self.typed.compute_bounds(air)?;
        let fades = || {
            let looks = gtk::Snapshot::new();
            looks.translate(&input.compute_point(air, &Point::zero())?);
            looks.append_node(&look::looks_of(input)?);
            let mut words = Words::nowhere(Point::zero());
            (words.before, words.room) = (looks.to_node(), Some(room));
            Some((words, false))
        };
        if is_high(text) {
            return fades();
        }
        // Drawn once more, as the cursor is in what's on the screen.
        let layout = input.create_pango_layout(Some(text));
        layout.set_wrap(pango::WrapMode::WordChar);
        layout.set_width((input.width() - CURSOR) * pango::SCALE);
        let (_, all) = layout.pixel_extents();
        let mut first = input.buffer().start_iter();
        while first.char().is_whitespace() && first.forward_char() {}
        let cell = input.iter_location(&first);
        let left = match pango::find_base_dir(text) {
            pango::Direction::Rtl => cell.x() + cell.width().max(0) - all.width(),
            _ => cell.x(),
        };
        let (x, y) = input.buffer_to_window_coords(gtk::TextWindowType::Widget, left, cell.y());
        let corner = input.compute_point(air, &Point::new(x as f32, y as f32))?;
        let (wide, high) = (all.width() as f32, all.height() as f32);
        let end = corner.y() + high;
        let mut words = Words::of(&layout, &input.color(), corner);
        if corner.y() < room.y() - 1.0 || end > room.y() + room.height() + 1.0 {
            if end > room.y() + room.height() + 1.0 {
                return fades();
            }
            words.stands = Stands::End;
            words.room = Some(room);
        }
        match words::formatted(text, &self.mentionable(ui), &ui.emojis.own()) {
            None => words.same = true,
            // Pictures come out of the names of those that somebody made.
            Some(shown) if shown.big => {
                words.stands = Stands::Middle;
                words.same = shown.emojis.is_empty();
                words.grow = Some(if shown.emojis.is_empty() { Small::Wide(wide) } else { Small::High(high) });
            }
            Some(_) => {}
        }
        Some((words, true))
    }
}

/// A text view keeps so many pixels for its cursor.
const CURSOR: i32 = 1;

fn is_high(text: &str) -> bool {
    text.lines().map(|line| 1 + line.chars().count() / LETTERS).sum::<usize>() > LINES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_fly_as_long_as_there_is_more_to_see() {
        assert!(!is_high("hey"));
        assert!(!is_high(&"a line\n".repeat(LINES)));
        assert!(is_high(&"a line\n".repeat(LINES + 1)));
        // The same without a break.
        assert!(!is_high(&"word ".repeat(200)));
        assert!(is_high(&"word ".repeat(300)));
        // Letters count, not how much room they take in memory.
        assert!(!is_high(&"жжжж ".repeat(200)));
    }
}
