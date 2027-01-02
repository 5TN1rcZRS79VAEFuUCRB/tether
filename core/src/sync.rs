//! Receiving: the inbox, the live stream, and the follow-up work they cause.

use std::{collections::BTreeSet, sync::atomic::Ordering, time::Duration};

use futures_util::{SinkExt, StreamExt};
use openmls::prelude::{tls_codec::Deserialize as _, *};
use rusqlite::{Connection, OptionalExtension, params};
use tether_proto::{self as proto, AckInbox, DeviceEvent, InboxItem, InboxKind, InboxPage, StreamEvent};
use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};

use crate::{
    backup::Unsaved,
    client::Client,
    error::{Error, Result},
    groups::{group_devices, join_config, load_group, member_ids, store_message},
    notify::Waiting,
    own::{self, Sign},
    payload::{self, Attachment, Body, CallAction, CustomEmoji, Envelope},
    provider::Provider,
    safely::{go_on, safely},
    todo::{self, Task, Todo},
    views::{CallRecord, ConversationKind, Event, Message, MessageBody, MessageStatus},
};

/// Calls older than this when they arrive don't ring.
const RING_WINDOW_MS: i64 = 60_000;
/// Two calls started in a conversation this close together are one: neither
/// knew of the other yet.
pub(crate) const AT_ONCE_MS: i64 = 10_000;

/// The messages that are calls, in the words of the index that has only those
/// (`messages_calls`): without it, all of a chat is read to find one.
pub(crate) const IS_CALL: &str = r#"substr(body, 1, 14) = '{"type":"call"' AND json_valid(body)"#;

/// Which `messages` are to be read by `me` (the parameter with this account):
/// what others wrote and is still there, but no calls you've heard of (see
/// [`StoredCall::is_news`]). A conversation's unread ones are the newest of
/// them.
pub(crate) fn to_read(messages: &str, me: &str) -> String {
    let of_call = |what: &str| format!("json_extract({messages}.body, '$.{what}')");
    let [joined, declined, waits, rang_at] =
        ["joined", "declined", "waits", "rang_at"].map(|what| of_call(&format!("record.{what}")));
    format!(
        r#"{messages}.sender_user_id NOT IN ({me}, '') AND {messages}.deleted = 0
           AND NOT (substr({messages}.body, 1, 14) = '{{"type":"call"' AND ({joined} IS 1 OR {declined} IS 1
                    OR {waits} IS 1 AND {ended} IS 1 AND {rang_at} IS NULL))"#,
        ended = of_call("ended"),
    )
}

/// How often the live connection is pinged, and how long it may stay
/// silent before it counts as dead (much less in tests that ask).
fn stream_timing() -> (Duration, Duration) {
    if std::env::var_os("TETHER_TEST_FAST_STREAM").is_some() {
        (Duration::from_millis(500), Duration::from_secs(2))
    } else {
        (Duration::from_secs(15), Duration::from_secs(35))
    }
}
/// How often a device that was signed out asks whether that's still so.
const SIGNED_OUT_CHECK_EVERY: Duration = Duration::from_secs(600);
/// How often the inbox is checked even without a notice.
const STREAM_CHECK_EVERY: Duration = Duration::from_secs(300);
/// How long a call has to join, before nobody being in it means it's over.
pub(crate) const CALL_STARTS_WITHIN_MS: i64 = 2 * 60 * 1000;
/// How long a notification waits for the new picture of whoever wrote.
const LOOKS_WITHIN: Duration = Duration::from_secs(3);

/// Do something, and keep trying while the server can't be reached: the notice
/// for it doesn't come twice.
async fn keep_trying<F>(what: &str, notice: &tokio::sync::Notify, does: impl Fn() -> F)
where
    F: Future<Output = Result<()>>,
{
    let mut backoff = Duration::from_secs(1);
    while let Err(error) = does().await {
        tracing::warn!("{what} failed: {error}");
        if !error.is_temporary() {
            return;
        }
        tokio::select! {
            _ = tokio::time::sleep(backoff) => {}
            _ = notice.notified() => {}
        }
        backoff = (backoff * 2).min(Duration::from_secs(30));
    }
}

/// Change what a message says. `at` is the server's time of that, `None` for
/// a change made here: the last one counts, in the server's order, so every
/// device ends up with the same. `emojis`: those that came with it.
pub(crate) fn apply_edit(
    connection: &Connection,
    conversation_id: &str,
    message_id: &str,
    editor: &str,
    text: &str,
    emojis: &[CustomEmoji],
    at: Option<i64>,
) -> Result<bool> {
    let body: Option<String> = connection
        .query_row(
            "SELECT body FROM messages WHERE group_id = ?1 AND id = ?2 AND sender_user_id = ?3 AND deleted = 0
             AND (?4 IS NULL OR edited_at IS NULL OR edited_at <= ?4)",
            params![conversation_id, message_id, editor, at],
            |row| row.get(0),
        )
        .optional()?;
    let Some(Ok(MessageBody::Text { reply_to, link, emojis: before, .. })) =
        body.map(|body| serde_json::from_str::<MessageBody>(&body))
    else {
        return Ok(false);
    };
    // The preview goes when its link does.
    let link = link.filter(|link| crate::link::has_link(text, &link.url));
    // An app from before emoji had pictures sends none along.
    let emojis = own::in_text(text, &[emojis, &before].concat());
    let body = serde_json::to_string(&MessageBody::Text { text: text.to_owned(), reply_to, link, emojis })
        .map_err(|error| Error::Invalid(error.to_string()))?;
    connection.execute(
        "UPDATE messages SET body = ?3, edited_at = ?4 WHERE group_id = ?1 AND id = ?2",
        params![conversation_id, message_id, body, at.unwrap_or_else(crate::now_ms)],
    )?;
    Ok(true)
}

/// Store `user`'s reaction to a message, or with `None`, take it back. `at` as
/// for `apply_edit`.
pub(crate) fn apply_reaction(
    connection: &Connection,
    conversation_id: &str,
    message_id: &str,
    user: &str,
    sign: Option<&Sign>,
    at: Option<i64>,
) -> Result<bool> {
    let time = at.unwrap_or_else(crate::now_ms);
    let there = connection
        .prepare_cached("SELECT 1 FROM messages WHERE group_id = ?1 AND id = ?2 AND deleted = 0")?
        .exists(params![conversation_id, message_id])?;
    if !there {
        return Ok(false);
    }
    // One taken back is kept as an empty one, so that an older history from
    // another device doesn't bring it back.
    let emoji = sign.map_or("", |sign| &sign.emoji);
    let custom = sign.and_then(|sign| serde_json::to_string(sign.custom.as_ref()?).ok());
    let changed = connection.execute(
        "INSERT INTO reactions (group_id, message_id, user_id, emoji, at, custom) VALUES (?1, ?2, ?3, ?4, ?5, ?7)
         ON CONFLICT (group_id, message_id, user_id) DO UPDATE SET
             emoji = excluded.emoji, at = excluded.at, custom = excluded.custom
         WHERE ?6 OR at <= excluded.at",
        params![conversation_id, message_id, user, emoji, time, at.is_none(), custom],
    )?;
    Ok(changed > 0)
}

/// Note that `reader` has read up to `until`. When it's this account (on
/// another device), what's unread here follows.
pub(crate) fn apply_read(
    connection: &Connection,
    me: &str,
    conversation_id: &str,
    reader: &str,
    until: i64,
) -> Result<bool> {
    let changed = connection.execute(
        "INSERT INTO read_marks (group_id, user_id, until) VALUES (?1, ?2, ?3)
         ON CONFLICT (group_id, user_id) DO UPDATE SET until = excluded.until WHERE excluded.until > read_marks.until",
        params![conversation_id, reader, until],
    )?;
    if reader == me {
        // It can be older than what was read here meanwhile, which stays read.
        // The mark may be here already, with the other device's history.
        connection.execute(
            &format!(
                "UPDATE conversations SET read_sent = MAX(read_sent, ?3),
                 marked = CASE WHEN read_sent < ?3 THEN 0 ELSE marked END,
                 unread = MIN(unread, (SELECT COUNT(*) FROM messages
                                       WHERE group_id = ?1 AND received_at > ?3 AND {}))
                 WHERE group_id = ?1",
                to_read("messages", "?2")
            ),
            params![conversation_id, me, until],
        )?;
    }
    Ok(changed > 0 || reader == me)
}

pub(crate) fn apply_delete(
    connection: &Connection,
    me: &str,
    conversation_id: &str,
    message_id: &str,
    deleter: &str,
) -> Result<bool> {
    // Nobody has to read it any more.
    let came: Option<i64> = connection
        .query_row(
            &format!(
                "SELECT received_at FROM messages WHERE group_id = ?1 AND id = ?2 AND sender_user_id = ?3 AND {}",
                to_read("messages", "?4")
            ),
            params![conversation_id, message_id, deleter, me],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(came) = came {
        count_again(connection, me, conversation_id, came, false)?;
    }
    let changed = connection.execute(
        "UPDATE messages SET deleted = 1, edited_at = NULL, body = '{\"type\":\"deleted\"}'
         WHERE group_id = ?1 AND id = ?2 AND sender_user_id = ?3",
        params![conversation_id, message_id, deleter],
    )?;
    if changed > 0 {
        connection.execute(
            "DELETE FROM reactions WHERE group_id = ?1 AND message_id = ?2",
            params![conversation_id, message_id],
        )?;
    }
    Ok(changed > 0)
}

pub(crate) fn sender_of(credential: &Credential) -> Option<(String, String)> {
    BasicCredential::try_from(credential.clone())
        .ok()
        .and_then(|credential| proto::parse_credential_identity(credential.identity()))
}

/// Who something says it's from has to be who the server says sent it.
fn check_sender(item: &InboxItem, named: Option<&(String, String)>) -> Result<()> {
    match named {
        Some((user, device)) if *user == item.sender_user_id && *device == item.sender_device_id => Ok(()),
        _ => Err(Error::Crypto("it says it's from somebody else than who sent it".into())),
    }
}

/// This device isn't in a conversation any more: nobody there is waiting for
/// anything from it.
pub(crate) fn leave_behind(connection: &Connection, conversation_id: &str) -> Result<()> {
    connection.execute("UPDATE conversations SET state = 'left' WHERE group_id = ?1", params![conversation_id])?;
    todo::drop_for(connection, conversation_id)
}

pub(crate) fn add_notice(
    connection: &Connection,
    conversation_id: &str,
    text: String,
    at: Option<i64>,
    events: &mut Vec<Event>,
) -> Result<()> {
    // Who joins or leaves a merged conversation doesn't matter to the one shown.
    if crate::merge::is_merged(connection, conversation_id)? {
        return Ok(());
    }
    let time = match at {
        Some(at) => crate::groups::free_time(connection, conversation_id, at)?,
        None => crate::groups::time_for_new(connection, conversation_id)?,
    };
    let message = Message {
        id: uuid::Uuid::new_v4().simple().to_string(),
        conversation_id: conversation_id.to_owned(),
        sender_user_id: String::new(),
        sender_username: String::new(),
        outgoing: false,
        sent_at: time,
        received_at: time,
        body: MessageBody::Notice { text },
        status: MessageStatus::Received,
        edited: false,
        reactions: Vec::new(),
        seen_by: 0,
        readers: Vec::new(),
        reply: None,
        uploaded: None,
    };
    store_message(connection, &message)?;
    events.push(Event::Message { message, silent: false });
    Ok(())
}

/// Another device of yours chose to talk to someone, so you know them here too.
fn now_contact(connection: &Connection, user_id: &str) -> Result<()> {
    connection.execute("UPDATE users SET contact = 1 WHERE user_id = ?1 AND blocked = 0", params![user_id])?;
    if crate::client::person(connection, user_id)?.is_none() {
        todo::add(connection, Task::Contact, "", user_id, "")?;
    }
    Ok(())
}

/// Who's at the start of a group's tree: who made it, unless they left it.
fn first_member(group: &MlsGroup) -> Option<String> {
    let first = group.members().find(|member| member.index.u32() == 0)?;
    let credential = BasicCredential::try_from(first.credential).ok()?;
    Some(proto::parse_credential_identity(credential.identity())?.0)
}

pub(crate) fn username_or(connection: &Connection, user_id: &str, fallback: &str) -> String {
    connection
        .query_row("SELECT username FROM users WHERE user_id = ?1", params![user_id], |row| row.get(0))
        .optional()
        .ok()
        .flatten()
        .unwrap_or_else(|| fallback.to_owned())
}

impl Client {
    /// Fetch and apply everything waiting on the server, and do everything it
    /// calls for.
    pub async fn sync(&self) -> Result<()> {
        let result = self.fetch_messages().await?;
        let looked = self.fetch_looks().await;
        self.share_history().await;
        result.and(looked)
    }

    /// Fetch and apply everything waiting on the server, then do what it
    /// calls for (such as adding a new device to conversations), but for what
    /// takes its time on a slow line: whoever waits for messages doesn't wait
    /// for that. The live connection sees to it by itself.
    pub async fn sync_messages(&self) -> Result<()> {
        self.fetch_messages().await?
    }

    /// See `sync_messages`. The inner result is about what they call for.
    async fn fetch_messages(&self) -> Result<Result<()>> {
        let result = {
            let _op = self.inner.op.lock().await;
            self.sync_inbox_locked().await?;
            self.inner.looks.notify_one();
            self.inner.history.notify_one();
            let result = self.run_follow_ups().await;
            self.merge_duplicates();
            result
        };
        if let Err(error) = self.send_ready().await {
            tracing::info!("messages are still waiting: {error}");
            self.inner.outbox.notify_one();
        }
        Ok(result)
    }

    /// Catch up, and see what those who wrote look like: for the iPhone's
    /// notification extension. It has little time, and shows nothing before
    /// this is done.
    pub async fn sync_for_notifications(&self) -> Result<()> {
        let result = self.fetch_messages().await?;
        // Else the app fetches them, as it does the emoji.
        let _ = tokio::time::timeout(LOOKS_WITHIN, self.fetch_new(&[&[Task::Name], &[Task::Picture]])).await;
        result
    }

    /// What people are called, and what they and their emoji look like, if
    /// that's new.
    pub async fn fetch_looks(&self) -> Result<()> {
        self.fetch_new(&[&[Task::Name], &[Task::Picture], &[Task::Emoji]]).await
    }

    async fn fetch_new(&self, what: &[&[Task]]) -> Result<()> {
        // Nothing twice.
        let _one = self.inner.looking.lock().await;
        self.run_tasks(what, None).await
    }

    /// Show a second direct conversation with the same person as one.
    fn merge_duplicates(&self) {
        let merged = {
            let connection = self.db();
            let provider = Provider::new(self.crypto(), &connection);
            let me = &self.account().user_id;
            crate::merge::let_contacts_in(&provider, &connection, me)
                .and_then(|let_in| Ok(crate::merge::merge_duplicate_dms(&provider, &connection, me)? || let_in))
        };
        match merged {
            Ok(true) => self.emit(Event::ConversationsChanged),
            Ok(false) => {}
            Err(error) => tracing::warn!("couldn't merge conversations: {error}"),
        }
    }

    /// Apply waiting inbox items. Caller holds the op lock.
    ///
    /// New messages are told about once everything waiting is in: a phone
    /// catching up gets the messages before the "read" from the computer that
    /// already showed them, and shouldn't notify about those.
    pub(crate) async fn sync_inbox_locked(&self) -> Result<()> {
        let mut waiting = Waiting::default();
        let result = self.drain_inbox(&mut waiting).await;
        // Someone who writes for the first time: who are they?
        let strangers = waiting.strangers(&self.db());
        for user in strangers {
            let found = tokio::time::timeout(Duration::from_secs(5), self.refresh_user(&user)).await;
            if let Err(error) = found.unwrap_or_else(|_| Err(Error::Network("no answer".into()))) {
                tracing::warn!("couldn't look up who wrote: {error}");
            }
        }
        let events = waiting.finish(&self.db(), &self.me());
        for event in events {
            self.emit(event);
        }
        result
    }

    async fn drain_inbox(&self, waiting: &mut Waiting) -> Result<()> {
        // What another process applied, this one's app hasn't been told.
        if self.inbox_seq()? > self.inner.applied.load(Ordering::SeqCst) {
            self.emit(Event::ConversationsChanged);
            self.not_saved(Unsaved::Came);
        }
        let result = self.drain_pages(waiting).await;
        self.inner.applied.store(self.inbox_seq()?, Ordering::SeqCst);
        result
    }

    async fn drain_pages(&self, waiting: &mut Waiting) -> Result<()> {
        loop {
            let after = self.inbox_seq()?;
            // A connection that died unnoticed would otherwise hold this up for minutes.
            let path = format!("/v1/inbox?after={after}");
            let page: InboxPage = tokio::time::timeout(Duration::from_secs(30), self.api().get(&path))
                .await
                .map_err(|_| Error::Network("no answer".into()))??;
            let Some(last) = page.items.last().map(|item| item.seq) else {
                return Ok(());
            };
            for item in &page.items {
                if item.seq <= self.inbox_seq()? {
                    continue;
                }
                let events = self.apply_item(item)?;
                for event in events {
                    if let Some(event) = waiting.take(event, item.silent) {
                        self.emit(event);
                    }
                }
            }
            self.api().post_empty("/v1/inbox/ack", &AckInbox { seq: last }).await?;
            if !page.more {
                return Ok(());
            }
        }
    }

    fn inbox_seq(&self) -> Result<u64> {
        Ok(self.db().query_row("SELECT inbox_seq FROM account WHERE id = 1", [], |row| row.get::<_, i64>(0))? as u64)
    }

    /// Apply one item and record that it's done, all or nothing. An item that
    /// can't be applied is logged and skipped, so it can't block the inbox.
    /// Fails only when the database can't be written (a full disk, say): then
    /// the item stays on the server, for later. Skipping a change to a group
    /// for that would leave this device out of it for good.
    fn apply_item(&self, item: &InboxItem) -> Result<Vec<Event>> {
        let mut events = Vec::new();
        let mut connection = self.db();
        let result = safely(|| {
            let transaction = connection.transaction()?;
            self.apply_item_in(&transaction, item, &mut events)?;
            transaction.execute("UPDATE account SET inbox_seq = ?1 WHERE id = 1", params![item.seq as i64])?;
            transaction.commit()?;
            Ok(())
        });
        if let Err(error) = result {
            if matches!(error, Error::StorageUnavailable(_)) {
                return Err(error);
            }
            tracing::warn!(seq = item.seq, kind = ?item.kind, group = %item.group_id, "skipping an inbox item: {error}");
            events.clear();
            let missed = match &error {
                // A group this device never got into.
                Error::NotFound(_) => false,
                Error::Crypto(what) if what == crate::behind::UNREADABLE => true,
                // Nothing after a change can be read without it.
                _ => item.kind == InboxKind::Commit,
            };
            if missed {
                crate::behind::lost_track(&connection, &item.group_id)?;
            }
            connection.execute("UPDATE account SET inbox_seq = ?1 WHERE id = 1", params![item.seq as i64])?;
        }
        Ok(events)
    }

    fn apply_item_in(&self, connection: &Connection, item: &InboxItem, events: &mut Vec<Event>) -> Result<()> {
        match item.kind {
            InboxKind::Welcome => self.apply_welcome(connection, item, events),
            InboxKind::Commit | InboxKind::Message => self.apply_group_message(connection, item, events),
            InboxKind::DeviceAdded => {
                if item.sender_user_id == self.account().user_id {
                    todo::add(connection, Task::OwnDevices, "", "", "")?;
                } else if connection
                    .query_row(
                        "SELECT 1 FROM rejoins WHERE group_id = ?1 AND user_id = ?2",
                        params![item.group_id, item.sender_user_id],
                        |_| Ok(()),
                    )
                    .optional()?
                    .is_some()
                {
                    // Someone who restored their account is back: add their
                    // new device, as only they can have (its certificate is
                    // checked against their identity key).
                    todo::add(connection, Task::AddBack, &item.group_id, &item.sender_user_id, "")?;
                }
                Ok(())
            }
            InboxKind::DeviceRemoved => {
                if let Some((user, device)) = proto::parse_credential_identity(&item.payload) {
                    // Someone else in the conversation: they may come back on
                    // a restored account.
                    let provider = Provider::new(self.crypto(), connection);
                    let me = self.account();
                    if user != me.user_id
                        && crate::groups::member_ids(&provider, connection, &item.group_id).contains(&user)
                    {
                        connection.execute(
                            "INSERT OR IGNORE INTO rejoins (group_id, user_id) VALUES (?1, ?2)",
                            params![item.group_id, user],
                        )?;
                        let own = (me.user_id.as_str(), me.device_id.as_str());
                        crate::missed::gone(&provider, connection, &item.group_id, (&user, &device), own)?;
                    }
                    todo::add(connection, Task::GoneDevice, &item.group_id, &user, &device)?;
                }
                Ok(())
            }
        }
    }

    fn apply_welcome(&self, connection: &Connection, item: &InboxItem, events: &mut Vec<Event>) -> Result<()> {
        let provider = Provider::new(self.crypto(), connection);
        let MlsMessageBodyIn::Welcome(welcome) =
            MlsMessageIn::tls_deserialize_exact(&item.payload).map_err(Error::crypto)?.extract()
        else {
            return Err(Error::Crypto("expected a Welcome".into()));
        };
        // Rejoining a conversation this device left: drop the old state first.
        if let Ok(mut old) = load_group(&provider, &item.group_id) {
            old.delete(provider.storage()).map_err(Error::crypto)?;
        }
        // Whoever has been in it for a while came with keys that were only good
        // for adding them back then (up to 0.2.51: for 84 days).
        let welcome = StagedWelcome::build_from_welcome(&provider, &join_config(), welcome)
            .map_err(Error::crypto)?
            .skip_lifetime_validation()
            .build()
            .map_err(Error::crypto)?;
        let from = sender_of(welcome.welcome_sender().map_err(Error::crypto)?.credential());
        check_sender(item, from.as_ref())?;
        let group = welcome.into_group(&provider).map_err(Error::crypto)?;
        let id = hex::encode(group.group_id().as_slice());
        if id != item.group_id {
            return Err(Error::Crypto("the Welcome is for a different conversation".into()));
        }
        let users: BTreeSet<String> = group_devices(&group).into_iter().map(|(user, _)| user).collect();
        let me = &self.account().user_id;
        let others: Vec<&String> = users.iter().filter(|user| *user != me).collect();
        // One that another device of yours began: whoever was in it from the
        // start, you chose. That device may also just be adding this new one
        // to all it's in, requests as well.
        let begun = item.sender_user_id == *me && first_member(&group).as_ref() == Some(me);
        if begun && group.epoch().as_u64() == 1 {
            for user in &others {
                now_contact(connection, user)?;
            }
        }
        let was_behind = crate::behind::back_in(connection, &id)?;
        crate::behind::came_in(connection, &group, (me, &self.account().device_id), item.server_time)?;
        if was_behind && todo::is_there(connection, Task::Leave, &id, "")? {
            // Only to be able to say it's leaving.
            return Ok(());
        }
        // Otherwise it's open if someone you know sent it, or is in it with a
        // device this one knows. The rest comes once those have been looked up
        // (`let_contacts_in`). Your own other device has looked already.
        let devices = crate::merge::devices_in(connection, &group)?;
        let is_there = |user: &str| {
            [me.as_str(), user].contains(&item.sender_user_id.as_str())
                || devices.iter().any(|(theirs, known)| *known && theirs == user)
        };
        let trusted = begun
            || others.iter().any(|user| {
                is_there(user)
                    && connection
                        .query_row(
                            "SELECT contact FROM users WHERE user_id = ?1 AND blocked = 0",
                            params![user],
                            |row| row.get::<_, bool>(0),
                        )
                        .optional()
                        .ok()
                        .flatten()
                        .unwrap_or(false)
            });
        let state = if trusted { "active" } else { "request" };
        // One that was begun just now has nothing from before.
        let missed = crate::missed::since(connection, &id, item.server_time)?.filter(|_| group.epoch().as_u64() > 1);
        let back = item.sender_user_id != *me
            && connection
                .query_row(
                    "SELECT 1 FROM conversations WHERE group_id = ?1 AND kind = 'group' AND state = 'left'",
                    params![id],
                    |_| Ok(()),
                )
                .optional()?
                .is_some();
        connection.execute(
            "INSERT INTO conversations (group_id, kind, state, created_at, last_activity) VALUES (?1, 'pending', ?2, ?3, ?3)
             ON CONFLICT (group_id) DO UPDATE SET
                 -- What it's called by now, the others know better.
                 named_at = CASE state WHEN 'left' THEN 0 ELSE named_at END,
                 state = CASE state WHEN 'active' THEN state ELSE ?2 END, last_activity = ?3",
            params![id, state, item.server_time],
        )?;
        if trusted && item.sender_user_id != *me {
            todo::for_group(connection, Task::Profile, &id)?;
        }
        if back {
            // The last thing in it says you left.
            let who = username_or(connection, &item.sender_user_id, "Someone");
            add_notice(connection, &id, format!("{who} added you back."), Some(item.server_time), events)?;
        }
        if was_behind {
            // They may go on in the one that was begun to ask in.
            let shown = crate::merge::shown_in(connection, &id)?;
            let text = "Some messages from before this may be missing on this device.".into();
            add_notice(connection, &shown, text, Some(item.server_time), events)?;
            // A newer device of this account couldn't be added meanwhile.
            todo::add(connection, Task::OwnDevices, "", "", "")?;
            self.inner.outbox.notify_one();
        }
        todo::for_group(connection, Task::Verify, &id)?;
        todo::add(connection, Task::KeyPackages, "", "", "")?;
        if let Some(since) = missed {
            todo::add(connection, Task::Missed, &id, "", &since.to_string())?;
        }
        events.push(Event::ConversationsChanged);
        Ok(())
    }

    fn apply_group_message(&self, connection: &Connection, item: &InboxItem, events: &mut Vec<Event>) -> Result<()> {
        let provider = Provider::new(self.crypto(), connection);
        let message = MlsMessageIn::tls_deserialize_exact(&item.payload)
            .map_err(Error::crypto)?
            .try_into_protocol_message()
            .map_err(Error::crypto)?;
        let mut group = load_group(&provider, &item.group_id)?;
        if !group.is_active() {
            return Ok(());
        }
        // Only the people in a group add anyone. The server refuses this as well.
        if message.is_external() {
            return Err(Error::Crypto("somebody who isn't in it wanted to change the conversation".into()));
        }
        // The group moved past a change of this device's whose answer never
        // came, and nobody else's came instead: so it was made.
        if group.pending_commit().is_some() && message.epoch() > group.epoch() {
            self.merge_late(connection, &mut group, &item.group_id, events)?;
            // Unless it was someone else's, which this device missed.
            crate::behind::lost_track(connection, &item.group_id)?;
        }
        if message.epoch() > group.epoch() {
            crate::behind::lost_track(connection, &item.group_id)?;
            events.push(Event::ConversationsChanged);
            return Ok(());
        }
        let now = message.epoch() == group.epoch();
        let processed = group.process_message(&provider, message).map_err(|error| match error {
            ProcessMessageError::ValidationError(ValidationError::UnableToDecrypt(
                openmls::framing::errors::MessageDecryptionError::AeadError,
            )) if now => Error::Crypto(crate::behind::UNREADABLE.into()),
            error => Error::crypto(error),
        })?;
        let sender = sender_of(processed.credential()).ok_or_else(|| Error::Crypto("unknown sender".into()))?;
        match processed.into_content() {
            ProcessedMessageContent::ApplicationMessage(application) => {
                check_sender(item, Some(&sender))?;
                let envelope = Envelope::decode(&application.into_bytes())?;
                // A merged conversation's messages show in the one it was merged into.
                let shown = crate::merge::shown_in(connection, &item.group_id)?;
                if shown != item.group_id
                    && let Body::Call { call_id, .. } = &envelope.body
                {
                    crate::merge::remember_call(connection, call_id, &item.group_id)?;
                }
                let is_meta = matches!(envelope.body, Body::Meta { .. });
                self.apply_envelope(connection, &shown, &sender.0, item.server_time, envelope, events)?;
                // From before a change this device made: whoever came in with
                // that can't read it, and was told what this one knew then.
                if is_meta && !now {
                    todo::for_group(connection, Task::Meta, &item.group_id)?;
                }
                Ok(())
            }
            ProcessedMessageContent::ProposalMessage(proposal) => {
                group.store_pending_proposal(provider.storage(), *proposal).map_err(Error::crypto)?;
                // Whoever leaves can't commit that themselves; the others do.
                let left: Option<bool> = connection
                    .query_row(
                        "SELECT state = 'left' FROM conversations WHERE group_id = ?1",
                        params![item.group_id],
                        |row| row.get(0),
                    )
                    .optional()?;
                if left != Some(true) {
                    todo::for_group(connection, Task::Proposals, &item.group_id)?;
                }
                Ok(())
            }
            ProcessedMessageContent::ExternalJoinProposalMessage(_)
            | ProcessedMessageContent::OwnPendingCommit
            | ProcessedMessageContent::OwnPrivateMessage => Ok(()),
            ProcessedMessageContent::StagedCommitMessage(staged) => {
                let before = group_devices(&group);
                let removed_me = staged.self_removed();
                group.merge_staged_commit(&provider, *staged).map_err(Error::crypto)?;
                if removed_me {
                    leave_behind(connection, &item.group_id)?;
                    let text = "You're no longer in this conversation.".into();
                    add_notice(connection, &item.group_id, text, Some(item.server_time), events)?;
                    events.push(Event::ConversationsChanged);
                    return Ok(());
                }
                // Whoever changed the group didn't know yet that this account
                // is leaving, and asking to be taken out only counts until the
                // next change: ask again.
                let left = connection
                    .query_row("SELECT state FROM conversations WHERE group_id = ?1", params![item.group_id], |row| {
                        row.get::<_, String>(0)
                    })
                    .optional()?
                    .is_some_and(|state| state == "left");
                if left && !todo::is_there(connection, Task::Leave, &item.group_id, "")? {
                    todo::for_group(connection, Task::Leave, &item.group_id)?;
                }
                let (came, went) = crate::behind::came_and_went(connection, &group, &before, item.server_time)?;
                let time = item.server_time.to_string();
                for user in &came {
                    // Added on another device of yours: you know them. Not
                    // when it only let a new device of theirs back in, as this
                    // one was about to.
                    let back = todo::is_there(connection, Task::AddBack, &item.group_id, user)?;
                    if sender.0 == self.account().user_id && !back {
                        now_contact(connection, user)?;
                    }
                    if !crate::missed::only_gone(connection, &item.group_id, user)? {
                        todo::add(connection, Task::Joined, &item.group_id, user, &time)?;
                    }
                    todo::for_group(connection, Task::Profile, &item.group_id)?;
                }
                for user in &went {
                    todo::add(connection, Task::Left, &item.group_id, user, &time)?;
                }
                todo::for_group(connection, Task::Verify, &item.group_id)?;
                events.push(Event::EpochChanged {
                    conversation_id: crate::merge::shown_in(connection, &item.group_id)?,
                    epoch: group.epoch().as_u64(),
                });
                events.push(Event::ConversationsChanged);
                Ok(())
            }
        }
    }

    /// Whether something that was meant to ring at `server_time` still does here.
    fn may_ring(&self, connection: &Connection, conversation_id: &str, server_time: i64) -> Result<bool> {
        let state: Option<String> = connection
            .query_row("SELECT state FROM conversations WHERE group_id = ?1", params![conversation_id], |row| {
                row.get(0)
            })
            .optional()?;
        Ok(self.still_rings(server_time) && state.as_deref() == Some("active"))
    }

    /// By the server's clock: this device's can be minutes off.
    pub(crate) fn still_rings(&self, server_time: i64) -> bool {
        let now = crate::now_ms() - self.api().clock_skew().unwrap_or_default() * 1000;
        now - server_time < RING_WINDOW_MS
    }

    /// Take in what somebody said or did in a conversation.
    pub(crate) fn apply_envelope(
        &self,
        connection: &Connection,
        conversation_id: &str,
        sender: &str,
        server_time: i64,
        envelope: Envelope,
        events: &mut Vec<Event>,
    ) -> Result<()> {
        let me = self.account().user_id.clone();
        let outgoing = sender == me;
        // Something from another of your devices: you accepted it there. Not
        // what a device says by itself after adding a new one to it.
        if outgoing
            && !matches!(envelope.body, Body::Meta { .. })
            && connection.execute(
                "UPDATE conversations SET state = 'active' WHERE group_id = ?1 AND state = 'request'",
                params![conversation_id],
            )? > 0
        {
            let provider = Provider::new(self.crypto(), connection);
            let mut others = member_ids(&provider, connection, conversation_id);
            others.retain(|user| *user != me);
            // Unless someone you know is in it, which lets it in without your
            // say (`let_contacts_in`): the others may still be strangers.
            let mut known =
                connection.prepare_cached("SELECT 1 FROM users WHERE user_id = ?1 AND contact = 1 AND blocked = 0")?;
            let mut let_in = false;
            for user in &others {
                let_in |= known.exists(params![user])?;
            }
            for user in others.iter().filter(|_| !let_in) {
                now_contact(connection, user)?;
            }
            own::met_in(connection, conversation_id)?;
            events.push(Event::ConversationsChanged);
        }
        let blocked: bool = connection
            .query_row("SELECT blocked FROM users WHERE user_id = ?1", params![sender], |row| row.get(0))
            .optional()?
            .unwrap_or(false);
        let message = |body: MessageBody| Message {
            id: envelope.id.clone(),
            conversation_id: conversation_id.to_owned(),
            sender_user_id: sender.to_owned(),
            sender_username: if outgoing {
                self.account().username.clone()
            } else {
                username_or(connection, sender, "someone")
            },
            outgoing,
            sent_at: envelope.sent_at,
            received_at: server_time,
            body,
            status: if outgoing { MessageStatus::Sent } else { MessageStatus::Received },
            edited: false,
            reactions: Vec::new(),
            seen_by: 0,
            readers: Vec::new(),
            reply: None,
            uploaded: None,
        };
        if let Some(profile) = &envelope.profile
            && !blocked
        {
            match crate::profile::record_profile(connection, sender, profile)? {
                crate::profile::Recorded::Download => {
                    todo::add(connection, Task::Picture, "", sender, "")?;
                }
                crate::profile::Recorded::Removed => events.push(Event::PictureChanged { id: sender.to_owned() }),
                crate::profile::Recorded::Same => {}
            }
        }
        let changed = |events: &mut Vec<Event>, target: &str| {
            events.push(Event::MessageChanged {
                conversation_id: conversation_id.to_owned(),
                message_id: target.to_owned(),
            });
        };
        // What emoji look like that somebody made is fetched, but not for
        // strangers until they're accepted.
        let met = |emojis: &[CustomEmoji]| -> Result<()> {
            let active = !emojis.is_empty()
                && connection
                    .prepare_cached("SELECT 1 FROM conversations WHERE group_id = ?1 AND state = 'active'")?
                    .exists(params![conversation_id])?;
            own::met(connection, emojis, active)
        };
        if crate::missed::too_early(connection, conversation_id, sender, server_time, &envelope)? {
            return Ok(());
        }
        match &envelope.body {
            Body::Text { text, reply_to, emojis } => {
                if blocked {
                    return Ok(());
                }
                let emojis = own::in_text(text, &own::sensible(emojis));
                met(&emojis)?;
                let (text, reply_to) = (text.clone(), reply_to.clone());
                let mut message = message(MessageBody::Text { text, reply_to, link: None, emojis });
                if store_message(connection, &message)? {
                    crate::groups::decorate(connection, &me, &mut message)?;
                    self.stopped_typing(conversation_id, sender, events);
                    events.push(Event::Message { message, silent: false });
                }
            }
            Body::Attachment(attachment) => {
                if blocked {
                    return Ok(());
                }
                let caption = attachment.caption.as_deref().unwrap_or_default();
                let emojis = own::in_text(caption, &own::sensible(&attachment.emojis));
                met(&emojis)?;
                let message = message(MessageBody::Attachment(Attachment { emojis, ..attachment.plainly_named() }));
                if store_message(connection, &message)? {
                    self.stopped_typing(conversation_id, sender, events);
                    events.push(Event::Message { message, silent: false });
                }
            }
            Body::Reaction { target, emoji, remove, custom } => {
                // One made here goes after it, and counts.
                let later_one = outgoing && todo::to_say(connection, target, "reaction")?;
                let sign = if *remove { None } else { Sign::heard(emoji, custom.as_ref()) };
                if !blocked
                    && !later_one
                    && (*remove || sign.is_some())
                    && apply_reaction(connection, conversation_id, target, sender, sign.as_ref(), Some(server_time))?
                {
                    met(sign.as_ref().map_or(&[], |sign| sign.custom.as_slice()))?;
                    changed(events, target);
                    if *remove {
                        events.push(Event::AnnouncementGone {
                            conversation_id: conversation_id.to_owned(),
                            id: crate::notify::reaction_id(target, sender),
                        });
                    } else if crate::notify::fresh_reaction(server_time)
                        && let Some(announcement) =
                            crate::notify::of_reaction(connection, &self.me(), conversation_id, target, sender)
                    {
                        events.push(Event::Announced { announcement });
                    }
                }
            }
            Body::Read { until } => {
                if !blocked && apply_read(connection, &me, conversation_id, sender, *until)? {
                    events.push(if outgoing {
                        Event::ConversationsChanged
                    } else {
                        Event::Seen { conversation_id: conversation_id.to_owned() }
                    });
                }
            }
            Body::Edit { target, text, emojis } => {
                let later_one = outgoing && todo::to_say(connection, target, "edit")?;
                let emojis = own::in_text(text, &own::sensible(emojis));
                let at = Some(server_time);
                if !later_one && apply_edit(connection, conversation_id, target, sender, text, &emojis, at)? {
                    met(&emojis)?;
                    changed(events, target);
                    if let Some(announcement) =
                        crate::notify::of_message(connection, &self.me(), conversation_id, target)
                    {
                        events.push(Event::AnnouncementChanged { announcement });
                    }
                }
            }
            Body::Delete { target } => {
                let file = crate::attachments::file_of(connection, conversation_id, target)?;
                if apply_delete(connection, &me, conversation_id, target, sender)? {
                    if let Some(file) = file {
                        self.forget_file(&file);
                    }
                    changed(events, target);
                    if !outgoing {
                        events.push(Event::AnnouncementGone {
                            conversation_id: conversation_id.to_owned(),
                            id: target.clone(),
                        });
                    }
                }
            }
            Body::Meta { kind, name, named_at, picture } => {
                let current: String = connection
                    .query_row("SELECT kind FROM conversations WHERE group_id = ?1", params![conversation_id], |row| {
                        row.get(0)
                    })
                    .optional()?
                    .unwrap_or_default();
                let kind = match kind {
                    payload::ConversationKind::Dm => "dm",
                    payload::ConversationKind::Group => "group",
                };
                // A conversation's kind is set once; only groups have names.
                if current == "pending" || current == kind {
                    let (old_name, old_named_at): (Option<String>, i64) = connection.query_row(
                        "SELECT name, named_at FROM conversations WHERE group_id = ?1",
                        params![conversation_id],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )?;
                    let name = if kind == "group" { name.clone() } else { None };
                    // Whoever sends this may not have heard of a newer name.
                    let (name, named_at) = match named_at {
                        // Every group has a name: this is from an older app that
                        // didn't know it.
                        _ if name.is_none() => (old_name.clone(), old_named_at),
                        Some(named_at) if *named_at < old_named_at => (old_name.clone(), old_named_at),
                        Some(named_at) => (name, *named_at),
                        None if name == old_name => (name, old_named_at),
                        // They can't have heard of this one.
                        None if old_named_at > 0 && todo::is_there(connection, Task::Meta, conversation_id, "")? => {
                            (old_name.clone(), old_named_at)
                        }
                        None => (name, old_named_at.max(server_time)),
                    };
                    connection.execute(
                        "UPDATE conversations SET kind = ?2, name = ?3, named_at = ?4 WHERE group_id = ?1",
                        params![conversation_id, kind, name, named_at],
                    )?;
                    if current == "group"
                        && old_name != name
                        && !outgoing
                        && let Some(name) = &name
                    {
                        let who = username_or(connection, sender, "Someone");
                        add_notice(
                            connection,
                            conversation_id,
                            format!("{who} renamed the group to “{name}”."),
                            Some(server_time),
                            events,
                        )?;
                    }
                    if kind == "group"
                        && let Some(picture) = picture
                    {
                        let notice = match crate::profile::record_profile(connection, conversation_id, picture)? {
                            crate::profile::Recorded::Download => {
                                todo::add(connection, Task::Picture, "", conversation_id, "")?;
                                "changed the group picture"
                            }
                            crate::profile::Recorded::Removed => {
                                events.push(Event::PictureChanged { id: conversation_id.to_owned() });
                                "removed the group picture"
                            }
                            crate::profile::Recorded::Same => "",
                        };
                        // Only when it changes in a group you're already in.
                        if !notice.is_empty() && current == "group" && !outgoing {
                            let who = username_or(connection, sender, "Someone");
                            add_notice(
                                connection,
                                conversation_id,
                                format!("{who} {notice}."),
                                Some(server_time),
                                events,
                            )?;
                        }
                    }
                    events.push(Event::ConversationsChanged);
                    // What comes next in one can be about what's in the other.
                    if kind == "dm" && current != kind {
                        let provider = Provider::new(self.crypto(), connection);
                        crate::merge::merge_duplicate_dms(&provider, connection, &me)?;
                    }
                }
            }
            Body::Call { call_id, action } => match action {
                CallAction::Start { video, waits } => {
                    // Who started the later of two joins the first (`start_call`).
                    if blocked || first_call(connection, conversation_id, call_id, sender, server_time)?.is_some() {
                        return Ok(());
                    }
                    let message = message(MessageBody::Call {
                        call_id: call_id.clone(),
                        video: *video,
                        ended: false,
                        record: CallRecord { waits: *waits, ..Default::default() },
                    });
                    // Sent again as its answer got lost: it rang already.
                    if !store_message(connection, &message)? {
                        return Ok(());
                    }
                    self.inner.calls_changed.notify_one();
                    events.push(Event::Message { message, silent: false });
                    if !outgoing && !waits && self.may_ring(connection, conversation_id, server_time)? {
                        events.push(Event::Ring {
                            conversation_id: conversation_id.to_owned(),
                            call_id: call_id.clone(),
                            from_user_id: sender.to_owned(),
                            video: *video,
                        });
                    }
                }
                CallAction::End => {
                    update_call(connection, &me, conversation_id, call_id, events, |call| call.end(server_time))?;
                    events.push(Event::CallEnded {
                        conversation_id: conversation_id.to_owned(),
                        call_id: call_id.clone(),
                        declined: false,
                    });
                }
                CallAction::Decline => {
                    let dm: bool = connection
                        .query_row(
                            "SELECT kind = 'dm' FROM conversations WHERE group_id = ?1",
                            params![conversation_id],
                            |row| row.get(0),
                        )
                        .optional()?
                        .unwrap_or(false);
                    // Declining on one of your devices stops the others ringing;
                    // in a DM it also tells the caller.
                    if dm || outgoing {
                        update_call(connection, &me, conversation_id, call_id, events, |call| {
                            call.record.declined = true;
                            if dm {
                                call.end(server_time);
                            }
                        })?;
                    }
                    if outgoing {
                        events.push(Event::CallHandled { call_id: call_id.clone() });
                    } else if dm {
                        events.push(Event::CallEnded {
                            conversation_id: conversation_id.to_owned(),
                            call_id: call_id.clone(),
                            declined: true,
                        });
                    } else {
                        events.push(Event::TurnedDown {
                            conversation_id: conversation_id.to_owned(),
                            call_id: call_id.clone(),
                            user_id: sender.to_owned(),
                        });
                    }
                }
            },
            Body::Ring { call_id, to, video } => {
                if blocked {
                    return Ok(());
                }
                if !outgoing && to.contains(&me) {
                    let mut over = false;
                    update_call(connection, &me, conversation_id, call_id, events, |call| {
                        call.record.rang_at = Some(server_time);
                        over = call.ended;
                    })?;
                    if !over && self.may_ring(connection, conversation_id, server_time)? {
                        events.push(Event::Ring {
                            conversation_id: conversation_id.to_owned(),
                            call_id: call_id.clone(),
                            from_user_id: sender.to_owned(),
                            video: *video,
                        });
                    } else if let Some(announcement) =
                        crate::notify::of_call(connection, &self.me(), conversation_id, call_id)
                    {
                        events.push(Event::Announced { announcement });
                    }
                }
                // Whoever is in it sees who's being rung.
                let others: Vec<String> = to.iter().filter(|user| **user != me).cloned().collect();
                if !others.is_empty() {
                    events.push(Event::Rung {
                        conversation_id: conversation_id.to_owned(),
                        call_id: call_id.clone(),
                        user_ids: others,
                    });
                }
            }
            Body::Answered { call_id } => {
                self.inner.calls_changed.notify_one();
                // Declining it here, which nobody has heard yet, would end it.
                let declined = outgoing && todo::forget_decline(connection, call_id)?;
                update_call(connection, &me, conversation_id, call_id, events, |call| {
                    if declined {
                        call.go_on();
                    }
                    call.answer(sender, outgoing, server_time);
                })?;
                if outgoing {
                    events.push(Event::CallHandled { call_id: call_id.clone() });
                }
            }
            Body::Behind { group_id, device_id, epoch } => {
                if !blocked {
                    let provider = Provider::new(self.crypto(), connection);
                    let device = (sender, device_id.as_str());
                    crate::behind::asked(&provider, connection, group_id, device, *epoch, server_time)?;
                    crate::behind::hide_if_empty(&provider, connection, conversation_id, &me)?;
                }
            }
            Body::Preview { target, preview } => {
                if !blocked && crate::link::apply_preview(connection, conversation_id, target, sender, preview)? {
                    changed(events, target);
                }
            }
            // Sent on joining and on a username change: look the name up again.
            Body::Profile => {
                todo::add(connection, Task::Name, "", sender, "")?;
            }
            Body::Own { sealed } if outgoing => {
                // Nothing else is to be lost over it.
                if let Err(error) = self.hear_own(connection, sealed, events) {
                    tracing::warn!("couldn't read what another device said: {error}");
                }
            }
            Body::Missed { since, key } => {
                if !outgoing && !blocked {
                    crate::missed::asked(connection, conversation_id, (sender, server_time), *since, key)?;
                }
            }
            Body::Again { to, sealed } => {
                if !blocked {
                    crate::missed::answered(connection, conversation_id, (sender, outgoing), to, sealed)?;
                }
            }
            Body::Own { .. } | Body::Unknown => {}
        }
        Ok(())
    }

    /// Do what's left to do (see todo.rs). Caller holds the op lock.
    async fn run_follow_ups(&self) -> Result<()> {
        let doubts = self.clear_doubts().await;
        // Kind by kind, with what earlier ones just found. Joining and
        // leaving are written in the order they happened.
        let result = self
            .run_tasks(
                &[
                    &[Task::Answer],
                    &[Task::Settle],
                    &[Task::Leave],
                    &[Task::AddPerson],
                    &[Task::OwnDevices],
                    &[Task::GoneDevice],
                    &[Task::PutBack],
                    &[Task::AddBack],
                    &[Task::Meta],
                    &[Task::Say],
                    &[Task::Read],
                    &[Task::Own],
                    &[Task::Proposals],
                    &[Task::Verify],
                    &[Task::SayAgain],
                    &[Task::HearAgain],
                    &[Task::Missed],
                    &[Task::Contact],
                    &[Task::Joined, Task::Left],
                    &[Task::Profile],
                    &[Task::Renamed],
                    &[Task::Accepted],
                    &[Task::KeyPackages],
                ],
                None,
            )
            .await;
        // Commits above may have let more items in.
        self.sync_inbox_locked().await?;
        doubts.and(result).and(self.get_back_in().await)
    }

    /// Do one kind of thing for a conversation, just written down: now, or
    /// once there's a connection. Caller holds the op lock.
    pub(crate) async fn do_soon(&self, task: Task, conversation_id: &str) -> Result<()> {
        match self.run_tasks(&[&[task]], Some(conversation_id)).await {
            Err(error) if error.is_temporary() => {
                self.inner.news.notify_one();
                Ok(())
            }
            result => result,
        }
    }

    /// Do what's written down of these kinds (for one conversation, if
    /// given). What fails for want of a connection stays, for the next time.
    pub(crate) async fn run_tasks(&self, all: &[&[Task]], conversation_id: Option<&str>) -> Result<()> {
        let mut result = Ok(());
        let mut unreachable = 0;
        for kinds in all {
            let work = todo::list(&self.db(), kinds, conversation_id)?;
            for todo in work {
                if todo.task == Task::Say && self.is_unsent(&todo.group_id, &todo.about)? {
                    continue;
                }
                // Until this device is back in that group. What isn't about
                // anything said or changed there goes on.
                if !matches!(todo.task, Task::Joined | Task::Left | Task::Answer | Task::Picture | Task::Emoji)
                    && self.is_behind(&todo.group_id)?
                {
                    continue;
                }
                if self.too_soon(&todo)? {
                    continue;
                }
                match self.do_task(&todo).await {
                    Ok(()) => {
                        unreachable = 0;
                        todo::done(&self.db(), &todo)?;
                    }
                    // Until this device is back in that group, which it asks
                    // for by itself.
                    Err(Error::Behind) => {}
                    Err(error) if error.is_temporary() => {
                        tracing::info!(task = ?todo.task, "this has to wait: {error}");
                        result = result.and(Err(error));
                        unreachable += 1;
                        // The rest would only fail the same way.
                        if unreachable == 2 {
                            return result;
                        }
                        // These go in order.
                        if todo.task == Task::Say {
                            break;
                        }
                    }
                    // It was for the others there, or for being there.
                    Err(error)
                        if !matches!(todo.task, Task::Settle | Task::Leave | Task::Joined | Task::Left)
                            && self.is_out(&todo.group_id)? =>
                    {
                        tracing::info!(task = ?todo.task, group = %todo.group_id, "not any more: {error}");
                        todo::done(&self.db(), &todo)?;
                        // Unless it was asked for just now, it's no trouble.
                        if conversation_id.is_some() {
                            result = result.and(Err(error));
                        }
                    }
                    // Gone or damaged: wait for them to announce another.
                    Err(error) if matches!(todo.task, Task::Picture | Task::Name | Task::Renamed) => {
                        tracing::warn!(?todo, "that failed: {error}");
                        todo::done(&self.db(), &todo)?;
                    }
                    Err(error) => {
                        tracing::warn!(task = ?todo.task, group = %todo.group_id, "that failed: {error}");
                        if todo.task == Task::Say {
                            todo::done(&self.db(), &todo)?;
                        } else {
                            todo::failed(&self.db(), &todo)?;
                        }
                        result = result.and(Err(error));
                    }
                }
            }
        }
        result
    }

    async fn do_task(&self, todo: &Todo) -> Result<()> {
        let (id, about) = (&todo.group_id, &todo.about);
        match todo.task {
            Task::Settle => self.settle_pending_commit(id).await,
            Task::Leave => self.finish_leaving(todo).await,
            Task::AddPerson => self.finish_group(id).await,
            Task::Meta => self.tell_meta(id).await,
            Task::Say => {
                let envelope: Envelope =
                    serde_json::from_str(&todo.detail).map_err(|error| Error::Invalid(error.to_string()))?;
                let quiet = matches!(envelope.body, Body::Preview { .. });
                let time = self.send_envelope_with(id, &envelope, false, quiet).await?;
                self.not_saved(Unsaved::Said);
                self.note_said(id, &envelope.body, time)
            }
            Task::Read => self.send_read(id, todo.detail.parse().unwrap_or_default()).await,
            Task::Answer => self.note_answered(id, about, todo.detail.parse().unwrap_or_default()).map(drop),
            Task::OwnDevices => self.add_own_devices().await,
            Task::GoneDevice => self.remove_gone_device(id, about, &todo.detail).await,
            Task::PutBack => self.put_back(todo).await,
            Task::AddBack if todo.detail.is_empty() => self.add_back(id, about).await,
            Task::AddBack => self.finish_putting_back(id, about, &todo.detail).await,
            // Not done like this.
            Task::Behind | Task::Returning => Ok(()),
            Task::Proposals => self.commit_proposals(id).await,
            Task::Verify => self.verify_members(id).await,
            Task::Contact => {
                self.refresh_user(about).await?;
                now_contact(&self.db(), about)
            }
            Task::Joined | Task::Left => self.say_who_came_or_went(todo).await,
            Task::Picture => self.fetch_picture(about).await,
            Task::Emoji => self.fetch_emoji(about).await,
            Task::Own => self.tell_own(about).await,
            Task::Profile => {
                let active = self
                    .db()
                    .query_row("SELECT state = 'active' FROM conversations WHERE group_id = ?1", params![id], |row| {
                        row.get::<_, bool>(0)
                    })
                    .optional()?
                    .unwrap_or(false);
                if active { self.send_profile(id).await } else { Ok(()) }
            }
            Task::Renamed => self.send_envelope_with(id, &Envelope::new(Body::Profile), false, true).await.map(drop),
            Task::Name => self.look_up_name(about).await,
            Task::Accepted => self.send_accepted(id, todo.detail.parse().ok()).await,
            Task::Missed => self.ask_what_was_missed(todo).await,
            Task::SayAgain => self.say_again(todo).await,
            Task::HearAgain => self.hear_again(todo).await,
            Task::KeyPackages => self.replenish_key_packages().await,
        }
    }

    /// The server's time of what this device did to a message, to compare
    /// with what the account's other devices did.
    fn note_said(&self, group_id: &str, body: &Body, time: i64) -> Result<()> {
        let me = &self.account().user_id;
        let id = crate::merge::shown_in(&self.db(), group_id)?;
        match body {
            Body::Edit { target, .. } => self.db().execute(
                "UPDATE messages SET edited_at = ?2
                 WHERE group_id = ?4 AND id = ?1 AND sender_user_id = ?3 AND edited_at IS NOT NULL",
                params![target, time, me, id],
            )?,
            Body::Reaction { target, .. } => self.db().execute(
                "UPDATE reactions SET at = ?2 WHERE group_id = ?4 AND message_id = ?1 AND user_id = ?3",
                params![target, time, me, id],
            )?,
            _ => 0,
        };
        Ok(())
    }

    /// Write "bob joined." (or left) in a conversation, once.
    async fn say_who_came_or_went(&self, todo: &Todo) -> Result<()> {
        // If their account is there, and only their devices were gone, it was
        // restored on the one it has now. That's let in here in a moment.
        let gone = todo.task == Task::Left && crate::missed::only_gone(&self.db(), &todo.group_id, &todo.about)?;
        if gone && !self.devices_of(&todo.about).await?.is_empty() {
            return Ok(());
        }
        let known = crate::client::person(&self.db(), &todo.about)?.is_some();
        if !known && let Err(error) = self.refresh_user(&todo.about).await {
            if error.is_temporary() {
                return Err(error);
            }
            tracing::warn!("couldn't look up a member: {error}");
        }
        let mut events = Vec::new();
        {
            let mut connection = self.db();
            let transaction = connection.transaction()?;
            let name = username_or(&transaction, &todo.about, "Someone");
            let what = if todo.task == Task::Joined { "joined" } else { "left" };
            let text = format!("{name} {what}.");
            // A version before this one didn't write down when.
            add_notice(&transaction, &todo.group_id, text, todo.detail.parse().ok(), &mut events)?;
            todo::done(&transaction, todo)?;
            transaction.commit()?;
        }
        for event in events {
            self.emit(event);
        }
        Ok(())
    }

    /// The devices someone's account has now; none if it was deleted.
    async fn devices_of(&self, user_id: &str) -> Result<Vec<String>> {
        match self.api().get::<proto::UserInfo>(&format!("/v1/users/{user_id}")).await {
            Ok(info) => Ok(info.devices.into_iter().map(|device| device.device_id).collect()),
            Err(Error::Server { status: 404, .. }) => Ok(Vec::new()),
            Err(error) => Err(error),
        }
    }

    /// Remove a device the server says was deleted, after checking that its
    /// owner's account really no longer lists it.
    async fn remove_gone_device(&self, conversation_id: &str, user_id: &str, device_id: &str) -> Result<()> {
        if self.devices_of(user_id).await?.iter().any(|device| device == device_id) {
            tracing::warn!(device = %device_id, "the server said a device was removed, but it's still listed");
            return Ok(());
        }
        let wanted = (user_id.to_owned(), device_id.to_owned());
        self.commit_with_retry(conversation_id, |group, provider, signer| {
            if !group.is_active() {
                return Ok(None);
            }
            let leaves: Vec<LeafNodeIndex> = group
                .members()
                .filter(|member| sender_of(&member.credential).as_ref() == Some(&wanted))
                .map(|member| member.index)
                .collect();
            if leaves.is_empty() {
                return Ok(None);
            }
            let (commit, welcome, _) = group.remove_members(provider, signer, &leaves).map_err(Error::crypto)?;
            Ok(Some((commit, welcome)))
        })
        .await?;
        Ok(())
    }

    /// Add back someone who restored their account on a new device.
    async fn add_back(&self, conversation_id: &str, user_id: &str) -> Result<()> {
        if self.add_devices(conversation_id, &[user_id.to_owned()]).await? {
            todo::for_group(&self.db(), Task::Meta, conversation_id)?;
        }
        self.db()
            .execute("DELETE FROM rejoins WHERE group_id = ?1 AND user_id = ?2", params![conversation_id, user_id])?;
        Ok(())
    }

    /// Commit proposals waiting in a group (such as someone leaving).
    pub(crate) async fn commit_proposals(&self, conversation_id: &str) -> Result<()> {
        self.commit_with_retry(conversation_id, |group, provider, signer| {
            if !group.is_active() || group.pending_proposals().next().is_none() {
                return Ok(None);
            }
            let (commit, welcome, _) = group.commit_to_pending_proposals(provider, signer).map_err(Error::crypto)?;
            Ok(Some((commit, welcome)))
        })
        .await?;
        Ok(())
    }

    /// Add this account's newer devices to every conversation it's in.
    async fn add_own_devices(&self) -> Result<()> {
        let ids: Vec<String> = self
            .db()
            .prepare("SELECT group_id FROM conversations WHERE state != 'left' AND dm_peer IS NULL")?
            .query_map([], |row| row.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        let me = self.account().user_id.clone();
        // Once, rather than for every conversation.
        self.refresh_user(&me).await?;
        let (mut added, mut result) = (false, Ok(()));
        for id in ids {
            if self.is_behind(&id)? {
                continue;
            }
            let add = async {
                Ok(!self.not_in_group(&id, std::slice::from_ref(&me))?.is_empty()
                    && self.add_devices(&id, std::slice::from_ref(&me)).await?)
            };
            match add.await {
                Ok(true) => {
                    todo::for_group(&self.db(), Task::Meta, &id)?;
                    added = true;
                }
                Ok(false) => {}
                // This device isn't in it itself.
                Err(Error::NotFound(_)) => {}
                Err(error) => {
                    let wait = matches!(error, Error::Network(_) | Error::StorageUnavailable(_));
                    tracing::info!(group = %id, "couldn't add this account's new device: {error}");
                    // The others may work out all the same.
                    result = result.and(Err(error));
                    if wait {
                        break;
                    }
                }
            }
        }
        if added {
            // What came between the history it was given and now, it can
            // only get from there.
            self.backup_soon()?;
        }
        result
    }

    /// Check every device in a group against its owner's certificates, and
    /// warn in the conversation if one doesn't match.
    async fn verify_members(&self, conversation_id: &str) -> Result<()> {
        let devices: Vec<(String, String, Vec<u8>)> = {
            let connection = self.db();
            let provider = Provider::new(self.crypto(), &connection);
            let group = load_group(&provider, conversation_id)?;
            group
                .members()
                .filter_map(|member| {
                    let (user, device) = sender_of(&member.credential)?;
                    Some((user, device, member.signature_key))
                })
                .collect()
        };
        let users: BTreeSet<String> = devices.iter().map(|(user, ..)| user.clone()).collect();
        for user in &users {
            if *user != self.account().user_id {
                self.refresh_user(user).await?;
            }
        }
        let own_key = self.inner.identity.verifying_key().to_bytes();
        let mut bad = Vec::new();
        for (user, device, key) in &devices {
            if *user == self.account().user_id {
                if *device == self.account().device_id {
                    continue;
                }
                let info: proto::UserInfo = self.api().get(&format!("/v1/users/{user}")).await?;
                // As with everyone else's: one removed since (say, after
                // recovering the account) is fine; a listed one must match.
                let good = info.devices.iter().find(|known| known.device_id == *device).is_none_or(|known| {
                    known.signature_key == *key
                        && proto::cert::DeviceCertificate::verify(&known.certificate, &own_key).is_ok_and(|cert| {
                            cert.user_id == *user && cert.device_id == *device && cert.signature_key == *key
                        })
                });
                if !good {
                    bad.push(user.clone());
                }
                continue;
            }
            let known: Option<Vec<u8>> = self
                .db()
                .query_row(
                    "SELECT signature_key FROM devices WHERE device_id = ?1 AND user_id = ?2",
                    params![device, user],
                    |row| row.get(0),
                )
                .optional()?;
            // Devices that were removed since are fine; unknown keys aren't.
            if known.is_some_and(|known| known != *key) {
                bad.push(user.clone());
            }
        }
        if !bad.is_empty() {
            let connection = self.db();
            let names: Vec<String> = bad.iter().map(|user| username_or(&connection, user, "someone")).collect();
            connection.execute(
                "UPDATE conversations SET warning = ?2 WHERE group_id = ?1",
                params![
                    conversation_id,
                    format!("A device of {} doesn't match their keys. Be careful here.", names.join(", "))
                ],
            )?;
            drop(connection);
            self.emit(Event::ConversationsChanged);
        }
        Ok(())
    }

    /// Keep a live connection to the server and sync whenever it says
    /// something arrived. Runs until the task is dropped or aborted.
    pub fn spawn_stream(&self) -> tokio::task::JoinHandle<()> {
        let client = self.clone();
        tokio::spawn(async move {
            tokio::join!(
                go_on("the live connection", |_| client.stay_connected()),
                go_on("fetching what's new", |_| client.fetch_news()),
                go_on("names and pictures", |_| client.keep_looking()),
                go_on("sharing the history", |_| client.keep_sharing()),
                go_on("sending", |_| client.keep_sending()),
                go_on("checking on calls", |_| client.watch_calls()),
                go_on("who's in a call", |_| client.follow_calls()),
                go_on("watching the sign-in", |_| client.watch_sign_in())
            );
        })
    }

    async fn stay_connected(&self) {
        let mut backoff = Duration::from_secs(1);
        loop {
            let started = tokio::time::Instant::now();
            if let Err(error) = self.stream_once().await {
                tracing::info!("the live connection dropped: {error}");
            }
            // It worked for a while, so the server is probably fine.
            if started.elapsed() > Duration::from_secs(30) {
                backoff = Duration::from_secs(1);
            }
            // Signed out: only in case that was a mistake.
            tokio::time::sleep(if self.signed_out() { SIGNED_OUT_CHECK_EVERY } else { backoff }).await;
            backoff = (backoff * 2).min(Duration::from_secs(30));
        }
    }

    /// Fetch what's waiting whenever there's news, and keep trying while the
    /// server can't be reached: the notice doesn't come twice.
    async fn fetch_news(&self) {
        let news = &self.inner.news;
        // How many times in a row there was nothing, though it was told to
        // look: whatever keeps doing that mustn't keep the server busy.
        let (mut in_vain, mut looked, mut seen) = (0, tokio::time::Instant::now(), None);
        loop {
            news.notified().await;
            let here = self.inbox_seq().ok();
            in_vain = if here == seen && looked.elapsed() < Duration::from_secs(5) { in_vain + 1 } else { 0 };
            if in_vain > 10 {
                tokio::time::sleep(Duration::from_millis(100 * (in_vain - 10)).min(Duration::from_secs(3))).await;
            }
            (looked, seen) = (tokio::time::Instant::now(), here);
            keep_trying("sync", news, || self.sync_messages()).await;
        }
    }

    async fn keep_looking(&self) {
        let looks = &self.inner.looks;
        loop {
            looks.notified().await;
            keep_trying("fetching names and pictures", looks, || self.fetch_looks()).await;
        }
    }

    async fn keep_sharing(&self) {
        loop {
            self.inner.history.notified().await;
            while let Some(wait) = self.share_history().await {
                tokio::time::sleep(wait).await;
            }
        }
    }

    /// Notice calls that are over without anyone having said so.
    async fn watch_calls(&self) {
        // All of them the first time, then only recent ones.
        let mut since = 0;
        let mut wait = Duration::from_secs(5);
        loop {
            tokio::time::sleep(wait).await;
            let until = crate::now_ms() - CALL_STARTS_WITHIN_MS;
            wait = match self.settle_calls(since, until).await {
                Ok(()) => {
                    since = until - 24 * 60 * 60 * 1000;
                    STREAM_CHECK_EVERY
                }
                Err(error) => {
                    tracing::info!("checking on calls: {error}");
                    Duration::from_secs(60)
                }
            };
        }
    }

    async fn stream_once(&self) -> Result<()> {
        let news = &self.inner.news;
        let socket = match self.connect_stream().await? {
            Ok(socket) => socket,
            Err(tungstenite::Error::Http(response)) if response.status() == 401 => {
                self.api().relogin().await?;
                self.connect_stream().await?.map_err(|error| Error::Network(error.to_string()))?
            }
            Err(error) => return Err(Error::Network(error.to_string())),
        };
        // The server can be reached (again): so can whoever has mail waiting.
        self.inner.outbox.notify_one();
        let (mut sink, mut stream) = socket.split();
        // A connection can die without either end hearing about it (the
        // computer slept, the network changed, the server restarted behind
        // its proxy): nothing more arrives, and nothing says so. The server
        // answers our pings; half a minute of silence means it's gone, so
        // connect again.
        let (ping_every, silence_limit) = stream_timing();
        let mut ping = tokio::time::interval(ping_every);
        // Now and then check the inbox anyway, in case a notice went missing.
        let mut check = tokio::time::interval(STREAM_CHECK_EVERY);
        check.tick().await;
        let mut heard = tokio::time::Instant::now();
        let mut in_use = self.inner.in_use.subscribe();
        // A new connection starts as "not in use".
        if *in_use.borrow() {
            in_use.mark_changed();
        }
        loop {
            tokio::select! {
                Ok(()) = in_use.changed() => {
                    let event = DeviceEvent::InUse { in_use: *in_use.borrow_and_update() };
                    let text = serde_json::to_string(&event).map_err(|error| Error::Invalid(error.to_string()))?;
                    sink.send(tungstenite::Message::Text(text.into()))
                        .await
                        .map_err(|error| Error::Network(error.to_string()))?;
                }
                frame = stream.next() => {
                    let Some(frame) = frame else { break };
                    heard = tokio::time::Instant::now();
                    match frame.map_err(|error| Error::Network(error.to_string()))? {
                        tungstenite::Message::Text(text) => match serde_json::from_str(&text) {
                            Ok(StreamEvent::Inbox { .. }) => news.notify_one(),
                            Ok(StreamEvent::Signal { group_id, sender_user_id, sender_device_id, payload }) => {
                                self.receive_signal(&group_id, &sender_user_id, &sender_device_id, &payload);
                            }
                            Err(_) => {}
                        },
                        tungstenite::Message::Ping(data) => {
                            let _ = sink.send(tungstenite::Message::Pong(data)).await;
                        }
                        tungstenite::Message::Close(_) => break,
                        _ => {}
                    }
                }
                _ = ping.tick() => {
                    if heard.elapsed() >= silence_limit {
                        return Err(Error::Network("the server went quiet".into()));
                    }
                    sink.send(tungstenite::Message::Ping(Vec::new().into()))
                        .await
                        .map_err(|error| Error::Network(error.to_string()))?;
                }
                _ = check.tick() => news.notify_one(),
            }
        }
        Ok(())
    }

    async fn connect_stream(
        &self,
    ) -> Result<
        std::result::Result<
            tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
            tungstenite::Error,
        >,
    > {
        let mut request =
            self.api().stream_url().into_client_request().map_err(|error| Error::Network(error.to_string()))?;
        if let Some(token) = self.api().token() {
            request.headers_mut().insert(
                "authorization",
                format!("Bearer {token}").parse().map_err(|_| Error::Invalid("bad session token".into()))?,
            );
        }
        Ok(tokio_tungstenite::connect_async(request).await.map(|(socket, _)| socket))
    }

    /// Whether a conversation's details are still on their way.
    pub fn is_pending(&self, conversation_id: &str) -> Result<bool> {
        Ok(self.conversation(conversation_id)?.kind == ConversationKind::Pending)
    }
}

/// A call's message, while something about it changes.
pub(crate) struct StoredCall {
    /// Who started it.
    starter: String,
    pub ended: bool,
    pub record: CallRecord,
}

impl StoredCall {
    /// It's over, so there's nothing to join any more.
    pub fn end(&mut self, at: i64) {
        self.ended = true;
        // Unless it's known already; not knowing (`settle_calls`) is no answer.
        self.record.ended_at.get_or_insert(at);
    }

    /// It wasn't declined after all, so it isn't over.
    fn go_on(&mut self) {
        self.ended = false;
        self.record.ended_at = None;
        self.record.declined = false;
    }

    /// Someone joined. `me`: on one of your devices.
    pub fn answer(&mut self, user: &str, me: bool, at: i64) {
        if user != self.starter {
            self.record.answered_at.get_or_insert(at);
            self.record.joined |= me;
        }
    }

    /// Whether it's something to read for whoever didn't start it. Not once
    /// you've been in it or turned it down, nor when it's over and nobody rang
    /// you: then you haven't missed it. The same as in [`to_read`].
    fn is_news(&self) -> bool {
        let CallRecord { joined, declined, waits, rang_at, .. } = self.record;
        !(joined || declined || waits && self.ended && rang_at.is_none())
    }
}

/// Whether a call is over, and since when it's known here.
pub(crate) fn state_of_call(
    connection: &Connection,
    conversation_id: &str,
    call_id: &str,
) -> Result<(bool, Option<i64>)> {
    let state = connection
        .query_row(
            &format!(
                "SELECT json_extract(body, '$.ended') IS 1, received_at FROM messages
                 WHERE group_id = ?1 AND {IS_CALL} AND json_extract(body, '$.call_id') = ?2"
            ),
            params![conversation_id, call_id],
            |row| Ok((row.get(0)?, Some(row.get(1)?))),
        )
        .optional()?;
    Ok(state.unwrap_or_default())
}

/// The call that someone else had just started when this one began (`at`, by
/// the server's clock): people calling each other at the same moment. That one
/// counts, on everyone's devices.
pub(crate) fn first_call(
    connection: &Connection,
    conversation_id: &str,
    call_id: &str,
    starter: &str,
    at: i64,
) -> Result<Option<String>> {
    Ok(connection
        .query_row(
            "SELECT json_extract(body, '$.call_id') AS first FROM messages
             WHERE group_id = ?1 AND json_extract(body, '$.type') = 'call' AND json_extract(body, '$.ended') IS NOT 1
             AND sender_user_id != ?3 AND status NOT IN ('sending', 'failed')
             AND received_at BETWEEN ?4 - ?5 AND ?4 AND (received_at, first) < (?4, ?2)
             ORDER BY received_at, first LIMIT 1",
            params![conversation_id, call_id, starter, at, AT_ONCE_MS],
            |row| row.get(0),
        )
        .optional()?)
}

/// Something from somebody else, which `came` then, isn't to be read any more
/// (or is, `news`). `false`: it's among what has been read.
fn count_again(connection: &Connection, me: &str, conversation_id: &str, came: i64, news: bool) -> Result<bool> {
    let (more, among) = if news { (1, ">=") } else { (-1, ">") };
    let changed = connection.execute(
        &format!(
            "UPDATE conversations SET unread = unread + ?4 WHERE group_id = ?1 AND unread {among} (
                 SELECT COUNT(*) FROM messages WHERE group_id = ?1 AND received_at > ?2 AND {})",
            to_read("messages", "?3")
        ),
        params![conversation_id, came, me, more],
    )?;
    Ok(changed > 0)
}

/// Note something about a call in its message. `false`: that isn't here (yet).
pub(crate) fn update_call(
    connection: &rusqlite::Connection,
    me: &str,
    conversation_id: &str,
    call_id: &str,
    events: &mut Vec<Event>,
    change: impl FnOnce(&mut StoredCall),
) -> Result<bool> {
    let row: Option<(String, String, String, i64)> = connection
        .query_row(
            &format!(
                "SELECT id, sender_user_id, body, received_at FROM messages WHERE group_id = ?1
                 AND {IS_CALL} AND json_extract(body, '$.call_id') = ?2"
            ),
            params![conversation_id, call_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    let Some((message_id, starter, body, came)) = row else { return Ok(false) };
    let Ok(MessageBody::Call { call_id, video, ended, record }) = serde_json::from_str(&body) else { return Ok(true) };
    let mut call = StoredCall { starter, ended, record };
    let was_news = call.is_news();
    change(&mut call);
    if (call.ended, call.record) == (ended, record) {
        return Ok(true);
    }
    // Whoever wanted to come in has, or can't any more.
    if call.record.waits && (call.ended && !ended || call.record.joined && !record.joined) {
        events.push(Event::AnnouncementGone { conversation_id: conversation_id.to_owned(), id: message_id.clone() });
    }
    let news = call.is_news();
    if news != was_news && call.starter != me && count_again(connection, me, conversation_id, came, news)? {
        events.push(Event::ConversationsChanged);
    }
    let body = MessageBody::Call { call_id, video, ended: call.ended, record: call.record };
    connection.execute(
        "UPDATE messages SET body = ?3 WHERE group_id = ?1 AND id = ?2",
        params![
            conversation_id,
            message_id,
            serde_json::to_string(&body).map_err(|error| Error::Invalid(error.to_string()))?
        ],
    )?;
    events.push(Event::MessageChanged { conversation_id: conversation_id.to_owned(), message_id });
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_it_says_its_from_is_who_sent_it() {
        let item = InboxItem {
            seq: 1,
            kind: InboxKind::Message,
            group_id: String::new(),
            sender_user_id: "bob".into(),
            sender_device_id: "laptop".into(),
            payload: Vec::new(),
            server_time: 0,
            silent: false,
        };
        let named = |user: &str, device: &str| check_sender(&item, Some(&(user.into(), device.into())));
        assert!(named("bob", "laptop").is_ok());
        for (user, device) in [("bob", "phone"), ("carol", "laptop"), ("", "")] {
            assert!(named(user, device).is_err(), "{user} {device}");
        }
        assert!(check_sender(&item, None).is_err());
    }
}
