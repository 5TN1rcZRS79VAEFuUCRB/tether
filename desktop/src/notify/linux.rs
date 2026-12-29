//! Notifications over D-Bus (org.freedesktop.Notifications), as KDE, GNOME
//! and most other desktops show them. Asked directly instead of through
//! GLib, which can't show who wrote, photos, or a box to reply in.

use std::{
    collections::HashMap,
    future::Future,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use futures_util::StreamExt;
use gtk::{gdk, glib, prelude::*};
use tokio::sync::mpsc::UnboundedReceiver;
use zbus::{Connection, Variant as Value};

use super::{Card, Happened, Kind, Order, Press};
use crate::{APP_ID, rt};

/// A desktop that's just starting may take a while to answer; others that
/// never do shouldn't hold everything up.
const PATIENCE: Duration = Duration::from_secs(10);

/// After this they may be off the screen, and only in the list.
const FADES: Duration = Duration::from_secs(4);

/// Clicking the notification itself.
const OPEN: &str = "default";
/// KDE shows a text box for this one.
const REPLY: &str = "inline-reply";

#[zbus::proxy(
    interface = "org.freedesktop.Notifications",
    default_service = "org.freedesktop.Notifications",
    default_path = "/org/freedesktop/Notifications"
)]
trait Server {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: &str,
        replaces: u32,
        icon: &str,
        title: &str,
        body: &str,
        actions: &[&str],
        hints: HashMap<&str, Value<'_>>,
        timeout: i32,
    ) -> zbus::Result<u32>;
    fn close_notification(&self, id: u32) -> zbus::Result<()>;
    fn get_capabilities(&self) -> zbus::Result<Vec<String>>;
    /// KDE's "Do Not Disturb".
    #[zbus(property(emits_changed_signal = "false"))]
    fn inhibited(&self) -> zbus::Result<bool>;
}

pub fn start(orders: UnboundedReceiver<Order>, happened: async_channel::Sender<Happened>) {
    rt::runtime().spawn(async move {
        if let Err(error) = run(orders, happened).await {
            tracing::warn!("no notifications: {error}");
        }
    });
}

async fn run(mut orders: UnboundedReceiver<Order>, happened: async_channel::Sender<Happened>) -> zbus::Result<()> {
    let connection = Connection::session().await?;
    let server = ServerProxy::new(&connection).await?;
    // All in one, for their order: with a press there's a token just before
    // it, and just after it that the notification is gone.
    let mut signals = server.inner().receive_all_signals().await?;
    let mut owners = server.inner().receive_owner_changed().await?;
    let mut desk =
        Desk { connection, server, happened, can: None, up: HashMap::new(), photos: Photos::new(), token: None };
    loop {
        tokio::select! {
            order = orders.recv() => match order {
                Some(order) => desk.carry_out(order).await,
                None => return Ok(()),
            },
            Some(signal) = signals.next() => if let Err(error) = desk.hear(&signal).await {
                tracing::info!("notifications: {error}");
            },
            Some(_) = owners.next() => {
                // Another one, or the same afresh: none of them are up there.
                desk.can = None;
                desk.up.clear();
            },
        }
    }
}

/// The desktop knows, and has its own Do Not Disturb for that (see `inhibited`).
pub fn something_full_screen() -> bool {
    false
}

struct Up {
    id: u32,
    since: Instant,
    card: Card,
    photo: Option<PathBuf>,
}

struct Desk {
    connection: Connection,
    server: ServerProxy<'static>,
    happened: async_channel::Sender<Happened>,
    /// What this desktop's notifications can do, once asked.
    can: Option<Vec<String>>,
    /// Those that are up, by tag.
    up: HashMap<String, Up>,
    photos: Photos,
    /// Comes just before what was pressed.
    token: Option<(u32, String)>,
}

/// Wait, but not forever.
async fn patiently<T>(work: impl Future<Output = zbus::Result<T>>) -> Option<T> {
    match tokio::time::timeout(PATIENCE, work).await {
        Ok(Ok(done)) => Some(done),
        Ok(Err(error)) => {
            tracing::info!("notifications: {error}");
            None
        }
        Err(_) => {
            tracing::info!("notifications: the desktop doesn't answer");
            None
        }
    }
}

impl Desk {
    async fn tell(&self, happened: Happened) {
        let _ = self.happened.send(happened).await;
    }

    async fn carry_out(&mut self, order: Order) {
        match order {
            Order::Show(card) => {
                let tag = card.tag.clone();
                if self.show(*card).await.is_none() {
                    self.tell(Happened::NotShown(tag)).await;
                }
            }
            Order::Close(tag) => {
                if let Some(up) = self.up.remove(&tag) {
                    patiently(self.server.close_notification(up.id)).await;
                    self.photos.remove(up.photo);
                }
            }
            Order::Count(unread) => self.count(unread).await,
            Order::CloseAll(done) => {
                for (_, up) in self.up.drain() {
                    // Not waiting for an answer: Tether is on its way out.
                    let _ =
                        tokio::time::timeout(Duration::from_millis(100), self.server.close_notification(up.id)).await;
                }
                self.photos.clear();
                self.count(0).await;
                let _ = done.send(());
            }
        }
    }

    async fn show(&mut self, card: Card) -> Option<()> {
        if self.can.is_none() {
            self.can = patiently(self.server.get_capabilities()).await;
        }
        let can = self.can.as_ref()?;
        let can = |what: &str| can.iter().any(|can| can == what);
        let photo = card.photo.as_ref().filter(|_| can("body-images")).and_then(|photo| self.photos.keep(photo));
        let markup = can("body-markup");
        let mut body = card.text(
            photo.is_some(),
            |name| if markup { format!("<b>{}</b>", escaped(name)) } else { name.to_owned() },
            |text| if markup { escaped(text) } else { text.to_owned() },
        );
        if let Some(uri) = photo.as_ref().and_then(|photo| glib::filename_to_uri(photo, None).ok()) {
            if !body.is_empty() {
                body.push('\n');
            }
            body.push_str(&format!("<img src=\"{}\" alt=\"Photo\"/>", escaped(&uri)));
        }

        let mut actions = Vec::new();
        if can("actions") {
            actions.extend([OPEN, "Open"]);
            if card.reply.is_some() && can(REPLY) {
                actions.extend([REPLY, "Reply"]);
            }
            for (label, _) in &card.buttons {
                actions.extend([*label, *label]);
            }
        }
        let mut hints: HashMap<&str, Value<'_>> = HashMap::from([
            ("desktop-entry", APP_ID.into()),
            ("category", category(card.kind).into()),
            // Critical: it stays up as long as it rings.
            ("urgency", Value::from(if card.kind == Kind::Call { 2u8 } else { 1u8 })),
        ]);
        if card.sound {
            hints.insert("sound-name", "message-new-instant".into());
        } else {
            hints.insert("suppress-sound", true.into());
        }
        if let Some((_, name)) = &card.reply {
            hints.insert("x-kde-reply-placeholder-text", format!("Message {name}").into());
            hints.insert("x-kde-reply-submit-button-text", "Send".into());
        }
        if let Some(face) = &card.face {
            hints.insert("image-data", image(face));
        }
        // They come and go; the messages are in Tether.
        let timeout = if card.kind == Kind::Call { 0 } else { -1 };
        let before = self.up.remove(&card.tag);
        let mut replaces = before.as_ref().map_or(0, |up| up.id);
        if card.news && before.as_ref().is_some_and(|up| up.since.elapsed() > FADES) {
            // KDE changes one that has faded without showing it again.
            patiently(self.server.close_notification(replaces)).await;
            replaces = 0;
        }
        let own_sound = card.sound && !can("sound");
        let shown =
            patiently(self.server.notify("Tether", replaces, APP_ID, &card.title, &body, &actions, hints, timeout));
        let shown = shown.await;
        self.photos.remove(before.and_then(|up| up.photo));
        let Some(id) = shown else {
            self.photos.remove(photo);
            return None;
        };
        self.up.insert(card.tag.clone(), Up { id, since: Instant::now(), card, photo });
        // Desktops without the property have no such thing, or do the sound.
        if own_sound && !self.server.inhibited().await.unwrap_or(false) {
            self.tell(Happened::Chime).await;
        }
        Some(())
    }

    fn tag_of(&self, id: u32) -> Option<String> {
        self.up.iter().find(|(_, up)| up.id == id).map(|(tag, _)| tag.clone())
    }

    /// Something was done with one of ours: it's done its work, whether the
    /// desktop closes it by itself or not.
    async fn act(&mut self, id: u32, press: impl FnOnce(&Card) -> Option<Press>) {
        let Some(tag) = self.tag_of(id) else { return };
        let Some(press) = press(&self.up[&tag].card) else { return };
        let token = self.token.take().filter(|(of, _)| *of == id).map(|(_, token)| token);
        self.tell(Happened::Pressed { press, token }).await;
        self.carry_out(Order::Close(tag.clone())).await;
        self.tell(Happened::Dismissed(tag)).await;
    }

    async fn hear(&mut self, signal: &zbus::Message) -> zbus::Result<()> {
        let body = signal.body();
        match signal.header().member().map(|member| member.as_str()) {
            Some("ActivationToken") => self.token = Some(body.deserialize()?),
            Some("ActionInvoked") => {
                let (id, action): (u32, &str) = body.deserialize()?;
                self.pressed(id, action).await;
            }
            Some("NotificationReplied") => {
                let (id, text) = body.deserialize()?;
                self.replied(id, text).await;
            }
            Some("NotificationClosed") => {
                let (id, reason) = body.deserialize()?;
                self.closed(id, reason).await;
            }
            _ => {}
        }
        Ok(())
    }

    async fn pressed(&mut self, id: u32, action: &str) {
        self.act(id, |card| match action {
            OPEN => Some(card.open.clone()),
            _ => card.buttons.iter().find(|(label, _)| *label == action).map(|(_, press)| press.clone()),
        })
        .await;
    }

    async fn replied(&mut self, id: u32, text: String) {
        self.act(id, |card| {
            let (conversation, _) = card.reply.clone()?;
            Some(Press::Reply { conversation, text })
        })
        .await;
    }

    async fn closed(&mut self, id: u32, reason: u32) {
        let Some(tag) = self.tag_of(id) else { return };
        let up = self.up.remove(&tag);
        self.photos.remove(up.and_then(|up| up.photo));
        // Not when its time was up: nobody may have seen it.
        const BY_SOMEONE: u32 = 2;
        if reason == BY_SOMEONE {
            self.tell(Happened::Dismissed(tag)).await;
        }
    }

    /// The number on Tether's icon in the task bar or dock, for those that
    /// have one (KDE, and docks in Ubuntu's footsteps).
    async fn count(&self, unread: u32) {
        let properties: HashMap<&str, Value<'_>> =
            HashMap::from([("count", i64::from(unread).into()), ("count-visible", (unread > 0).into())]);
        let app = format!("application://{APP_ID}.desktop");
        let interface = "com.canonical.Unity.LauncherEntry";
        let path = "/xyz/_3500000/Tether/LauncherEntry";
        let sent = self.connection.emit_signal(None::<&str>, path, interface, "Update", &(app, properties)).await;
        if let Err(error) = sent {
            tracing::info!("couldn't put the count on the icon: {error}");
        }
    }
}

fn category(kind: Kind) -> &'static str {
    match kind {
        Kind::Message | Kind::Reaction | Kind::CallStarted => "im.received",
        Kind::Call => "call.incoming",
        Kind::MissedCall => "call.unanswered",
        Kind::Tether => "im",
    }
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Width, height, bytes a line, transparency, bits a colour, channels, pixels.
fn image(texture: &gdk::Texture) -> Value<'static> {
    let mut downloader = gdk::TextureDownloader::new(texture);
    downloader.set_format(gdk::MemoryFormat::R8g8b8a8);
    let (pixels, stride) = downloader.download_bytes();
    Value::from((texture.width(), texture.height(), stride as i32, true, 8i32, 4i32, pixels.to_vec()))
}

/// Photos in notifications, which only take them as files. They're kept in
/// memory (the runtime folder), readable by this user alone, and only for as
/// long as their notification is up.
struct Photos {
    folder: Option<PathBuf>,
    kept: u32,
}

impl Photos {
    fn new() -> Self {
        // A folder for each running copy (there's one per profile).
        let base = std::env::var_os("XDG_RUNTIME_DIR").map(|base| Path::new(&base).join("tether-photos"));
        if let Some(base) = &base {
            remove_leftovers(base);
        }
        let folder = base.map(|base| base.join(std::process::id().to_string()));
        Self { folder, kept: 0 }
    }

    fn keep(&mut self, photo: &gdk::Texture) -> Option<PathBuf> {
        let folder = self.folder.as_ref()?;
        self.kept += 1;
        let path = folder.join(format!("{}.png", self.kept));
        let written = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(folder).and_then(|()| {
            let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path)?;
            std::io::Write::write_all(&mut file, &photo.save_to_png_bytes())
        });
        written.inspect_err(|error| tracing::info!("no photo in a notification: {error}")).ok()?;
        Some(path)
    }

    fn remove(&self, photo: Option<PathBuf>) {
        if let Some(photo) = photo {
            let _ = std::fs::remove_file(photo);
        }
    }

    fn clear(&self) {
        if let Some(folder) = &self.folder {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

/// From copies of Tether that didn't get to clean up.
fn remove_leftovers(base: &Path) {
    for entry in std::fs::read_dir(base).into_iter().flatten().flatten() {
        let running = Path::new("/proc").join(entry.file_name()).exists();
        if !running {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn nobody_writes_markup() {
        assert_eq!(super::escaped("<b>1 & 2</b>"), "&lt;b&gt;1 &amp; 2&lt;/b&gt;");
    }
}
