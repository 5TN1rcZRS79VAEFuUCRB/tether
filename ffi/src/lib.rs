//! Tether's client core for the Android and iOS apps.
//!
//! A thin layer over `tether-core` that UniFFI turns into Kotlin and Swift:
//! plain records and enums for what the apps show, one [`TetherClient`]
//! object for everything a signed-in device does, and an [`EventListener`]
//! the app implements to hear about changes. All the work runs on this
//! library's own tokio runtime; async functions can be awaited from any
//! Kotlin coroutine or Swift task.

use std::{
    collections::HashMap,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
};

use tokio::{
    runtime::Runtime,
    sync::broadcast::{Receiver, error::RecvError},
};

uniffi::setup_scaffolding!();

mod absent;
mod call;
mod panes;
mod types;
mod voice;

pub use absent::*;
pub use call::*;
pub use panes::*;
pub use types::*;
pub use voice::*;

fn runtime() -> &'static Runtime {
    static RUNTIME: OnceLock<Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("tether")
            .enable_all()
            .build()
            .expect("couldn't start Tether's runtime")
    })
}

/// Run `future` on Tether's runtime and wait for it from whatever runtime
/// the app polls with.
async fn run<T: Send + 'static>(future: impl Future<Output = T> + Send + 'static) -> T {
    match runtime().spawn(future).await {
        Ok(value) => value,
        Err(error) => std::panic::resume_unwind(error.into_panic()),
    }
}

/// The same for what keeps a processor busy.
async fn work<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    match runtime().spawn_blocking(work).await {
        Ok(value) => value,
        Err(error) => std::panic::resume_unwind(error.into_panic()),
    }
}

/// Where an account lives on this device.
#[derive(uniffi::Record)]
pub struct ClientConfig {
    pub server_url: String,
    /// A private folder for the encrypted database.
    pub data_dir: String,
    /// 32 random bytes, kept by the app in the platform's key store.
    pub db_key: Vec<u8>,
}

impl TryFrom<ClientConfig> for tether_core::ClientConfig {
    type Error = TetherError;

    fn try_from(config: ClientConfig) -> Result<Self, TetherError> {
        let db_key: [u8; 32] = config
            .db_key
            .try_into()
            .map_err(|_| TetherError::Invalid { message: "The database key must be 32 bytes.".into() })?;
        Ok(Self { server_url: config.server_url, data_dir: PathBuf::from(config.data_dir), db_key })
    }
}

/// Things the app hears about; see [`TetherClient::listen`].
#[uniffi::export(with_foreign)]
pub trait EventListener: Send + Sync {
    fn on_event(&self, event: Event);
}

/// Tells the app what happens. What it throws at one comes as a panic, and
/// mustn't keep the next from it.
async fn tell(mut events: Receiver<tether_core::Event>, listener: Arc<dyn EventListener>) {
    loop {
        let event = match events.recv().await {
            Ok(event) => event.into(),
            // Missed some: have the app reload everything.
            Err(RecvError::Lagged(_)) => Event::ConversationsChanged,
            Err(RecvError::Closed) => break,
        };
        let _ = catch_unwind(AssertUnwindSafe(|| listener.on_event(event)));
    }
}

/// Whether this device already has an account in `config.data_dir`.
#[uniffi::export]
pub fn account_exists(config: ClientConfig) -> Result<bool, TetherError> {
    Ok(tether_core::Client::exists(&config.try_into()?))
}

/// The initials and colours of someone, or a group, without a picture.
#[uniffi::export]
pub fn face_of(name: String) -> Face {
    tether_core::face(&name).into()
}

/// The number of the colour that goes with a name, the same on all devices.
/// It's for groups and strangers: whom one knows, `hues` has.
#[uniffi::export]
pub fn hue_of(name: String) -> u8 {
    tether_core::hue(&name)
}

/// What all the colours look like, by number.
#[uniffi::export]
pub fn hue_colours() -> Vec<HueColours> {
    (0..tether_core::HUES).map(|hue| tether_core::colours(hue).into()).collect()
}

/// From one colour to another, both included: straight over, and not through
/// grey. With `lingers` it stays with each of them for a while.
#[uniffi::export]
pub fn hue_way(from: HueTone, to: HueTone, lingers: bool) -> Vec<HueTone> {
    tether_core::way(from.into(), to.into(), lingers).into_iter().map(Into::into).collect()
}

/// How far the line of a voice message is from its middle at each turn, up to 1
/// and down to -1: one more than `pieces`, which are equally long.
#[uniffi::export]
pub fn swings(loudness: Vec<u8>, pieces: u32) -> Vec<f32> {
    tether_core::swings(&loudness, pieces as usize)
}

/// Whether what's pasted goes as a file beside what's `there` in the box, as
/// all of it would be too long for a message.
#[uniffi::export]
pub fn pasted_as_file(there: String, pasted: String) -> bool {
    tether_core::pasted_as_file(&there, &pasted)
}

/// The name of an emoji that somebody is writing after a ":", up to the cursor:
/// what `TetherClient::find_emoji` looks for.
#[uniffi::export]
pub fn emoji_before(text: String) -> Option<String> {
    tether_core::emoji::before(&text).map(str::to_owned)
}

/// The same once its second ":" has just been written, too: the emoji that takes
/// the place of it. The name of one of the account's `own` stays, and is a
/// picture once it's sent.
#[uniffi::export]
pub fn emoji_in_place(text: String, own: Vec<CustomEmoji>) -> Option<InPlace> {
    let own: Vec<_> = own.into_iter().map(Into::into).collect();
    let (emoji, letters) = tether_core::emoji_in_place(&text, &own)?;
    Some(InPlace { emoji: emoji.to_owned(), letters: letters as u32 })
}

/// Where the names of these are in a text, with their colons.
#[uniffi::export]
pub fn emoji_places(text: String, known: Vec<CustomEmoji>) -> Vec<TextPlace> {
    let is_known = |name: &str| known.iter().any(|emoji| emoji.name.eq_ignore_ascii_case(name));
    let names = tether_core::emoji::names(&text, is_known);
    let places = tether_core::emoji::counted(&text, &names, |piece| piece.encode_utf16().count());
    places.into_iter().map(|place| TextPlace { start: place.start as u32, end: place.end as u32 }).collect()
}

/// One to three emoji and nothing else, which are shown big. `emojis`: those in
/// it that somebody made.
#[uniffi::export]
pub fn few_emoji(text: String, emojis: Vec<CustomEmoji>) -> bool {
    let names: Vec<String> = emojis.into_iter().map(|emoji| emoji.name).collect();
    tether_core::emoji::few(&text, &names)
}

/// What an emoji of one's own can be called out of what somebody writes, for
/// the box its name goes in.
#[uniffi::export]
pub fn emoji_name(written: String) -> String {
    tether_core::name_letters(&written)
}

/// What to say about a name for one of the account's `own` emoji, while it's
/// written. `id`: the one it's for, if it's there already.
#[uniffi::export]
pub fn naming(name: String, own: Vec<CustomEmoji>, id: Option<String>) -> Naming {
    let own: Vec<_> = own.into_iter().map(Into::into).collect();
    tether_core::naming(&name, &own, id.as_deref()).into()
}

/// Those of `known` that are named in a text: what a message comes with that
/// an app shows before it's stored.
#[uniffi::export]
pub fn emojis_in(text: String, known: Vec<CustomEmoji>) -> Vec<CustomEmoji> {
    let known: Vec<_> = known.into_iter().map(Into::into).collect();
    tether_core::emojis_in(&text, &known).into_iter().map(Into::into).collect()
}

/// Whether a picture moves: a GIF or WebP with more than one in it.
#[uniffi::export]
pub fn picture_moves(file: Vec<u8>) -> bool {
    tether_core::shape::moves(&file)
}

/// The picture of one out of a file: the same, or a small GIF of one that moves
/// and is larger, which takes a moment. Make a small one of any other picture
/// first (PNG, at most 192 pixels a side).
#[uniffi::export]
pub async fn emoji_out_of(file: Vec<u8>) -> Result<Vec<u8>, TetherError> {
    Ok(work(move || tether_core::emoji_out_of(&file)).await?)
}

/// All the pictures of one that moves, each as large as fits into a square with
/// this side (in pixels): smaller if there are very many. Null for one that
/// doesn't move. It takes a moment: not on the main thread.
#[uniffi::export]
pub fn emoji_sheet(file: Vec<u8>, side: u32) -> Option<EmojiSheet> {
    tether_core::emoji_sheet(&file, side).map(Into::into)
}

/// What to call one that's made from this file. Empty when its name doesn't
/// say anything.
#[uniffi::export]
pub fn emoji_name_of_file(file: String) -> String {
    tether_core::name_of_file(&file)
}

/// See whether there's a Tether server at the address somebody typed. The
/// error says what's wrong with it.
#[uniffi::export]
pub async fn find_server(typed: String) -> Result<FoundServer, TetherError> {
    Ok(run(async move { tether_core::find_server(&typed).await }).await?.into())
}

/// Whether that looks like a server's address at all.
#[uniffi::export]
pub fn is_server_address(typed: String) -> bool {
    tether_core::server_url(&typed).is_some()
}

/// A server as people see it, without the `https://`.
#[uniffi::export]
pub fn server_name(url: String) -> String {
    tether_core::server_name(&url).to_owned()
}

/// A new account, with this device as its first. Some servers want an invite
/// code for it.
#[uniffi::export]
pub async fn register(
    config: ClientConfig,
    username: String,
    device_name: String,
    platform: String,
    invite_code: Option<String>,
) -> Result<Arc<TetherClient>, TetherError> {
    let config = config.try_into()?;
    let client = run(async move {
        tether_core::Client::register(config, &username, &device_name, &platform, invite_code.as_deref()).await
    })
    .await?;
    Ok(TetherClient::new(client))
}

/// Restore an account on this device with its recovery key. Every other
/// device of the account is signed out and removed.
#[uniffi::export]
pub async fn recover(
    config: ClientConfig,
    username: String,
    recovery_key: String,
    device_name: String,
    platform: String,
) -> Result<Arc<TetherClient>, TetherError> {
    let config = config.try_into()?;
    let client = run(async move {
        tether_core::Client::recover(config, &username, &recovery_key, &device_name, &platform).await
    })
    .await?;
    Ok(TetherClient::new(client))
}

/// Open the account already on this device.
#[uniffi::export]
pub async fn open(config: ClientConfig) -> Result<Arc<TetherClient>, TetherError> {
    let config = config.try_into()?;
    let client = run(async move { tether_core::Client::open(config).await }).await?;
    Ok(TetherClient::new(client))
}

/// Start linking this device to an account on another one: show
/// [`PendingLink::code`] as a QR code there, then wait.
#[uniffi::export]
pub async fn begin_link(
    config: ClientConfig,
    device_name: String,
    platform: String,
) -> Result<Arc<PendingLink>, TetherError> {
    let config = config.try_into()?;
    let pending = run(async move { tether_core::Client::begin_link(config, &device_name, &platform).await }).await?;
    Ok(Arc::new(PendingLink { code: pending.code(), pending: Mutex::new(Some(pending)) }))
}

#[derive(uniffi::Object)]
pub struct PendingLink {
    code: String,
    pending: Mutex<Option<tether_core::PendingLink>>,
}

#[uniffi::export]
impl PendingLink {
    /// What the other device scans or pastes.
    pub fn code(&self) -> String {
        self.code.clone()
    }

    /// Wait for the other device to approve. Works once.
    pub async fn wait(&self) -> Result<Arc<TetherClient>, TetherError> {
        let pending = self
            .pending
            .lock()
            .unwrap()
            .take()
            .ok_or_else(|| TetherError::Invalid { message: "This link was already used.".into() })?;
        let client = run(async move { pending.wait().await }).await?;
        Ok(TetherClient::new(client))
    }
}

/// A signed-in device.
#[derive(uniffi::Object)]
pub struct TetherClient {
    client: tether_core::Client,
    listeners: Mutex<Vec<tokio::task::JoinHandle<()>>>,
    stream: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl TetherClient {
    fn new(client: tether_core::Client) -> Arc<Self> {
        Arc::new(Self { client, listeners: Mutex::default(), stream: Mutex::default() })
    }
}

impl Drop for TetherClient {
    fn drop(&mut self) {
        for task in self.listeners.lock().unwrap().drain(..) {
            task.abort();
        }
        if let Some(stream) = self.stream.lock().unwrap().take() {
            stream.abort();
        }
    }
}

/// Run a core call that borrows the client on the runtime.
macro_rules! call {
    ($self:ident, |$client:ident| $body:expr) => {{
        let $client = $self.client.clone();
        run(async move { $body.await.map_err(TetherError::from) }).await
    }};
}

#[uniffi::export]
impl TetherClient {
    pub fn account(&self) -> Account {
        self.client.account().into()
    }

    /// What people call the server this account is on, if it isn't the usual
    /// one: the one this app uses unless told otherwise.
    pub fn other_server(&self, usual: String) -> Option<String> {
        self.client.other_server(&usual).map(str::to_owned)
    }

    /// What to send someone who isn't on Tether yet.
    pub fn invitation(&self, usual_server: String) -> String {
        self.client.invitation(&usual_server)
    }

    /// What to do with a device that's to be linked to this account.
    pub fn how_to_link(&self, usual_server: String) -> String {
        self.client.how_to_link(&usual_server)
    }

    /// Hear about new messages, calls and changes until the client goes away.
    pub fn listen(&self, listener: Arc<dyn EventListener>) {
        let task = runtime().spawn(tell(self.client.events(), listener));
        self.listeners.lock().unwrap().push(task);
    }

    /// Stay connected and receive messages live, until [`Self::disconnect`].
    pub fn connect(&self) {
        let mut stream = self.stream.lock().unwrap();
        if stream.as_ref().is_some_and(|task| !task.is_finished()) {
            return;
        }
        let _runtime = runtime().enter();
        *stream = Some(self.client.spawn_stream());
    }

    /// Stop the live connection, e.g. when the app goes to the background.
    /// Event listeners stay.
    pub fn disconnect(&self) {
        if let Some(stream) = self.stream.lock().unwrap().take() {
            stream.abort();
        }
    }

    /// Catch up with everything waiting on the server. What takes its time on
    /// a slow line isn't waited for: a live connection sees to it by itself.
    pub async fn sync(&self) -> Result<(), TetherError> {
        call!(self, |client| client.sync_messages())
    }

    /// Fetch people's new names and pictures. For when there's no live
    /// connection: in the background.
    pub async fn fetch_looks(&self) -> Result<(), TetherError> {
        call!(self, |client| client.fetch_looks())
    }

    /// Whether something said here (or done to a message) still has to reach
    /// the others.
    pub fn anything_to_send(&self) -> Result<bool, TetherError> {
        Ok(self.client.anything_to_send()?)
    }

    /// Catch up and send everything that's waiting, once: when the app is
    /// left, or was started in the background for it. Whether that was all.
    pub async fn finish_sending(&self) -> Result<bool, TetherError> {
        call!(self, |client| client.finish_sending())
    }

    /// Catch up, and say what to do to the notifications. For the iPhone's
    /// notification extension, which has no listener. Even when catching up
    /// fails halfway, what came is told.
    pub async fn sync_for_notifications(&self) -> Result<News, TetherError> {
        let mut events = self.client.events();
        let result = call!(self, |client| client.sync_for_notifications());
        let mut news = News { announced: Vec::new(), changed: Vec::new(), gone: Vec::new() };
        let mut rings = Vec::new();
        loop {
            match events.try_recv() {
                Ok(tether_core::Event::Announced { announcement }) => news.announced.push(announcement.into()),
                Ok(tether_core::Event::AnnouncementChanged { announcement }) => news.changed.push(announcement.into()),
                Ok(tether_core::Event::AnnouncementGone { conversation_id, id }) => {
                    news.gone.push(GoneAnnouncement { conversation_id, id });
                }
                Ok(tether_core::Event::Ring { conversation_id, call_id, .. }) => rings.push((conversation_id, call_id)),
                Ok(_) | Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => {}
                Err(_) => break,
            }
        }
        // Nothing rings here. If the phone does, the app takes this back.
        for (conversation_id, call_id) in rings {
            let instead = self.client.instead_of_ringing(&conversation_id, &call_id);
            news.announced.extend(instead.map(Into::into));
        }
        if news.announced.is_empty() {
            result?;
        }
        Ok(news)
    }

    /// What this device notifies about, and how.
    pub fn notification_settings(&self) -> NotificationSettings {
        self.client.notification_settings().into()
    }

    pub fn set_notification_settings(&self, settings: NotificationSettings) -> Result<(), TetherError> {
        Ok(self.client.set_notification_settings(settings.into())?)
    }

    /// How many unread messages there are, for the number on the app's icon.
    /// Muted conversations don't count.
    pub fn unread_total(&self) -> Result<u32, TetherError> {
        Ok(self.client.unread_total()?)
    }

    /// The newest release, if it's newer than `current_version` (the app's
    /// own). Asked of the Tether server only.
    pub async fn newer_release(&self, current_version: String) -> Result<Option<Release>, TetherError> {
        Ok(call!(self, |client| client.newer_release(&current_version))?.map(Into::into))
    }

    /// Download a newer release's app for Android into `folder`, which is for
    /// this alone, and return where it is. Fails unless it's a real release.
    pub async fn download_release(&self, release: Release, folder: String) -> Result<String, TetherError> {
        let release = tether_core::Release::from(release);
        let url = release.android_url.clone().ok_or(TetherError::NotFound { message: "The app".into() })?;
        let path = call!(self, |client| client.download_release(&release, &url, folder.as_ref()))?;
        Ok(path.display().to_string())
    }

    /// How many percent of it are here, meanwhile.
    pub fn release_downloaded(&self) -> Option<u8> {
        self.client.release_downloaded()
    }

    /// What's written but not sent, in every conversation.
    pub fn drafts(&self) -> Result<Vec<Draft>, TetherError> {
        Ok(self.client.drafts()?.into_iter().map(Into::into).collect())
    }

    /// Keep a draft in place of the conversation's last one; an empty one
    /// takes that away.
    pub fn keep_draft(&self, draft: Draft) -> Result<(), TetherError> {
        Ok(self.client.keep_draft(&draft.into())?)
    }

    pub fn conversations(&self) -> Result<Vec<Conversation>, TetherError> {
        let (mentioned, mut calls) = (self.client.mentioned()?, self.client.ongoing_calls()?);
        Ok(self
            .client
            .conversations()?
            .into_iter()
            .map(|conversation| {
                let (mentioned, call) = (mentioned.contains(&conversation.id), calls.remove(&conversation.id));
                Conversation::new(conversation, mentioned, call)
            })
            .collect())
    }

    pub fn conversation(&self, conversation_id: String) -> Result<Conversation, TetherError> {
        let mentioned = self.client.mentioned()?.contains(&conversation_id);
        let call = self.client.ongoing_calls()?.remove(&conversation_id);
        Ok(Conversation::new(self.client.conversation(&conversation_id)?, mentioned, call))
    }

    /// Newest last; `before` is a received_at to page back from.
    pub fn messages(
        &self,
        conversation_id: String,
        before: Option<i64>,
        limit: u32,
    ) -> Result<Vec<Message>, TetherError> {
        Ok(self.client.messages(&conversation_id, before, limit)?.into_iter().map(Into::into).collect())
    }

    /// One message, if it's here.
    pub fn message(&self, conversation_id: String, message_id: String) -> Result<Option<Message>, TetherError> {
        Ok(self.client.message(&conversation_id, &message_id)?.map(Into::into))
    }

    /// Messages with all of these words (or parts of words) in them, the
    /// newest first; in one conversation, or in all of them.
    pub fn search(&self, query: String, conversation_id: Option<String>, limit: u32) -> Result<Vec<Hit>, TetherError> {
        Ok(self
            .client
            .search(&query, conversation_id.as_deref(), limit as usize)?
            .into_iter()
            .map(Into::into)
            .collect())
    }

    /// How many messages there are from this one to the newest: what to
    /// load to show it.
    pub fn depth(&self, conversation_id: String, message_id: String) -> Result<Option<u32>, TetherError> {
        Ok(self.client.depth(&conversation_id, &message_id)?)
    }

    /// The oldest message you haven't read, if any: where you left off.
    pub fn first_unread(&self, conversation_id: String) -> Result<Option<String>, TetherError> {
        Ok(self.client.first_unread(&conversation_id)?)
    }

    /// A conversation's photos and videos, or its other files: the newest
    /// first, `limit` of them; `before` is a received_at to page back from.
    pub fn shared(
        &self,
        conversation_id: String,
        kind: SharedKind,
        before: Option<i64>,
        limit: u32,
    ) -> Result<Vec<Message>, TetherError> {
        Ok(self.client.shared(&conversation_id, kind.into(), before, limit)?.into_iter().map(Into::into).collect())
    }

    /// The links in a conversation, like `shared`.
    pub fn shared_links(
        &self,
        conversation_id: String,
        before: Option<i64>,
        limit: u32,
    ) -> Result<Vec<SharedLink>, TetherError> {
        Ok(self.client.shared_links(&conversation_id, before, limit)?.into_iter().map(Into::into).collect())
    }

    /// Send messages on to another conversation, as your own.
    pub async fn forward(
        &self,
        conversation_id: String,
        message_ids: Vec<String>,
        to: String,
    ) -> Result<(), TetherError> {
        call!(self, |client| client.forward(&conversation_id, &message_ids, &to))
    }

    pub fn mark_read(&self, conversation_id: String) -> Result<(), TetherError> {
        Ok(self.client.mark_read(&conversation_id)?)
    }

    /// Have a conversation stand out in this device's list again, to come
    /// back to, until it's read.
    pub fn mark_unread(&self, conversation_id: String) -> Result<(), TetherError> {
        Ok(self.client.mark_unread(&conversation_id)?)
    }

    /// Keep a conversation at the top of this device's list, or no longer.
    pub fn set_pinned(&self, conversation_id: String, pinned: bool) -> Result<(), TetherError> {
        Ok(self.client.set_pinned(&conversation_id, pinned)?)
    }

    /// Whether a conversation's messages notify on this device. Muted, they
    /// do again at `until` (ms), if given.
    pub fn set_muted(&self, conversation_id: String, muted: bool, until: Option<i64>) -> Result<(), TetherError> {
        Ok(self.client.set_muted(&conversation_id, muted, until)?)
    }

    pub fn person(&self, user_id: String) -> Result<Person, TetherError> {
        Ok(self.client.person(&user_id)?.into())
    }

    /// The colours of you and these people, and of those of the groups that
    /// have one of their own (names by id, both).
    pub fn hues(
        &self,
        people: HashMap<String, String>,
        groups: HashMap<String, String>,
    ) -> Result<GivenHues, TetherError> {
        Ok(self.client.hues(people, groups)?.into())
    }

    /// Somebody's picture, or a group's, as the RGBA bytes of a square: from
    /// now on they have its colour. Empty if it can't be read.
    pub fn look_at_picture(&self, id: String, rgba: Vec<u8>) -> Result<(), TetherError> {
        Ok(self.client.look_at_picture(&id, &rgba)?)
    }

    /// How loud to play those who aren't played as they're sent (1): 0 to 2,
    /// by their account's id, and by "ID/screen" the screen they share.
    pub fn volumes(&self) -> Result<HashMap<String, f64>, TetherError> {
        Ok(self.client.volumes()?)
    }

    /// Play them this loud in the next calls. Nobody stays silent, though.
    pub fn remember_volume(&self, whose: String, volume: f64) -> Result<(), TetherError> {
        Ok(self.client.remember_volume(&whose, volume)?)
    }

    pub async fn find_user(&self, username: String) -> Result<Person, TetherError> {
        Ok(call!(self, |client| client.find_user(&username))?.into())
    }

    pub fn safety_number(&self, user_id: String) -> Result<String, TetherError> {
        Ok(self.client.safety_number(&user_id)?)
    }

    pub fn set_verified(&self, user_id: String, verified: bool) -> Result<(), TetherError> {
        Ok(self.client.set_verified(&user_id, verified)?)
    }

    pub async fn block(&self, user_id: String) -> Result<(), TetherError> {
        call!(self, |client| client.block(&user_id))
    }

    pub async fn unblock(&self, user_id: String) -> Result<(), TetherError> {
        call!(self, |client| client.unblock(&user_id))
    }

    /// Everyone blocked here, by name.
    pub fn blocked(&self) -> Result<Vec<Person>, TetherError> {
        Ok(self.client.blocked()?.into_iter().map(Into::into).collect())
    }

    /// Say whether someone is using Tether on this device right now. While
    /// they are, the account's other devices don't notify them of messages.
    pub fn set_in_use(&self, in_use: bool) {
        self.client.set_in_use(in_use);
    }

    /// Tell whoever runs the server about someone. Only `messages` are shown
    /// to them; the rest stays end-to-end encrypted.
    pub async fn report(&self, user_id: String, reason: String, messages: Vec<String>) -> Result<(), TetherError> {
        call!(self, |client| client.report(&user_id, &reason, messages))
    }

    /// Delete this account from the server, for good; `username` is it typed
    /// out, to be sure. Then delete what's on this device.
    pub async fn delete_account(&self, username: String) -> Result<(), TetherError> {
        call!(self, |client| client.delete_account(&username))
    }

    /// This account's devices, this one first and the others by when they
    /// were last used. None from a server too old to say.
    pub async fn devices(&self) -> Result<Vec<Device>, TetherError> {
        let devices = call!(self, |client| client.devices())?;
        Ok(devices.into_iter().map(Into::into).collect())
    }

    /// Sign another of this account's devices out.
    pub async fn remove_device(&self, device_id: String) -> Result<(), TetherError> {
        call!(self, |client| client.remove_device(&device_id))
    }

    /// Take this device out of the account. Then delete what's on it. The
    /// last device can only go when there's a recovery key.
    pub async fn sign_out(&self) -> Result<(), TetherError> {
        call!(self, |client| client.sign_out())
    }

    /// Whether this device isn't part of the account any more. `SignedOut`
    /// says so when it happens (`ConversationsChanged` if it was a mistake).
    pub fn signed_out(&self) -> bool {
        self.client.signed_out()
    }

    /// Approve a device that showed a link code.
    pub async fn approve_link(&self, code: String) -> Result<(), TetherError> {
        call!(self, |client| client.approve_link(&code))
    }

    /// Tell the server where to send wake-up pushes (which carry no content).
    /// `app` is an Android app's Firebase project, or an iPhone app's bundle id.
    pub async fn register_push(
        &self,
        service: String,
        token: Option<String>,
        voip_token: Option<String>,
        app: Option<String>,
    ) -> Result<(), TetherError> {
        call!(self, |client| client.register_push(&service, token, voip_token, app))
    }

    /// Returns the new conversation's id.
    pub async fn start_dm(&self, username: String) -> Result<String, TetherError> {
        call!(self, |client| client.start_dm(&username))
    }

    pub async fn create_group(&self, name: String, usernames: Vec<String>) -> Result<String, TetherError> {
        call!(self, |client| client.create_group(&name, &usernames))
    }

    pub async fn add_members(&self, conversation_id: String, usernames: Vec<String>) -> Result<(), TetherError> {
        call!(self, |client| client.add_members(&conversation_id, &usernames))
    }

    pub async fn rename_group(&self, conversation_id: String, name: String) -> Result<(), TetherError> {
        call!(self, |client| client.rename_group(&conversation_id, &name))
    }

    pub async fn remove_member(&self, conversation_id: String, user_id: String) -> Result<(), TetherError> {
        call!(self, |client| client.remove_member(&conversation_id, &user_id))
    }

    pub async fn leave(&self, conversation_id: String) -> Result<(), TetherError> {
        call!(self, |client| client.leave(&conversation_id))
    }

    /// Take a conversation you're no longer in off the list, with everything
    /// in it on this device.
    pub fn forget(&self, conversation_id: String) -> Result<(), TetherError> {
        Ok(self.client.forget(&conversation_id)?)
    }

    pub fn accept_request(&self, conversation_id: String) -> Result<(), TetherError> {
        Ok(self.client.accept_request(&conversation_id)?)
    }

    pub async fn send_text(&self, conversation_id: String, text: String) -> Result<Message, TetherError> {
        Ok(call!(self, |client| client.send_text(&conversation_id, &text))?.into())
    }

    /// Send text answering message `reply_to`. An app that shows the message
    /// before it's stored says what its `id` is to be: 32 random hex digits.
    #[uniffi::method(default(id = None))]
    pub async fn send_reply(
        &self,
        conversation_id: String,
        text: String,
        reply_to: Option<String>,
        id: Option<String>,
    ) -> Result<Message, TetherError> {
        Ok(call!(self, |client| client.send_as(id.as_deref(), &conversation_id, &text, reply_to.as_deref()))?.into())
    }

    /// Try a message that wasn't sent once more.
    pub async fn resend(&self, conversation_id: String, message_id: String) -> Result<(), TetherError> {
        call!(self, |client| client.resend(&conversation_id, &message_id))
    }

    /// React with `emoji`, or with one that somebody made (its `id`), replacing
    /// your earlier reaction; null takes it away.
    pub async fn react(
        &self,
        conversation_id: String,
        message_id: String,
        emoji: Option<String>,
    ) -> Result<(), TetherError> {
        call!(self, |client| client.react(&conversation_id, &message_id, emoji.as_deref()))
    }

    /// Tell the others how far you've read; call while the chat is on screen.
    pub async fn send_read_receipt(&self, conversation_id: String) -> Result<(), TetherError> {
        call!(self, |client| client.send_read_receipt(&conversation_id))
    }

    /// Say whether you're typing; call as the text changes.
    pub async fn set_typing(&self, conversation_id: String, typing: bool) -> Result<(), TetherError> {
        call!(self, |client| client.set_typing(&conversation_id, typing))
    }

    /// Who's typing in a conversation right now.
    pub fn typing(&self, conversation_id: String) -> Vec<String> {
        self.client.typing(&conversation_id)
    }

    /// Send files in this order, shown together if there are several; the
    /// caption goes with the last, and what they answer with the first. They
    /// go on by themselves, also when nobody waits for this any more. An app
    /// that wants to know their messages again says what the `ids` are to be,
    /// one for each file, as in `send_reply`.
    #[uniffi::method(default(ids = []))]
    pub async fn send_files(
        &self,
        conversation_id: String,
        files: Vec<NewFile>,
        caption: Option<String>,
        reply_to: Option<String>,
        ids: Vec<String>,
    ) -> Result<(), TetherError> {
        let files = files.into_iter().map(Into::into).collect();
        call!(self, |client| {
            client.send_files_as(&ids, &conversation_id, files, caption.as_deref(), reply_to.as_deref())
        })
    }

    /// Send a voice message: an Ogg Opus (or MP4 AAC) recording, with how loud
    /// it was in all its `moments` as amplitudes of 1.
    pub async fn send_voice(
        &self,
        conversation_id: String,
        bytes: Vec<u8>,
        mime: String,
        duration_ms: u64,
        moments: Vec<f32>,
        reply_to: Option<String>,
    ) -> Result<Message, TetherError> {
        Ok(call!(self, |client| {
            client.send_voice(&conversation_id, &bytes, &mime, duration_ms, &moments, reply_to.as_deref())
        })?
        .into())
    }

    /// A new recovery key, to show once; any earlier one stops working.
    pub async fn set_up_recovery(&self) -> Result<String, TetherError> {
        call!(self, |client| client.set_up_recovery())
    }

    pub async fn turn_off_recovery(&self) -> Result<(), TetherError> {
        call!(self, |client| client.turn_off_recovery())
    }

    pub async fn recovery_enabled(&self) -> Result<bool, TetherError> {
        call!(self, |client| client.recovery_enabled())
    }

    /// Change your username: once a week, and the old one stays yours for 30 days.
    pub async fn change_username(&self, username: String) -> Result<(), TetherError> {
        call!(self, |client| client.change_username(&username))
    }

    /// Set your profile picture (a small square PNG or JPEG), or remove it with `None`.
    pub async fn set_picture(&self, image: Option<Vec<u8>>, mime: String) -> Result<(), TetherError> {
        call!(self, |client| client.set_picture(image.as_deref(), &mime))
    }

    /// Set or remove (`None`) a group's picture.
    pub async fn set_group_picture(
        &self,
        conversation_id: String,
        image: Option<Vec<u8>>,
        mime: String,
    ) -> Result<(), TetherError> {
        call!(self, |client| client.set_group_picture(&conversation_id, image.as_deref(), &mime))
    }

    /// Someone's profile picture, or a group's (by conversation id), once
    /// this device has it.
    pub fn picture(&self, id: String) -> Result<Option<Vec<u8>>, TetherError> {
        Ok(self.client.picture(&id)?)
    }

    /// This account's own emoji, the last one added first.
    pub fn own_emojis(&self) -> Result<Vec<CustomEmoji>, TetherError> {
        Ok(self.client.own_emojis()?.into_iter().map(Into::into).collect())
    }

    /// Make one out of a picture (see `emoji_out_of`): `:name:` is it from now
    /// on, on all of the account's devices.
    pub async fn add_emoji(&self, name: String, picture: Vec<u8>) -> Result<CustomEmoji, TetherError> {
        let client = self.client.clone();
        Ok(work(move || client.add_emoji(&name, &picture)).await?.into())
    }

    /// Keep one that somebody else made as one of this account's own, or call
    /// one that is something else.
    pub fn save_emoji(&self, id: String, name: String) -> Result<(), TetherError> {
        Ok(self.client.save_emoji(&id, &name)?)
    }

    /// It isn't one of this account's own any more. Where it was used it stays.
    pub fn remove_emoji(&self, id: String) -> Result<(), TetherError> {
        Ok(self.client.remove_emoji(&id)?)
    }

    /// What one looks like that somebody made.
    pub fn emoji_picture(&self, id: String) -> Result<EmojiPicture, TetherError> {
        Ok(self.client.emoji_picture(&id)?.into())
    }

    /// The emoji that `written` could be the start of (see `emoji_before`), at
    /// most `most`. This account's own come first.
    pub fn find_emoji(&self, written: String, most: u32) -> Result<Vec<OfferedEmoji>, TetherError> {
        Ok(self.client.find_emoji(&written, most as usize)?.into_iter().map(Into::into).collect())
    }

    /// Those used last on this device, the last one first.
    pub fn recent_emoji(&self, most: u32) -> Result<Vec<OfferedEmoji>, TetherError> {
        Ok(self.client.recent_emoji(most as usize)?.into_iter().map(Into::into).collect())
    }

    pub async fn download_attachment(&self, attachment: Attachment) -> Result<Vec<u8>, TetherError> {
        let attachment: tether_core::Attachment = attachment.into();
        call!(self, |client| client.download_attachment(&attachment))
    }

    /// Like `download_attachment`, for one that may be big.
    pub async fn open_attachment(&self, attachment: Attachment) -> Result<Arc<OpenFile>, TetherError> {
        Ok(Arc::new(OpenFile(self.download_attachment(attachment).await?)))
    }

    /// Whether this device has a file already, so opening it takes no download.
    pub fn is_here(&self, attachment: Attachment) -> bool {
        self.client.is_here(&attachment.into())
    }

    /// How many percent of a file are here, while it's being downloaded.
    pub fn downloaded(&self, attachment: Attachment) -> Option<u8> {
        self.client.downloaded(&attachment.into())
    }

    /// Fetch a conversation's recent pictures, videos and voice messages
    /// before someone scrolls to them. Call it when the conversation opens.
    pub async fn fetch_media(&self, conversation_id: String) -> Result<(), TetherError> {
        call!(self, |client| client.fetch_media(&conversation_id))
    }

    pub async fn edit_message(
        &self,
        conversation_id: String,
        message_id: String,
        text: String,
    ) -> Result<(), TetherError> {
        call!(self, |client| client.edit_message(&conversation_id, &message_id, &text))
    }

    pub async fn delete_message(&self, conversation_id: String, message_id: String) -> Result<(), TetherError> {
        call!(self, |client| client.delete_message(&conversation_id, &message_id))
    }

    pub async fn start_call(&self, conversation_id: String, video: bool) -> Result<CallJoin, TetherError> {
        Ok(call!(self, |client| client.start_call(&conversation_id, video))?.into())
    }

    pub async fn join_call(&self, conversation_id: String, call_id: String) -> Result<CallJoin, TetherError> {
        Ok(call!(self, |client| client.join_call(&conversation_id, &call_id))?.into())
    }

    /// The call's media key for the conversation's current members.
    pub fn call_key(&self, conversation_id: String, call_id: String) -> Result<CallKey, TetherError> {
        let (key, key_index) = self.client.call_key(&conversation_id, &call_id)?;
        Ok(CallKey { key, key_index })
    }

    pub async fn end_call(&self, conversation_id: String, call_id: String, declined: bool) -> Result<(), TetherError> {
        call!(self, |client| client.end_call(&conversation_id, &call_id, declined))
    }

    /// This device left a group's call that others may still be in.
    pub fn left_call(&self, conversation_id: String) {
        self.client.left_call(&conversation_id);
    }

    /// The call that's ringing now, if one is, as an `Event.ring`: for a phone
    /// that's woken to ring when `sync_for_notifications` has fetched the call
    /// already.
    pub fn ringing(&self) -> Result<Option<Event>, TetherError> {
        Ok(self.client.ringing()?.map(Into::into))
    }

    /// Ring somebody who isn't in a group's call yet.
    pub async fn ring(&self, conversation_id: String, call_id: String, user_id: String) -> Result<(), TetherError> {
        call!(self, |client| client.ring(&conversation_id, &call_id, &user_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Throws at the first.
    struct Clumsy(Mutex<Vec<String>>);

    impl EventListener for Clumsy {
        fn on_event(&self, event: Event) {
            let Event::Typing { conversation_id } = event else { return };
            let first = {
                let mut heard = self.0.lock().unwrap();
                heard.push(conversation_id);
                heard.len() == 1
            };
            assert!(!first, "no room for a notification");
        }
    }

    #[test]
    fn an_app_that_throws_hears_the_next_one() {
        let (sender, events) = tokio::sync::broadcast::channel(4);
        for chat in ["one", "two", "three"] {
            sender.send(tether_core::Event::Typing { conversation_id: chat.into() }).unwrap();
        }
        drop(sender);
        let listener = Arc::new(Clumsy(Mutex::default()));
        runtime().block_on(tell(events, listener.clone()));
        assert_eq!(*listener.0.lock().unwrap(), ["one", "two", "three"]);
    }

    #[test]
    fn ones_that_somebody_made_keep_their_ids() {
        let one = |id: &str, name: &str| CustomEmoji { id: id.repeat(32), name: name.into() };
        let (toast, crab) = (one("0a", "toast"), one("1b", "crab"));
        let own = || vec![toast.clone(), crab.clone()];
        assert_eq!(emojis_in("a :crab: on :fire:".into(), own()), std::slice::from_ref(&crab));
        assert!(few_emoji(":toast::crab:".into(), own()));
        // As apps count letters.
        let place = |start, end| TextPlace { start, end };
        assert_eq!(emoji_places("🔥é :Crab::toast: :no:".into(), own()), [place(4, 10), place(10, 17)]);
        assert_eq!(emoji_in_place("🔥 :tada:".into(), own()), Some(InPlace { emoji: "🎉".into(), letters: 6 }));
        assert_eq!(emoji_in_place(":crab:".into(), own()), None);
        // It's known by its id.
        let of = |id: Option<&str>| naming("crab".into(), own(), id.map(str::to_owned));
        assert_eq!((of(None).bad, of(Some(&toast.id)).bad, of(Some(&crab.id)).bad), (true, true, false));
    }
}
