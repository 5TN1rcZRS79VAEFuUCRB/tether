//! Conversations: creating them, changing who's in them, and sending.

use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};

use openmls::{
    group::GroupContext,
    prelude::{tls_codec::Deserialize as _, tls_codec::Serialize as _, *},
};
use openmls_traits::storage::StorageProvider as _;
use parking_lot::Mutex;
use rand::RngCore;
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};
use tether_proto::{
    self as proto, BlobUploaded, CallToken, CallTokenRequest, ClaimKeyPackages, ClaimedKeyPackages, CommitAccepted,
    CreateGroup, GroupStatus, MessageAccepted, OngoingCall, OngoingCallRequest, SendCommit, SendMessage, SendProposal,
};

use crate::{
    client::{CIPHERSUITE, Client, person},
    emoji,
    error::{Error, Result},
    own::{self, Sign},
    payload::{self, Album, Attachment, Body, CallAction, CustomEmoji, Envelope, LONGEST_NAME},
    provider::Provider,
    seal,
    sync::IS_CALL,
    todo::{self, Task, Todo},
    views::{
        CallJoin, CallRecord, Content, Conversation, ConversationKind, ConversationState, Event, Message, MessageBody,
        MessageStatus, NewFile, Person, Quote, Reaction, Reader,
    },
};

/// How often to retry when the group moved on while we were sending.
const ATTEMPTS: usize = 4;

/// How long the server gets to answer a message.
const SEND_TIMEOUT: Duration = Duration::from_secs(30);

/// How long to go on trying to get a call going. Nobody waits much longer.
const CALL_TRIES: Duration = Duration::from_secs(6);

pub(crate) fn create_config() -> MlsGroupCreateConfig {
    MlsGroupCreateConfig::builder()
        .ciphersuite(CIPHERSUITE)
        .use_ratchet_tree_extension(true)
        .wire_format_policy(PURE_PLAINTEXT_WIRE_FORMAT_POLICY)
        .max_past_epochs(5)
        .sender_ratchet_configuration(SenderRatchetConfiguration::new(20, 2000))
        .build()
}

pub(crate) fn join_config() -> MlsGroupJoinConfig {
    MlsGroupJoinConfig::builder()
        .use_ratchet_tree_extension(true)
        .wire_format_policy(PURE_PLAINTEXT_WIRE_FORMAT_POLICY)
        .max_past_epochs(5)
        .sender_ratchet_configuration(SenderRatchetConfiguration::new(20, 2000))
        .build()
}

pub(crate) fn group_id_from_hex(id: &str) -> Result<GroupId> {
    let bytes = hex::decode(id).map_err(|_| Error::Invalid("bad conversation id".into()))?;
    Ok(GroupId::from_slice(&bytes))
}

pub(crate) fn load_group(provider: &Provider, id: &str) -> Result<MlsGroup> {
    MlsGroup::load(provider.storage(), &group_id_from_hex(id)?)
        .map_err(Error::crypto)?
        .ok_or_else(|| Error::NotFound(format!("Conversation {id}")))
}

/// Ask again when there's no answer, for as long as a call is worth it.
async fn insist<T, A: Future<Output = Result<T>>>(ask: impl Fn() -> A) -> Result<T> {
    let begun = Instant::now();
    loop {
        match ask().await {
            Err(error) if error.is_temporary() && !matches!(error, Error::Behind) && begun.elapsed() < CALL_TRIES => {
                tracing::info!("trying again for the call: {error}");
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            result => return result,
        }
    }
}

/// `(user_id, device_id)` of every device in a group.
pub(crate) fn group_devices(group: &MlsGroup) -> Vec<(String, String)> {
    group
        .members()
        .filter_map(|member| {
            let credential = BasicCredential::try_from(member.credential).ok()?;
            proto::parse_credential_identity(credential.identity())
        })
        .collect()
}

pub(crate) fn store_message(connection: &Connection, message: &Message) -> Result<bool> {
    let body = serde_json::to_string(&message.body).map_err(|error| Error::Invalid(error.to_string()))?;
    let status = serde_json::to_value(message.status)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default();
    let inserted = connection.execute(
        "INSERT OR IGNORE INTO messages (id, group_id, sender_user_id, sender_device_id, sent_at, received_at, body, status)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            message.id,
            message.conversation_id,
            message.sender_user_id,
            "",
            message.sent_at,
            message.received_at,
            body,
            status
        ],
    )?;
    if inserted > 0 {
        // Who came and went is no message to be read.
        let notice = matches!(message.body, MessageBody::Notice { .. });
        // Whoever it's from is in it, so it has got somewhere. Newer devices
        // of this account may not be.
        if !notice
            && message.status != MessageStatus::Sending
            && connection.execute(
                "UPDATE conversations SET dm_peer = NULL WHERE group_id = ?1 AND dm_peer IS NOT NULL",
                params![message.conversation_id],
            )? > 0
        {
            todo::add(connection, Task::OwnDevices, "", "", "")?;
        }
        connection.execute(
            "UPDATE conversations SET last_activity = MAX(last_activity, ?2), unread = unread + ?3 WHERE group_id = ?1",
            params![message.conversation_id, message.received_at, i64::from(!message.outgoing && !notice)],
        )?;
    }
    Ok(inserted > 0)
}

/// The time for something written on this device now: after everything
/// that's there, even if this device's clock is behind the server's.
pub(crate) fn time_for_new(connection: &Connection, conversation_id: &str) -> Result<i64> {
    let latest: Option<i64> = connection.query_row(
        "SELECT MAX(received_at) FROM messages WHERE group_id = ?1",
        params![conversation_id],
        |row| row.get(0),
    )?;
    Ok(crate::now_ms().max(latest.unwrap_or_default() + 1))
}

/// The first time from `at` on that nothing in the conversation has yet, as
/// messages are looked up by their time.
pub(crate) fn free_time(connection: &Connection, conversation_id: &str, at: i64) -> Result<i64> {
    let mut statement = connection.prepare_cached("SELECT 1 FROM messages WHERE group_id = ?1 AND received_at = ?2")?;
    let mut time = at;
    while statement.exists(params![conversation_id, time])? {
        time += 1;
    }
    Ok(time)
}

/// When the newest message of someone else there came.
fn newest_from_others(connection: &Connection, conversation_id: &str, me: &str) -> Result<i64> {
    Ok(connection.query_row(
        "SELECT COALESCE(MAX(received_at), 0) FROM messages WHERE group_id = ?1 AND sender_user_id NOT IN (?2, '')",
        params![conversation_id, me],
        |row| row.get(0),
    )?)
}

fn set_status(connection: &Connection, conversation_id: &str, message_id: &str, status: MessageStatus) -> Result<()> {
    let status =
        serde_json::to_value(status).ok().and_then(|value| value.as_str().map(str::to_owned)).unwrap_or_default();
    connection.execute(
        "UPDATE messages SET status = ?3 WHERE group_id = ?1 AND id = ?2",
        params![conversation_id, message_id, status],
    )?;
    Ok(())
}

fn username(connection: &Connection, user_id: &str) -> String {
    connection
        .query_row("SELECT username FROM users WHERE user_id = ?1", params![user_id], |row| row.get(0))
        .optional()
        .ok()
        .flatten()
        .unwrap_or_else(|| "someone".into())
}

/// The longest text a message can have. Anything longer goes as a file.
pub const MAX_TEXT_SIZE: usize = 64 * 1024;
/// What that's called then.
const LONG_TEXT: &str = "Message.txt";

/// Whether what's `pasted` into a box with `there` already in it goes as a file
/// beside it: together they'd be too long for a message. A few words more
/// aren't a file; then all of it is, once it's sent.
pub fn pasted_as_file(there: &str, pasted: &str) -> bool {
    pasted.len() > 1000 && there.len() + pasted.len() > MAX_TEXT_SIZE
}

/// A message's text as it's sent.
fn checked_text(text: &str) -> Result<&str> {
    let text = text.trim_end();
    if text.trim().is_empty() {
        return Err(Error::Invalid("The message is empty.".into()));
    }
    if text.len() > MAX_TEXT_SIZE {
        return Err(Error::Invalid("The message is too long.".into()));
    }
    Ok(text)
}

/// Fill in what's stored beside a message: its reactions, how many have
/// seen it, and what it replies to.
pub(crate) fn decorate(connection: &Connection, me: &str, message: &mut Message) -> Result<()> {
    let mut reactions: Vec<Reaction> = Vec::new();
    let mut statement = connection.prepare_cached(
        "SELECT r.emoji, r.custom, r.user_id = ?3, COALESCE(u.username, 'someone')
         FROM reactions r LEFT JOIN users u ON u.user_id = r.user_id
         WHERE r.group_id = ?1 AND r.message_id = ?2 AND r.emoji != '' ORDER BY r.at",
    )?;
    let rows = statement.query_map(params![message.conversation_id, message.id, me], |row| {
        Ok((Sign::stored(row.get(0)?, row.get(1)?), row.get::<_, bool>(2)?, row.get::<_, String>(3)?))
    })?;
    for row in rows {
        let (sign, mine, name) = row?;
        let name = if mine { "You".into() } else { name };
        match reactions.iter_mut().find(|reaction| sign.is(&reaction.emoji, reaction.custom.as_ref())) {
            Some(reaction) => {
                reaction.count += 1;
                reaction.names.push(name);
                reaction.mine |= mine;
            }
            None => {
                let Sign { emoji, custom } = sign;
                reactions.push(Reaction { emoji, custom, count: 1, names: vec![name], mine });
            }
        }
    }
    message.reactions = reactions;
    if message.outgoing && message.status == MessageStatus::Sent {
        message.readers = connection
            .prepare_cached(
                "SELECT r.user_id, COALESCE(u.username, '') FROM read_marks r LEFT JOIN users u ON u.user_id = r.user_id
                 WHERE r.group_id = ?1 AND r.user_id != ?2 AND r.until >= ?3 ORDER BY r.until",
            )?
            .query_map(params![message.conversation_id, me, message.received_at], |row| {
                Ok(Reader { user_id: row.get(0)?, username: row.get(1)? })
            })?
            .collect::<rusqlite::Result<_>>()?;
        message.seen_by = message.readers.len() as u32;
    }
    if let Some(target) = message.body.reply_to() {
        message.reply = Some(quote(connection, me, &message.conversation_id, target)?);
    }
    // Ones from before sizes were sent along, measured by this device.
    if let Some(file) = crate::attachments::file_in_mut(&mut message.body)
        && crate::attachments::has_size(file)
    {
        (file.width, file.height) = crate::attachments::known_size(connection, file).unzip();
    }
    Ok(())
}

fn quote(connection: &Connection, me: &str, conversation_id: &str, message_id: &str) -> Result<Quote> {
    let row: Option<(String, String, bool)> = connection
        .prepare_cached("SELECT sender_user_id, body, deleted FROM messages WHERE group_id = ?1 AND id = ?2")?
        .query_row(params![conversation_id, message_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .optional()?;
    let Some((sender, body, deleted)) = row else {
        return Ok(Quote {
            message_id: message_id.to_owned(),
            sender_username: String::new(),
            preview: "An earlier message".into(),
            picture: None,
        });
    };
    let body = if deleted {
        MessageBody::Deleted
    } else {
        serde_json::from_str(&body).unwrap_or(MessageBody::Notice { text: String::new() })
    };
    Ok(Quote {
        message_id: message_id.to_owned(),
        sender_username: if sender == me { "You".into() } else { username(connection, &sender) },
        preview: body.preview(),
        picture: match body {
            MessageBody::Attachment(file) if file.mime.starts_with("image/") => Some(file),
            _ => None,
        },
    })
}

/// Whether `emoji` looks like one reaction rather than arbitrary text.
pub(crate) fn valid_reaction(emoji: &str) -> bool {
    !emoji.is_empty()
        && emoji.len() <= 32
        && emoji.chars().count() <= 10
        && !emoji.chars().any(|character| character.is_whitespace() || character.is_control())
}

impl Client {
    /// Start (or reopen) a one-to-one conversation.
    pub async fn start_dm(&self, username: &str) -> Result<String> {
        let peer = self.find_user(username).await?;
        if peer.user_id == self.account().user_id {
            return Err(Error::Invalid("That's you.".into()));
        }
        // Their answers wouldn't be shown.
        if peer.blocked {
            return Err(Error::Invalid(format!(
                "You blocked {}. Unblock them first, under Blocked People.",
                peer.username
            )));
        }
        let _op = self.inner.op.lock().await;
        if let Some(existing) = self.dm_with(&peer.user_id)? {
            return Ok(existing);
        }
        let id = match self.unfinished_dms(&peer.user_id)?.into_iter().next() {
            Some(id) => id,
            None => self.new_dm(&peer.user_id).await?,
        };
        self.mark_contacts(std::slice::from_ref(&peer.user_id))?;
        self.finish_dm(&id).await?;
        self.emit(Event::ConversationsChanged);
        Ok(id)
    }

    /// Those with someone that an earlier try didn't get to the end of, the
    /// oldest first.
    pub(crate) fn unfinished_dms(&self, user_id: &str) -> Result<Vec<String>> {
        Ok(self
            .db()
            .prepare("SELECT group_id FROM conversations WHERE dm_peer = ?1 AND state != 'left' ORDER BY created_at")?
            .query_map(params![user_id], |row| row.get(0))?
            .collect::<std::result::Result<_, _>>()?)
    }

    /// A new one with only this device in it so far (see `finish_dm`).
    pub(crate) async fn new_dm(&self, user_id: &str) -> Result<String> {
        let id = self.new_group(ConversationKind::Dm, None).await?;
        self.db().execute("UPDATE conversations SET dm_peer = ?2 WHERE group_id = ?1", params![id, user_id])?;
        Ok(id)
    }

    /// Get a new direct conversation to the point where both are in it and
    /// know what it is; nothing to do for any other. Caller holds the op lock.
    pub(crate) async fn finish_dm(&self, id: &str) -> Result<()> {
        let peer: Option<String> = self
            .db()
            .query_row("SELECT dm_peer FROM conversations WHERE group_id = ?1", params![id], |row| row.get(0))
            .optional()?
            .flatten();
        let Some(peer) = peer else { return Ok(()) };
        // They may be in it without this device hearing so, or without what it
        // is: that's told later, if not now.
        todo::for_group(&self.db(), Task::Meta, id)?;
        self.settle_pending_commit(id).await?;
        if !self.in_group(id, &peer)? {
            self.add_devices(id, &[self.account().user_id.clone(), peer.clone()]).await?;
            // The server had no keys for any of their devices: writing here
            // would look sent and reach nobody.
            if !self.in_group(id, &peer)? {
                return Err(cant_be_reached(&username(&self.db(), &peer)));
            }
        } else {
            todo::add(&self.db(), Task::OwnDevices, "", "", "")?;
        }
        self.run_tasks(&[&[Task::Meta]], Some(id)).await
    }

    /// Tell the others in a conversation what it is. Not in a new direct one
    /// that the other isn't in yet: that's taken up again when it's needed.
    pub(crate) async fn tell_meta(&self, id: &str) -> Result<()> {
        self.settle_pending_commit(id).await?;
        // This device doesn't know yet either. Whoever it added hears it from
        // the others, or from this one when it does.
        if self.conversation_kind(id)? == ConversationKind::Pending {
            return Ok(());
        }
        let peer: Option<String> = self
            .db()
            .query_row("SELECT dm_peer FROM conversations WHERE group_id = ?1", params![id], |row| row.get(0))
            .optional()?
            .flatten();
        if let Some(peer) = &peer
            && !self.in_group(id, peer)?
        {
            return Ok(());
        }
        self.send_meta(id).await?;
        if peer.is_some() {
            self.db().execute("UPDATE conversations SET dm_peer = NULL WHERE group_id = ?1", params![id])?;
        }
        Ok(())
    }

    fn in_group(&self, conversation_id: &str, user_id: &str) -> Result<bool> {
        let connection = self.db();
        let provider = Provider::new(self.crypto(), &connection);
        Ok(group_devices(&load_group(&provider, conversation_id)?).iter().any(|(user, _)| user == user_id))
    }

    /// Those of this account's devices, or someone else's, that aren't in a
    /// group, going by what's known here.
    pub(crate) fn not_in_group(&self, conversation_id: &str, user_ids: &[String]) -> Result<Vec<String>> {
        let connection = self.db();
        let present: BTreeSet<String> = {
            let provider = Provider::new(self.crypto(), &connection);
            group_devices(&load_group(&provider, conversation_id)?).into_iter().map(|(_, device)| device).collect()
        };
        let mut wanted = Vec::new();
        for user_id in user_ids {
            let devices: Vec<String> = connection
                .prepare("SELECT device_id FROM devices WHERE user_id = ?1")?
                .query_map(params![user_id], |row| row.get(0))?
                .collect::<std::result::Result<_, _>>()?;
            wanted.extend(devices.into_iter().filter(|device| !present.contains(device)));
        }
        Ok(wanted)
    }

    /// Those of `user_ids` who aren't in the group, by name.
    fn missing(&self, conversation_id: &str, user_ids: &[String]) -> Result<Vec<String>> {
        let mut names = Vec::new();
        for user in user_ids {
            if !self.in_group(conversation_id, user)? {
                names.push(username(&self.db(), user));
            }
        }
        Ok(names)
    }

    /// Start a group conversation with these people.
    pub async fn create_group(&self, name: &str, usernames: &[String]) -> Result<String> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > LONGEST_NAME {
            return Err(Error::Invalid("Group names are 1 to 80 characters.".into()));
        }
        let mut people = Vec::new();
        for username in usernames {
            let person = self.find_user(username).await?;
            if person.user_id != self.account().user_id {
                people.push(person.user_id);
            }
        }
        let _op = self.inner.op.lock().await;
        let id = self.new_group(ConversationKind::Group, Some(name)).await?;
        self.mark_contacts(&people)?;
        {
            let mut connection = self.db();
            let transaction = connection.transaction()?;
            for user in std::iter::once(&self.account().user_id).chain(&people) {
                todo::add(&transaction, Task::AddPerson, &id, user, "")?;
            }
            transaction.commit()?;
        }
        if let Err(error) = self.finish_group(&id).await {
            if !error.is_temporary() {
                return Err(error);
            }
            // It's there already, so they come later rather than it a second time.
            self.inner.news.notify_one();
            let missing = self.missing(&id, &people)?;
            if !missing.is_empty() {
                self.notice(&id, format!("{} will be added once there's a connection.", missing.join(", ")))?;
            }
        }
        self.emit(Event::ConversationsChanged);
        Ok(id)
    }

    /// Get a new group to the point where everyone it was made with is in
    /// it and knows what it is; nothing to do for any other. Caller holds the
    /// op lock.
    pub(crate) async fn finish_group(&self, id: &str) -> Result<()> {
        let waiting = todo::list(&self.db(), &[Task::AddPerson], Some(id))?;
        if waiting.is_empty() {
            return Ok(());
        }
        let users: Vec<String> = waiting.iter().map(|todo| todo.about.clone()).collect();
        match self.add_devices(id, &users).await {
            Err(error) if error.is_temporary() => return Err(error),
            Err(error) => tracing::warn!(conversation = %id, "couldn't add everyone: {error}"),
            Ok(_) => {}
        }
        self.send_meta(id).await?;
        // The group's there without them; say so rather than leave them out quietly.
        let missing = self.missing(id, &users)?;
        if !missing.is_empty() {
            self.notice(id, format!("{} couldn't be added. Try again later.", missing.join(", ")))?;
        }
        let connection = self.db();
        waiting.iter().try_for_each(|todo| todo::done(&connection, todo))
    }

    /// Write something in a conversation, only on this device.
    fn notice(&self, conversation_id: &str, text: String) -> Result<()> {
        let mut events = Vec::new();
        crate::sync::add_notice(&self.db(), conversation_id, text, None, &mut events)?;
        events.into_iter().for_each(|event| self.emit(event));
        Ok(())
    }

    /// Add people to a group.
    pub async fn add_members(&self, conversation_id: &str, usernames: &[String]) -> Result<()> {
        let mut people = Vec::new();
        for username in usernames {
            people.push(self.find_user(username).await?.user_id);
        }
        let _op = self.inner.op.lock().await;
        self.sync_inbox_locked().await?;
        if self.conversation_kind(conversation_id)? == ConversationKind::Dm {
            return Err(Error::Invalid("Make a group to talk with more people.".into()));
        }
        self.mark_contacts(&people)?;
        self.add_devices(conversation_id, &people).await?;
        todo::for_group(&self.db(), Task::Meta, conversation_id)?;
        self.emit(Event::ConversationsChanged);
        self.do_soon(Task::Meta, conversation_id).await?;
        match self.missing(conversation_id, &people)?.as_slice() {
            [] => Ok(()),
            missing => Err(cant_be_reached(&missing.join(", "))),
        }
    }

    /// Rename a group.
    pub async fn rename_group(&self, conversation_id: &str, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > LONGEST_NAME {
            return Err(Error::Invalid("Group names are 1 to 80 characters.".into()));
        }
        self.check_active(conversation_id)?;
        {
            let mut connection = self.db();
            let transaction = connection.transaction()?;
            transaction.execute(
                "UPDATE conversations SET name = ?2, named_at = MAX(?3, named_at + 1) WHERE group_id = ?1 AND kind = 'group'",
                params![conversation_id, name, crate::now_ms()],
            )?;
            todo::for_group(&transaction, Task::Meta, conversation_id)?;
            transaction.commit()?;
        }
        self.emit(Event::ConversationsChanged);
        let _op = self.inner.op.lock().await;
        self.do_soon(Task::Meta, conversation_id).await
    }

    /// Remove someone (all their devices) from a group.
    pub async fn remove_member(&self, conversation_id: &str, user_id: &str) -> Result<()> {
        let _op = self.inner.op.lock().await;
        let there = self.in_group(conversation_id, user_id)?;
        crate::behind::is_to_stay_out(&self.db(), conversation_id, user_id)?;
        let removed = self
            .commit_with_retry(conversation_id, |group, provider, signer| {
                if !group.is_active() {
                    return Err(left());
                }
                let leaves = leaves_of(group, user_id);
                if leaves.is_empty() {
                    return Ok(None);
                }
                let (commit, welcome, _) = group.remove_members(provider, signer, &leaves).map_err(Error::crypto)?;
                Ok(Some((commit, welcome)))
            })
            .await?;
        if there && !removed {
            // Maybe only to be put back (see behind.rs).
            return Err(Error::Invalid(format!(
                "Someone else just took {} out. If they come back, try again.",
                username(&self.db(), user_id)
            )));
        }
        self.emit(Event::ConversationsChanged);
        Ok(())
    }

    /// Leave a conversation, on all of this account's devices; without a
    /// connection, the others in it hear of that later.
    pub async fn leave(&self, conversation_id: &str) -> Result<()> {
        let _op = self.inner.op.lock().await;
        self.check_active(conversation_id)?;
        {
            let mut connection = self.db();
            let transaction = connection.transaction()?;
            crate::sync::leave_behind(&transaction, conversation_id)?;
            todo::for_group(&transaction, Task::Leave, conversation_id)?;
            transaction.commit()?;
        }
        self.emit(Event::ConversationsChanged);
        self.do_soon(Task::Leave, conversation_id).await
    }

    /// Take this account out of a conversation it left: first its other
    /// devices, which would add this one back, then this one, for which
    /// another member's device has to finish it. Caller holds the op lock.
    pub(crate) async fn finish_leaving(&self, todo: &Todo) -> Result<()> {
        let id = &todo.group_id;
        // Added back meanwhile?
        if !self.is_left(id)? {
            return Ok(());
        }
        let out = |error: &Error| matches!(error, Error::Server { status: 403 | 404, .. });
        // The same one again, if it's not known whether an earlier try got
        // through.
        let mut proposal = hex::decode(&todo.detail).ok().filter(|proposal| !proposal.is_empty());
        if proposal.is_none() {
            let me = self.account().user_id.clone();
            let others = self.commit_with_retry(id, |group, provider, signer| {
                let own = group.own_leaf_index();
                let leaves: Vec<LeafNodeIndex> =
                    leaves_of(group, &me).into_iter().filter(|leaf| *leaf != own).collect();
                if leaves.is_empty() || !group.is_active() {
                    return Ok(None);
                }
                let (commit, welcome, _) = group.remove_members(provider, signer, &leaves).map_err(Error::crypto)?;
                Ok(Some((commit, welcome)))
            });
            match others.await {
                Err(error) if out(&error) => return Ok(()),
                others => others?,
            };
        }
        for _ in 0..ATTEMPTS {
            let made = match proposal.take() {
                Some(proposal) => Some(proposal),
                None => self.change_groups(|connection, provider| {
                    let mut group = load_group(provider, id)?;
                    if !group.is_active() {
                        return Ok(None);
                    }
                    let proposal = group
                        .leave_group(provider, self.signer())
                        .map_err(Error::crypto)?
                        .tls_serialize_detached()
                        .map_err(Error::crypto)?;
                    todo::keep_detail(connection, todo, &hex::encode(&proposal))?;
                    Ok(Some(proposal))
                })?,
            };
            let Some(proposal) = made else { return Ok(()) };
            let path = format!("/v1/groups/{id}/proposals");
            match self.api().post_empty(&path, &SendProposal { proposal }).await {
                Ok(()) => return Ok(()),
                Err(Error::Server { current_epoch: Some(epoch), .. }) => self.catch_up_with(id, epoch).await?,
                Err(error) if out(&error) => return Ok(()),
                Err(error) => return Err(error),
            }
        }
        Err(Error::Invalid("The conversation kept changing. Try again.".into()))
    }

    fn is_left(&self, conversation_id: &str) -> Result<bool> {
        let state: Option<String> = self
            .db()
            .query_row("SELECT state FROM conversations WHERE group_id = ?1", params![conversation_id], |row| {
                row.get(0)
            })
            .optional()?;
        Ok(state.as_deref() == Some("left"))
    }

    /// Whether this account is out of a conversation, or this device was taken
    /// out of its group. (One that's only known from another device's history
    /// isn't.)
    pub(crate) fn is_out(&self, conversation_id: &str) -> Result<bool> {
        if self.is_left(conversation_id)? {
            return Ok(true);
        }
        let connection = self.db();
        let provider = Provider::new(self.crypto(), &connection);
        Ok(load_group(&provider, conversation_id).is_ok_and(|group| !group.is_active()))
    }

    /// Take a conversation you're no longer in off the list, with everything
    /// in it on this device.
    pub fn forget(&self, conversation_id: &str) -> Result<()> {
        if self.conversation(conversation_id)?.state != ConversationState::Left {
            return Err(Error::Invalid("Leave it first.".into()));
        }
        let mut connection = self.db();
        let transaction = connection.transaction()?;
        // Also gone for good: another device's history may still have it.
        transaction.execute(
            "UPDATE conversations SET unread = 0, marked = 0, pinned = 0, forgotten_at = MAX(?2, COALESCE(
                 (SELECT MAX(received_at) FROM messages WHERE messages.group_id = conversations.group_id), 0))
             WHERE group_id = ?1",
            params![conversation_id, crate::now_ms()],
        )?;
        transaction.execute("DELETE FROM messages WHERE group_id = ?1", params![conversation_id])?;
        transaction.execute("DELETE FROM reactions WHERE group_id = ?1", params![conversation_id])?;
        transaction.execute("DELETE FROM drafts WHERE group_id = ?1", params![conversation_id])?;
        transaction.commit()?;
        drop(connection);
        self.emit(Event::ConversationsChanged);
        Ok(())
    }

    /// Accept a message request: its people become contacts.
    pub fn accept_request(&self, conversation_id: &str) -> Result<()> {
        let users: Vec<String> = {
            let connection = self.db();
            let provider = Provider::new(self.crypto(), &connection);
            let group = load_group(&provider, conversation_id)?;
            group_devices(&group).into_iter().map(|(user, _)| user).collect()
        };
        self.mark_contacts(&users)?;
        {
            let mut connection = self.db();
            let transaction = connection.transaction()?;
            transaction.execute(
                "UPDATE conversations SET state = 'active' WHERE group_id = ?1 AND state = 'request'",
                params![conversation_id],
            )?;
            crate::behind::may_ask(&transaction, conversation_id)?;
            crate::own::met_in(&transaction, conversation_id)?;
            // They get this account's picture at the next sync (or with its first message).
            todo::for_group(&transaction, Task::Profile, conversation_id)?;
            let until = newest_from_others(&transaction, conversation_id, &self.account().user_id)?;
            todo::add(&transaction, Task::Accepted, conversation_id, "", &until.to_string())?;
            transaction.commit()?;
        }
        self.inner.news.notify_one();
        self.emit(Event::ConversationsChanged);
        Ok(())
    }

    /// Say a request was accepted here, with a "read" up to what was its newest
    /// message then. An earlier version didn't write down which.
    pub(crate) async fn send_accepted(&self, conversation_id: &str, until: Option<i64>) -> Result<()> {
        let until = match until {
            Some(until) => until,
            None => newest_from_others(&self.db(), conversation_id, &self.account().user_id)?,
        };
        self.send_envelope_with(conversation_id, &Envelope::new(Body::Read { until }), false, true).await?;
        self.db().execute(
            "UPDATE conversations SET read_sent = MAX(read_sent, ?2) WHERE group_id = ?1",
            params![conversation_id, until],
        )?;
        Ok(())
    }

    fn mark_contacts(&self, user_ids: &[String]) -> Result<()> {
        let connection = self.db();
        for user_id in user_ids {
            if *user_id != self.account().user_id {
                connection.execute("UPDATE users SET contact = 1 WHERE user_id = ?1", params![user_id])?;
            }
        }
        Ok(())
    }

    fn dm_with(&self, user_id: &str) -> Result<Option<String>> {
        let candidates: Vec<String> = self
            .db()
            .prepare(
                "SELECT group_id FROM conversations
                 WHERE kind = 'dm' AND state != 'left' AND merged_into IS NULL AND dm_peer IS NULL ORDER BY created_at",
            )?
            .query_map([], |row| row.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        let connection = self.db();
        let provider = Provider::new(self.crypto(), &connection);
        let me = &self.account().user_id;
        // Including ones from another device's history that this one hasn't
        // joined yet: starting a second conversation with the same person
        // would split it in two. Only one with nobody else in it.
        Ok(candidates.into_iter().find(|id| {
            let users = member_ids(&provider, &connection, id);
            users.iter().any(|user| user == user_id) && users.iter().all(|user| user == user_id || user == me)
        }))
    }

    fn conversation_kind(&self, conversation_id: &str) -> Result<ConversationKind> {
        let kind: String = self
            .db()
            .query_row("SELECT kind FROM conversations WHERE group_id = ?1", params![conversation_id], |row| row.get(0))
            .optional()?
            .ok_or_else(|| Error::NotFound("That conversation".into()))?;
        Ok(serde_json::from_value(serde_json::Value::String(kind)).unwrap_or(ConversationKind::Pending))
    }

    /// Change MLS state in the database, all or nothing: the app can be ended
    /// at any moment, and a group written by halves is lost to this device.
    pub(crate) fn change_groups<T>(&self, change: impl FnOnce(&Connection, &Provider) -> Result<T>) -> Result<T> {
        let mut connection = self.db();
        let transaction = connection.transaction()?;
        let done = change(&transaction, &Provider::new(self.crypto(), &transaction))?;
        transaction.commit()?;
        Ok(done)
    }

    /// Make a new MLS group holding only this device, and register it.
    pub(crate) async fn new_group(&self, kind: ConversationKind, name: Option<&str>) -> Result<String> {
        let mut raw = [0u8; 16];
        rand::thread_rng().fill_bytes(&mut raw);
        let id = hex::encode(raw);
        let group_info = self.change_groups(|_, provider| {
            let group = MlsGroup::new_with_group_id(
                provider,
                self.signer(),
                &create_config(),
                GroupId::from_slice(&raw),
                self.credential_with_key(),
            )
            .map_err(Error::crypto)?;
            group
                .export_group_info(provider.crypto(), self.signer(), true)
                .map_err(Error::crypto)?
                .tls_serialize_detached()
                .map_err(Error::crypto)
        })?;
        self.api().post_empty("/v1/groups", &CreateGroup { group_info }).await?;
        let kind = serde_json::to_value(kind).ok().and_then(|value| value.as_str().map(str::to_owned));
        let now = crate::now_ms();
        self.db().execute(
            "INSERT INTO conversations (group_id, kind, name, state, created_at, last_activity)
             VALUES (?1, ?2, ?3, 'active', ?4, ?4)",
            params![id, kind, name, now],
        )?;
        Ok(id)
    }

    /// Commit something to a group, retrying when the group moved on first.
    /// `build` returns the commit and Welcome, or `None` when there's nothing
    /// to do any more.
    pub(crate) async fn commit_with_retry<F>(&self, conversation_id: &str, mut build: F) -> Result<bool>
    where
        F: FnMut(
            &mut MlsGroup,
            &Provider,
            &openmls_basic_credential::SignatureKeyPair,
        ) -> Result<Option<(MlsMessageOut, Option<MlsMessageOut>)>>,
    {
        self.settle_pending_commit(conversation_id).await?;
        self.check_not_behind(conversation_id).await?;
        for _ in 0..ATTEMPTS {
            let built = self.change_groups(|_, provider| {
                let mut group = load_group(provider, conversation_id)?;
                let Some((commit, welcome)) = build(&mut group, provider, self.signer())? else { return Ok(None) };
                let commit = commit.tls_serialize_detached().map_err(Error::crypto)?;
                let welcome =
                    welcome.map(|welcome| welcome.tls_serialize_detached()).transpose().map_err(Error::crypto)?;
                Ok(Some(SendCommit { commit, welcome }))
            })?;
            let Some(built) = built else { return Ok(false) };
            let result: Result<CommitAccepted> =
                self.api().post(&format!("/v1/groups/{conversation_id}/commit"), &built).await;
            if let Err(error) = &result
                && error.is_temporary()
            {
                // The server may have made the change all the same. Keep it
                // until that's known: dropping one that was made would leave
                // this device behind the others for good.
                todo::for_group(&self.db(), Task::Settle, conversation_id)?;
                return result.map(|_| true);
            }
            let mut events = Vec::new();
            let epoch = self.change_groups(|connection, provider| {
                let mut group = load_group(provider, conversation_id)?;
                if result.is_ok() {
                    self.merge_own_commit(connection, &mut group, conversation_id, &mut events)?;
                } else {
                    group.clear_pending_commit(provider.storage()).map_err(Error::crypto)?;
                }
                Ok(group.epoch().as_u64())
            })?;
            for event in events {
                self.emit(event);
            }
            match result {
                Ok(_) => {
                    self.emit(Event::EpochChanged { conversation_id: conversation_id.to_owned(), epoch });
                    // Who's in it, say: someone left and this device made it so.
                    self.emit(Event::ConversationsChanged);
                    return Ok(true);
                }
                Err(Error::Server { current_epoch: Some(epoch), .. }) => {
                    self.catch_up_with(conversation_id, epoch).await?
                }
                Err(error) => return Err(error),
            }
        }
        Err(Error::Invalid("The conversation kept changing. Try again.".into()))
    }

    /// The server says a group has changed, up to `epoch`: get what's new.
    async fn catch_up_with(&self, conversation_id: &str, epoch: u64) -> Result<()> {
        self.sync_inbox_locked().await?;
        let connection = self.db();
        let group = load_group(&Provider::new(self.crypto(), &connection), conversation_id)?;
        // Everything there was is in: what's missing isn't coming. Unless this
        // device was taken out, and what came after that isn't its business.
        if group.is_active() && group.epoch().as_u64() < epoch {
            crate::behind::lost_track(&connection, conversation_id)?;
            self.inner.news.notify_one();
            return Err(Error::Behind);
        }
        Ok(())
    }

    /// Apply this device's own change, which the server has made.
    fn merge_own_commit(
        &self,
        connection: &Connection,
        group: &mut MlsGroup,
        conversation_id: &str,
        events: &mut Vec<Event>,
    ) -> Result<()> {
        let provider = Provider::new(self.crypto(), connection);
        let before = group_devices(group);
        let taken = crate::behind::being_taken(connection, group)?;
        group.merge_pending_commit(&provider).map_err(Error::crypto)?;
        let (came, went) = crate::behind::came_and_went(connection, group, &before, crate::now_ms())?;
        crate::behind::took_out(connection, group, taken)?;
        let me = &self.account().user_id;
        // Not for the people added to a brand-new conversation.
        let new = before.iter().all(|(user, _)| user == me);
        let mut news = Vec::new();
        for user in came {
            if !crate::missed::only_gone(connection, conversation_id, &user)? && !new {
                news.push((user, "joined"));
            }
        }
        news.extend(went.into_iter().map(|user| (user, "left")));
        for (user, what) in news {
            let name = crate::sync::username_or(connection, &user, "Someone");
            crate::sync::add_notice(connection, conversation_id, format!("{name} {what}."), None, events)?;
        }
        Ok(())
    }

    /// Like `merge_own_commit`, for a change whose answer never came and
    /// that turns out to have been made.
    pub(crate) fn merge_late(
        &self,
        connection: &Connection,
        group: &mut MlsGroup,
        conversation_id: &str,
        events: &mut Vec<Event>,
    ) -> Result<()> {
        self.merge_own_commit(connection, group, conversation_id, events)?;
        // Anyone it added still has to hear what this conversation is.
        todo::for_group(connection, Task::Meta, conversation_id)?;
        events.push(Event::EpochChanged {
            conversation_id: crate::merge::shown_in(connection, conversation_id)?,
            epoch: group.epoch().as_u64(),
        });
        events.push(Event::ConversationsChanged);
        Ok(())
    }

    /// The epoch of a change of this device's that it doesn't know the
    /// outcome of.
    fn pending_epoch(&self, conversation_id: &str) -> Result<Option<u64>> {
        let connection = self.db();
        let provider = Provider::new(self.crypto(), &connection);
        Ok(match load_group(&provider, conversation_id) {
            Ok(group) if group.pending_commit().is_some() => Some(group.epoch().as_u64()),
            Ok(_) | Err(Error::NotFound(_)) => None,
            Err(error) => return Err(error),
        })
    }

    /// After a change whose answer never came (or a crash before it did):
    /// find out whether the server made it, and apply or drop it. Caller
    /// holds the op lock.
    pub(crate) async fn settle_pending_commit(&self, conversation_id: &str) -> Result<()> {
        if self.pending_epoch(conversation_id)?.is_none() {
            return Ok(());
        }
        // The server's epoch first, then the inbox: had someone else's change
        // been the one to get in, it's in the inbox by now, and applying it
        // drops this one.
        let status: Option<GroupStatus> = match self.api().get(&format!("/v1/groups/{conversation_id}")).await {
            Ok(status) => Some(status),
            // Not in the group any more.
            Err(Error::Server { status: 403 | 404, .. }) => None,
            Err(error) => return Err(error),
        };
        self.sync_inbox_locked().await?;
        let Some(epoch) = self.pending_epoch(conversation_id)? else { return Ok(()) };
        let mut events = Vec::new();
        self.change_groups(|connection, provider| {
            let mut group = load_group(provider, conversation_id)?;
            if status.is_some_and(|status| status.epoch > epoch) {
                self.merge_late(connection, &mut group, conversation_id, &mut events)?;
                // Unless it was someone else's, which this device missed.
                crate::behind::lost_track(connection, conversation_id)
            } else {
                group.clear_pending_commit(provider.storage()).map_err(Error::crypto)
            }
        })?;
        events.into_iter().for_each(|event| self.emit(event));
        self.inner.news.notify_one();
        Ok(())
    }

    /// Add every device of `user_ids` that isn't in the group yet. Caller
    /// holds the op lock. Returns whether anything was added.
    pub(crate) async fn add_devices(&self, conversation_id: &str, user_ids: &[String]) -> Result<bool> {
        self.settle_pending_commit(conversation_id).await?;
        for user_id in user_ids {
            self.refresh_user(user_id).await?;
        }
        let wanted = self.not_in_group(conversation_id, user_ids)?;
        if wanted.is_empty() {
            return Ok(false);
        }
        let key_packages = self.claim(user_ids, &wanted).await?;
        if key_packages.is_empty() {
            return Ok(false);
        }
        self.add_claimed(conversation_id, &key_packages, |_| Ok(true)).await
    }

    /// Get what it takes to add some devices of these people to a group, as
    /// far as they can be.
    pub(crate) async fn claim(&self, user_ids: &[String], devices: &[String]) -> Result<Vec<KeyPackage>> {
        let claimed: ClaimedKeyPackages = self
            .api()
            .post(
                "/v1/keypackages/claim",
                &ClaimKeyPackages { user_ids: user_ids.to_vec(), device_ids: devices.to_vec() },
            )
            .await?;
        let mut key_packages = Vec::new();
        let connection = self.db();
        for claimed in claimed.key_packages {
            if !devices.contains(&claimed.device_id) {
                continue;
            }
            match self.check_key_package(&connection, &claimed.user_id, &claimed.device_id, &claimed.key_package) {
                Ok(key_package) => key_packages.push(key_package),
                Err(error) => tracing::warn!(device = %claimed.device_id, "skipping a key package: {error}"),
            }
        }
        Ok(key_packages)
    }

    /// Add devices with what was claimed for them, except those that are in
    /// the group by now, and as long as they're `wanted` there. Returns
    /// whether any was added.
    pub(crate) async fn add_claimed(
        &self,
        conversation_id: &str,
        key_packages: &[KeyPackage],
        wanted: impl Fn(&Connection) -> Result<bool>,
    ) -> Result<bool> {
        self.commit_with_retry(conversation_id, |group, provider, signer| {
            if !group.is_active() {
                return Err(left());
            }
            if !wanted(provider.connection)? {
                return Ok(None);
            }
            let present: BTreeSet<String> = group_devices(group).into_iter().map(|(_, device)| device).collect();
            let fresh: Vec<KeyPackage> = key_packages
                .iter()
                .filter(|key_package| {
                    BasicCredential::try_from(key_package.leaf_node().credential().clone())
                        .ok()
                        .and_then(|credential| proto::parse_credential_identity(credential.identity()))
                        .is_some_and(|(_, device)| !present.contains(&device))
                })
                .cloned()
                .collect();
            if fresh.is_empty() {
                return Ok(None);
            }
            let (commit, welcome, _) = group.add_members(provider, signer, &fresh).map_err(Error::crypto)?;
            Ok(Some((commit, Some(welcome))))
        })
        .await
    }

    /// A claimed key package must be valid and belong to the device the
    /// server said, with the key that device's certificate vouches for.
    fn check_key_package(
        &self,
        connection: &Connection,
        user_id: &str,
        device_id: &str,
        bytes: &[u8],
    ) -> Result<KeyPackage> {
        let key_package = KeyPackageIn::tls_deserialize_exact(bytes)
            .map_err(Error::crypto)?
            .validate(self.crypto(), ProtocolVersion::Mls10)
            .map_err(Error::crypto)?;
        let leaf = key_package.leaf_node();
        let identity = BasicCredential::try_from(leaf.credential().clone())
            .ok()
            .and_then(|credential| proto::parse_credential_identity(credential.identity()));
        if identity != Some((user_id.to_owned(), device_id.to_owned())) {
            return Err(Error::Crypto("the key package is for another device".into()));
        }
        let expected = connection
            .query_row(
                "SELECT signature_key FROM devices WHERE device_id = ?1 AND user_id = ?2",
                params![device_id, user_id],
                |row| row.get::<_, Vec<u8>>(0),
            )
            .optional()?;
        if expected.as_deref() != Some(leaf.signature_key().as_slice()) {
            return Err(Error::Crypto("the key package's key isn't the device's certified key".into()));
        }
        Ok(key_package)
    }

    /// Tell members what this conversation is (kind and name).
    pub(crate) async fn send_meta(&self, conversation_id: &str) -> Result<()> {
        let (kind, name, named_at): (String, Option<String>, i64) = self.db().query_row(
            "SELECT kind, name, named_at FROM conversations WHERE group_id = ?1",
            params![conversation_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        let kind = if kind == "dm" { payload::ConversationKind::Dm } else { payload::ConversationKind::Group };
        let picture = match kind {
            payload::ConversationKind::Group => crate::profile::profile_of(&self.db(), conversation_id)?,
            payload::ConversationKind::Dm => None,
        };
        self.send_envelope(
            conversation_id,
            &Envelope::new(Body::Meta { kind, name, named_at: Some(named_at), picture }),
            false,
        )
        .await
        .map(drop)
    }

    /// Encrypt and send. Caller holds the op lock. Returns the server's time.
    pub(crate) async fn send_envelope(&self, conversation_id: &str, envelope: &Envelope, ring: bool) -> Result<i64> {
        self.send_envelope_with(conversation_id, envelope, ring, false).await
    }

    /// Whether the others may want to be notified of it.
    fn worth_telling(&self, conversation_id: &str, body: &Body) -> bool {
        match body {
            Body::Text { .. } | Body::Attachment { .. } | Body::Call { action: CallAction::Start { .. }, .. } => true,
            // Only its author does, and in a group the server isn't told who
            // that is: their devices find out when they next look.
            Body::Reaction { target, remove: false, .. } => self
                .db()
                .query_row(
                    "SELECT 1 FROM messages m JOIN conversations c ON c.group_id = m.group_id AND c.kind = 'dm'
                     WHERE m.group_id = ?1 AND m.id = ?2 AND m.sender_user_id != ?3",
                    params![conversation_id, target, self.account().user_id],
                    |_| Ok(()),
                )
                .is_ok(),
            _ => false,
        }
    }

    /// `send_envelope`, optionally without waking the others' sleeping devices.
    pub(crate) async fn send_envelope_with(
        &self,
        conversation_id: &str,
        envelope: &Envelope,
        ring: bool,
        quiet: bool,
    ) -> Result<i64> {
        let mut envelope = envelope.clone();
        // Everything but read receipts carries this account's profile.
        if envelope.profile.is_none() && !matches!(envelope.body, Body::Read { .. }) {
            envelope.profile = self.own_profile();
        }
        for emoji in envelope.body.emojis_mut() {
            self.put_emoji(emoji).await?;
        }
        let plaintext = envelope.encode();
        let background = !ring && !self.worth_telling(conversation_id, &envelope.body);
        // A message has one place among the others, however often it's sent.
        // What's done to one counts from the last time it's told, as this
        // device ignores what the account's others do to it until then. Not
        // the envelope's id itself, which is the members' business.
        let start = matches!(envelope.body, Body::Call { action: CallAction::Start { .. }, .. });
        let once = (start || matches!(envelope.body, Body::Text { .. } | Body::Attachment(_) | Body::Ring { .. }))
            .then(|| hex::encode(&Sha256::digest(format!("tether once {}", envelope.id))[..16]));
        let ring_only = if let Body::Ring { to, .. } = &envelope.body { to.clone() } else { Vec::new() };
        if self.is_left(conversation_id)? {
            return Err(left());
        }
        self.settle_pending_commit(conversation_id).await?;
        self.check_not_behind(conversation_id).await?;
        for _ in 0..ATTEMPTS {
            // `None` when something else has to happen first.
            let message = self.change_groups(|_, provider| {
                let mut group = load_group(provider, conversation_id).map_err(|error| match error {
                    // A conversation from another device's history, not joined here yet.
                    Error::NotFound(_) => not_joined(),
                    other => other,
                })?;
                if !group.is_active() {
                    return Err(left());
                }
                if group.pending_proposals().next().is_some() {
                    return Ok(None);
                }
                group
                    .create_message(provider, self.signer(), &plaintext)
                    .map_err(Error::crypto)?
                    .tls_serialize_detached()
                    .map(Some)
                    .map_err(Error::crypto)
            })?;
            // Someone is leaving, and no device has seen to it yet.
            let Some(message) = message else {
                self.commit_proposals(conversation_id).await?;
                continue;
            };
            // A connection that died unnoticed would otherwise hold up
            // everything else for minutes.
            let path = format!("/v1/groups/{conversation_id}/messages");
            let ring_only = ring_only.clone();
            let request = SendMessage { message, ring, quiet, background, once: once.clone(), ring_only };
            let result: Result<MessageAccepted> =
                match tokio::time::timeout(SEND_TIMEOUT, self.api().post(&path, &request)).await {
                    Ok(result) => result,
                    Err(_) => Err(Error::Network("no answer".into())),
                };
            match result {
                Ok(accepted) => return Ok(accepted.server_time),
                Err(Error::Server { current_epoch: Some(epoch), .. }) => {
                    self.catch_up_with(conversation_id, epoch).await?
                }
                // Taken out, without having heard so.
                Err(error) if error.code() == Some("not_member") && !self.is_left(conversation_id)? => {
                    self.sync_inbox_locked().await?;
                    if !self.is_out(conversation_id)? {
                        self.is_out_of(conversation_id)?;
                    }
                    return Err(left());
                }
                Err(error) => return Err(error),
            }
        }
        Err(Error::Invalid("The conversation kept changing. Try again.".into()))
    }

    /// Store an outgoing message and send it. One that can't go right now
    /// waits (see outbox.rs) and comes back as "sending"; except a call,
    /// which rings now or not at all.
    async fn send_body(
        &self,
        conversation_id: &str,
        envelope: Envelope,
        shown: MessageBody,
        ring: bool,
    ) -> Result<Message> {
        self.check_joined(conversation_id)?;
        let mut message = self.show_unsent(conversation_id, vec![(envelope.clone(), shown)])?.remove(0);
        // A call is now or never.
        if !matches!(envelope.body, Body::Call { .. }) {
            let result = self.send_stored(&message.id).await;
            self.stored_status(&mut message)?;
            return result.map(|()| message);
        }
        let _op = self.inner.op.lock().await;
        // It may be ringing there already, and only the answer got lost.
        let result = insist(|| self.send_envelope(conversation_id, &envelope, ring)).await;
        message.conversation_id = crate::merge::shown_in(&self.db(), &message.conversation_id)?;
        message.status = if result.is_ok() { MessageStatus::Sent } else { MessageStatus::Failed };
        set_status(&self.db(), &message.conversation_id, &message.id, message.status)?;
        if let Ok(server_time) = result {
            // Sort by the server's clock, like everything received.
            message.received_at = server_time;
            self.db().execute(
                "UPDATE messages SET received_at = ?3 WHERE group_id = ?1 AND id = ?2",
                params![message.conversation_id, message.id, server_time],
            )?;
        }
        self.message_changed(&message.conversation_id, &message.id);
        result.map(|_| message)
    }

    /// Where this conversation is shown: an app may still have the one open that
    /// has just become part of another.
    pub(crate) fn shown(&self, conversation_id: &str) -> Result<String> {
        crate::merge::shown_in(&self.db(), conversation_id)
    }

    fn check_joined(&self, conversation_id: &str) -> Result<()> {
        // The others may not know yet.
        if self.is_left(conversation_id)? {
            return Err(left());
        }
        let connection = self.db();
        let provider = Provider::new(self.crypto(), &connection);
        if matches!(load_group(&provider, conversation_id), Err(Error::NotFound(_)))
            && connection
                .query_row("SELECT 1 FROM conversations WHERE group_id = ?1", params![conversation_id], |_| Ok(()))
                .optional()?
                .is_some()
        {
            return Err(not_joined());
        }
        Ok(())
    }

    /// Whether this device can say something in a conversation.
    fn check_active(&self, conversation_id: &str) -> Result<()> {
        self.check_joined(conversation_id)?;
        let connection = self.db();
        let provider = Provider::new(self.crypto(), &connection);
        if load_group(&provider, conversation_id)?.is_active() { Ok(()) } else { Err(left()) }
    }

    /// Put new messages in the conversation, to be sent, all of them at once; or
    /// in the one that it has just become part of.
    fn show_unsent(&self, conversation_id: &str, new: Vec<(Envelope, MessageBody)>) -> Result<Vec<Message>> {
        let mut connection = self.db();
        let transaction = connection.transaction()?;
        let conversation_id = crate::merge::shown_in(&transaction, conversation_id)?;
        let mut messages = Vec::new();
        for (envelope, body) in new {
            let mut message = Message {
                id: envelope.id,
                conversation_id: conversation_id.clone(),
                sender_user_id: self.account().user_id.clone(),
                sender_username: self.account().username.clone(),
                outgoing: true,
                sent_at: envelope.sent_at,
                received_at: time_for_new(&transaction, &conversation_id)?,
                body,
                status: MessageStatus::Sending,
                edited: false,
                reactions: Vec::new(),
                seen_by: 0,
                readers: Vec::new(),
                reply: None,
                uploaded: None,
            };
            if !store_message(&transaction, &message)? {
                return Err(Error::Invalid("There's a message with this id already.".into()));
            }
            decorate(&transaction, &self.account().user_id, &mut message)?;
            messages.push(message);
        }
        transaction.commit()?;
        drop(connection);
        for message in &messages {
            self.emit(Event::Message { message: message.clone(), silent: false });
        }
        Ok(messages)
    }

    pub async fn send_text(&self, conversation_id: &str, text: &str) -> Result<Message> {
        self.send_reply(conversation_id, text, None).await
    }

    /// Send text, answering message `reply_to` when given. What's too long for a
    /// message, as logs are, goes as a text file.
    pub async fn send_reply(&self, conversation_id: &str, text: &str, reply_to: Option<&str>) -> Result<Message> {
        self.send_as(None, conversation_id, text, reply_to).await
    }

    /// The same for an app that shows the message before it's stored: it says
    /// what the message's id is to be, 32 random hex digits, to know it again.
    pub async fn send_as(
        &self,
        id: Option<&str>,
        conversation_id: &str,
        text: &str,
        reply_to: Option<&str>,
    ) -> Result<Message> {
        let emojis = own::own(&self.db())?;
        self.note_used(text, &emojis)?;
        self.send_text_with(&emojis, id, conversation_id, text, reply_to).await
    }

    /// The same with these emoji for those that are named in it.
    pub(crate) async fn send_text_with(
        &self,
        emojis: &[CustomEmoji],
        id: Option<&str>,
        conversation_id: &str,
        text: &str,
        reply_to: Option<&str>,
    ) -> Result<Message> {
        id.map_or(Ok(()), check_id)?;
        let text = text.trim_end();
        let long = text.len() > MAX_TEXT_SIZE;
        if !long {
            checked_text(text)?;
        }
        let reply_to = reply_to.map(str::to_owned);
        // Not worth holding up the message for.
        let (client, conversation) = (self.clone(), conversation_id.to_owned());
        tokio::spawn(async move {
            let _ = client.set_typing(&conversation, false).await;
        });
        let (body, shown) = if long {
            self.check_joined(conversation_id)?;
            let mut attachment = self.prepare_attachment(text.as_bytes(), "text/plain", LONG_TEXT).await?;
            attachment.reply_to = reply_to;
            (Body::Attachment(attachment.clone()), MessageBody::Attachment(attachment))
        } else {
            let (text, emojis) = (text.to_owned(), own::in_text(text, emojis));
            (
                Body::Text { text: text.clone(), reply_to: reply_to.clone(), emojis: emojis.clone() },
                MessageBody::Text { text, reply_to, link: None, emojis },
            )
        };
        self.send_body(conversation_id, envelope(id, body), shown, false).await
    }

    /// Remember which emoji somebody used here.
    fn note_used(&self, text: &str, emojis: &[CustomEmoji]) -> Result<()> {
        if text.len() > MAX_TEXT_SIZE {
            return Ok(());
        }
        let own: Vec<String> = own::in_text(text, emojis).iter().map(CustomEmoji::id).collect();
        own::used(&self.db(), emoji::inside(text).into_iter().chain(own.iter().map(String::as_str)))
    }

    /// React to a message with `emoji`, replacing your earlier reaction to
    /// it; `None` takes yours away. One that somebody made is given by its id
    /// (`CustomEmoji::id`): one of your own, or one that the message or a
    /// reaction to it has. It shows at once, and the others hear of it as soon
    /// as there's a connection (as with editing and deleting).
    pub async fn react(&self, conversation_id: &str, message_id: &str, emoji: Option<&str>) -> Result<()> {
        let conversation_id = &self.shown(conversation_id)?;
        let me = self.account().user_id.clone();
        let sign = emoji.map(|emoji| self.sign(conversation_id, message_id, emoji)).transpose()?;
        let current = self
            .db()
            .query_row(
                "SELECT emoji, custom FROM reactions
                 WHERE group_id = ?1 AND message_id = ?2 AND user_id = ?3 AND emoji != ''",
                params![conversation_id, message_id, me],
                |row| Ok(Sign::stored(row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let remove = sign.is_none();
        let sign = match (sign, current) {
            (Some(sign), Some(current)) if current.is(&sign.emoji, sign.custom.as_ref()) => return Ok(()),
            (Some(sign), _) | (None, Some(sign)) => sign,
            (None, None) => return Ok(()),
        };
        self.check_active(conversation_id)?;
        let custom = sign.custom.clone().filter(|_| !remove);
        {
            let mut connection = self.db();
            let transaction = connection.transaction()?;
            let given = (!remove).then_some(&sign);
            if !crate::sync::apply_reaction(&transaction, conversation_id, message_id, &me, given, None)? {
                return Ok(());
            }
            if !remove {
                own::used(&transaction, [custom.as_ref().map_or(sign.emoji.clone(), CustomEmoji::id).as_str()])?;
            }
            todo::say(&transaction, conversation_id, message_id, sign.body(message_id.to_owned(), remove))?;
            transaction.commit()?;
        }
        self.message_changed(conversation_id, message_id);
        self.put_ahead(custom.as_slice()).await;
        let _op = self.inner.op.lock().await;
        self.do_soon(Task::Say, conversation_id).await
    }

    /// Upload what's to be said next with, while nothing has to wait for it.
    /// If that doesn't work, it's tried again as it's said.
    async fn put_ahead(&self, emojis: &[CustomEmoji]) {
        if let Err(error) = self.put_emojis(emojis).await {
            tracing::info!("an emoji has to wait: {error}");
        }
    }

    fn message_changed(&self, conversation_id: &str, message_id: &str) {
        self.emit(Event::MessageChanged {
            conversation_id: conversation_id.to_owned(),
            message_id: message_id.to_owned(),
        });
    }

    /// Tell the others in the conversation (and your other devices) how far
    /// you've read. Call it while the conversation is on screen; it only
    /// sends when there's something newer, and never in a message request.
    pub async fn send_read_receipt(&self, conversation_id: &str) -> Result<()> {
        let me = self.account().user_id.clone();
        let (until, sent, state): (Option<i64>, i64, String) = {
            let connection = self.db();
            let Some((sent, state)) = connection
                .query_row(
                    "SELECT read_sent, state FROM conversations WHERE group_id = ?1",
                    params![conversation_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?
            else {
                return Ok(());
            };
            let until = connection.query_row(
                "SELECT MAX(received_at) FROM messages WHERE group_id = ?1 AND sender_user_id NOT IN (?2, '')",
                params![conversation_id, me],
                |row| row.get(0),
            )?;
            (until, sent, state)
        };
        let Some(until) = until.filter(|until| *until > sent) else {
            return Ok(());
        };
        if state != "active" {
            return Ok(());
        }
        todo::read(&self.db(), conversation_id, until)?;
        let _op = self.inner.op.lock().await;
        self.do_soon(Task::Read, conversation_id).await
    }

    /// Caller holds the op lock.
    pub(crate) async fn send_read(&self, conversation_id: &str, until: i64) -> Result<()> {
        self.send_envelope_with(conversation_id, &Envelope::new(Body::Read { until }), false, true).await?;
        self.db().execute(
            "UPDATE conversations SET read_sent = MAX(read_sent, ?2) WHERE group_id = ?1",
            params![conversation_id, until],
        )?;
        Ok(())
    }

    /// Send files in this order, shown together if there are several; the
    /// caption goes with the last, right under them all, and what they answer
    /// (`reply_to`) with the first.
    ///
    /// They're all in the conversation at once, before the first is uploaded,
    /// and go by themselves from there, even if the app is closed meanwhile.
    /// One that's too big or can't be read is left out, and said so once the
    /// others have gone. A caption that's too long for a message is one more
    /// file.
    pub async fn send_files(
        &self,
        conversation_id: &str,
        files: Vec<NewFile>,
        caption: Option<&str>,
        reply_to: Option<&str>,
    ) -> Result<()> {
        self.send_files_as(&[], conversation_id, files, caption, reply_to).await
    }

    /// The same for an app that wants to know their messages again: it says
    /// what the ids are to be, one for each file, as in `send_as`.
    pub async fn send_files_as(
        &self,
        ids: &[String],
        conversation_id: &str,
        files: Vec<NewFile>,
        caption: Option<&str>,
        reply_to: Option<&str>,
    ) -> Result<()> {
        ids.iter().try_for_each(|id| check_id(id))?;
        self.check_joined(conversation_id)?;
        let files = files.into_iter().enumerate().map(|(index, file)| (ids.get(index), file));
        let (mut files, too_big): (Vec<_>, Vec<_>) = files.partition(|(_, file)| file.content.fits());
        let mut caption = caption;
        if let Some(long) = caption.take_if(|caption| caption.len() > MAX_TEXT_SIZE) {
            let content = Content::Bytes(long.as_bytes().to_vec());
            files.push((None, NewFile { name: LONG_TEXT.into(), mime: "text/plain".into(), content }));
        }
        let emojis = own::own(&self.db())?;
        self.note_used(caption.unwrap_or_default(), &emojis)?;
        let mut ready = Vec::new();
        let mut left_out = Ok(());
        for (id, NewFile { name, mime, content }) in files {
            let prepared = match content.take().await {
                Ok(bytes) => self.prepare_attachment(&bytes, &mime, &name).await,
                Err(error) => Err(Error::Invalid(format!("Couldn't read {name}: {error}"))),
            };
            match prepared {
                Ok(attachment) => ready.push((id, attachment)),
                Err(error) => left_out = Err(error),
            }
        }
        let album = (ready.len() > 1).then(|| uuid::Uuid::new_v4().simple().to_string());
        let count = ready.len() as u32;
        let new = (0..count).zip(ready).map(|(index, (id, mut attachment))| {
            attachment.caption = caption.filter(|_| index + 1 == count).map(str::to_owned);
            attachment.emojis = own::in_text(attachment.caption.as_deref().unwrap_or_default(), &emojis);
            attachment.reply_to = reply_to.filter(|_| index == 0).map(str::to_owned);
            attachment.album = album.clone().map(|id| Album { id, index, count });
            let body = Body::Attachment(attachment.clone());
            (envelope(id.map(String::as_str), body), MessageBody::Attachment(attachment))
        });
        let mut result = Ok(());
        for message in self.show_unsent(conversation_id, new.collect())? {
            let sent = self.send_stored(&message.id).await;
            result = result.and(sent);
        }
        for (_, file) in &too_big {
            if let Content::Copy(path) = &file.content {
                let _ = tokio::fs::remove_file(path).await;
            }
        }
        match too_big.as_slice() {
            [] => result.and(left_out),
            [(_, file)] => Err(Error::Invalid(format!("{} is too big: files can be at most 100 MB.", file.name))),
            files => Err(Error::Invalid(format!("{} files are too big: at most 100 MB each.", files.len()))),
        }
    }

    /// Encrypt a file, upload it, and send it.
    pub async fn send_attachment(
        &self,
        conversation_id: &str,
        bytes: &[u8],
        mime: &str,
        name: &str,
        caption: Option<&str>,
    ) -> Result<Message> {
        self.send_album_item(conversation_id, bytes, mime, name, caption, None).await
    }

    /// Like `send_attachment`, as one of several sent together (`album`),
    /// which apps show together.
    pub async fn send_album_item(
        &self,
        conversation_id: &str,
        bytes: &[u8],
        mime: &str,
        name: &str,
        caption: Option<&str>,
        album: Option<Album>,
    ) -> Result<Message> {
        let mut attachment = self.prepare_attachment(bytes, mime, name).await?;
        attachment.caption = caption.map(str::to_owned);
        attachment.emojis = own::in_text(caption.unwrap_or_default(), &own::own(&self.db())?);
        attachment.album = album;
        self.send_attached(conversation_id, attachment).await
    }

    /// Send a voice message: a recording (Ogg Opus, or MP4 AAC from older
    /// phones) lasting `duration_ms`, answering message `reply_to` when given.
    /// How loud it was in all its `moments`, as amplitudes of 1, is seen on it.
    pub async fn send_voice(
        &self,
        conversation_id: &str,
        bytes: &[u8],
        mime: &str,
        duration_ms: u64,
        moments: &[f32],
        reply_to: Option<&str>,
    ) -> Result<Message> {
        let extension = if mime.contains("mp4") { "m4a" } else { "ogg" };
        let mut attachment = self.prepare_attachment(bytes, mime, &format!("Voice message.{extension}")).await?;
        attachment.voice = true;
        attachment.duration_ms = Some(duration_ms);
        attachment.loudness = crate::loudness::outline(moments);
        attachment.reply_to = reply_to.map(str::to_owned);
        self.send_attached(conversation_id, attachment).await
    }

    /// Send a file that came with another message.
    pub(crate) async fn send_again(&self, conversation_id: &str, file: Attachment, album: Option<Album>) -> Result<()> {
        let bytes = self.download_attachment(&file).await?;
        // With a key of its own: nobody can tell that it's the same one.
        let fresh = self.prepare_attachment(&bytes, &file.mime, &file.name).await?;
        let attachment = Attachment {
            blob_id: fresh.blob_id,
            key: fresh.key,
            sha256: fresh.sha256,
            size: fresh.size,
            album,
            // That's in the conversation it comes from.
            reply_to: None,
            ..file
        };
        self.send_attached(conversation_id, attachment).await?;
        Ok(())
    }

    pub(crate) async fn upload_attachment(&self, bytes: &[u8], mime: &str, name: &str) -> Result<Attachment> {
        let (mut attachment, ciphertext) = encrypt_file(bytes, mime, name)?;
        attachment.blob_id = self.upload_blob(ciphertext.clone()).await?;
        self.keep_file(&attachment.sha256, ciphertext).await;
        Ok(attachment)
    }

    /// Encrypt a file and keep it here, to be uploaded as its message is
    /// sent: the message shows at once, and waits if it has to.
    async fn prepare_attachment(&self, bytes: &[u8], mime: &str, name: &str) -> Result<Attachment> {
        let (mut attachment, ciphertext) = encrypt_file(bytes, mime, name)?;
        if !self.keep_file(&attachment.sha256, ciphertext.clone()).await {
            // No room for it here: upload it right away then.
            attachment.blob_id = self.upload_blob(ciphertext).await?;
        }
        Ok(attachment)
    }

    pub(crate) async fn upload_blob(&self, ciphertext: Vec<u8>) -> Result<String> {
        self.upload_blob_telling(ciphertext, |_| {}).await
    }

    /// `progress` hears how many percent have gone.
    pub(crate) async fn upload_blob_telling(
        &self,
        ciphertext: Vec<u8>,
        progress: impl Fn(u8) + Send + Sync,
    ) -> Result<String> {
        let uploaded: BlobUploaded = self.api().upload("/v1/blobs", ciphertext, progress).await?.json().await?;
        Ok(uploaded.blob_id)
    }

    async fn send_attached(&self, conversation_id: &str, attachment: Attachment) -> Result<Message> {
        self.send_body(
            conversation_id,
            Envelope::new(Body::Attachment(attachment.clone())),
            MessageBody::Attachment(attachment),
            false,
        )
        .await
    }

    /// Change the text of a message you sent.
    pub async fn edit_message(&self, conversation_id: &str, message_id: &str, text: &str) -> Result<()> {
        let conversation_id = &self.shown(conversation_id)?;
        let text = checked_text(text)?;
        if self.is_unsent(conversation_id, message_id)? {
            // It may be going right now, as it was.
            let _op = self.inner.op.lock().await;
            if self.edit_unsent(conversation_id, message_id, text)? {
                self.message_changed(conversation_id, message_id);
                return Ok(());
            }
        }
        self.check_active(conversation_id)?;
        let emojis;
        {
            let mut connection = self.db();
            let transaction = connection.transaction()?;
            let me = &self.account().user_id;
            let changed = own::for_edit(&transaction, conversation_id, message_id, text)?;
            if !crate::sync::apply_edit(&transaction, conversation_id, message_id, me, text, &changed, None)? {
                return Ok(());
            }
            emojis = changed.clone();
            let body = Body::Edit { target: message_id.to_owned(), text: text.to_owned(), emojis: changed };
            todo::say(&transaction, conversation_id, message_id, body)?;
            transaction.commit()?;
        }
        self.message_changed(conversation_id, message_id);
        self.put_ahead(&emojis).await;
        {
            let _op = self.inner.op.lock().await;
            self.do_soon(Task::Say, conversation_id).await?;
        }
        self.preview_link(conversation_id, message_id, text);
        Ok(())
    }

    /// Delete a message you sent, for everyone; one that was never sent
    /// just goes.
    pub async fn delete_message(&self, conversation_id: &str, message_id: &str) -> Result<()> {
        let conversation_id = &self.shown(conversation_id)?;
        if self.is_unsent(conversation_id, message_id)? {
            let _op = self.inner.op.lock().await;
            if self.delete_unsent(conversation_id, message_id)? {
                self.message_changed(conversation_id, message_id);
                self.emit(Event::ConversationsChanged);
                return Ok(());
            }
        }
        self.check_active(conversation_id)?;
        let file = crate::attachments::file_of(&self.db(), conversation_id, message_id)?;
        {
            let mut connection = self.db();
            let transaction = connection.transaction()?;
            let me = &self.account().user_id;
            if !crate::sync::apply_delete(&transaction, me, conversation_id, message_id, me)? {
                return Ok(());
            }
            let body = Body::Delete { target: message_id.to_owned() };
            todo::say(&transaction, conversation_id, message_id, body)?;
            transaction.commit()?;
        }
        if let Some(file) = file {
            self.forget_file(&file);
        }
        self.message_changed(conversation_id, message_id);
        let _op = self.inner.op.lock().await;
        self.do_soon(Task::Say, conversation_id).await
    }

    /// Start a call: rings the other one, or in a group tells everybody, who
    /// can come in then (see [`Self::ring`]). If people are already in a call
    /// there, joins that one instead of starting another.
    pub async fn start_call(&self, conversation_id: &str, video: bool) -> Result<CallJoin> {
        let conversation_id = &self.shown(conversation_id)?;
        if let Some(call_id) = self.call_to_join(conversation_id).await? {
            return self.join_call(conversation_id, &call_id).await;
        }
        // It may have become part of another meanwhile.
        let conversation_id = &self.shown(conversation_id)?;
        let mut raw = [0u8; 16];
        rand::thread_rng().fill_bytes(&mut raw);
        let call_id = hex::encode(raw);
        let waits = self.conversation(conversation_id)?.kind == ConversationKind::Group;
        let record = CallRecord { waits, ..Default::default() };
        let rung = self
            .send_body(
                conversation_id,
                Envelope::new(Body::Call { call_id: call_id.clone(), action: CallAction::Start { video, waits } }),
                MessageBody::Call { call_id: call_id.clone(), video, ended: false, record },
                !waits,
            )
            .await;
        // It may have become part of another just now.
        let conversation_id = &self.shown(conversation_id)?;
        let joined = match rung {
            Ok(call) => {
                let (joined, looked) = tokio::join!(self.join_call(conversation_id, &call_id), async {
                    let _op = self.inner.op.lock().await;
                    self.sync_inbox_locked().await
                });
                if let Err(error) = looked {
                    tracing::info!("couldn't look for another call: {error}");
                }
                let me = &self.account().user_id;
                let first = crate::sync::first_call(&self.db(), conversation_id, &call_id, me, call.received_at)?;
                if let Some(first) = first {
                    // Called each other at the same moment: theirs came first.
                    self.drop_call(conversation_id, &call_id)?;
                    return self.join_call(conversation_id, &first).await;
                }
                joined
            }
            Err(error) => Err(error),
        };
        match joined {
            Ok(join) => Ok(CallJoin { started: true, ..join }),
            Err(error) => {
                // Nothing to join, then; and nobody should keep ringing. (On a
                // bad connection it may have got through all the same.)
                self.update_call(conversation_id, &call_id, |call| call.end(crate::now_ms()))?;
                self.call_off(conversation_id, &call_id);
                Err(error)
            }
        }
    }

    /// The call that's on in a conversation.
    async fn call_to_join(&self, conversation_id: &str) -> Result<Option<String>> {
        let request = OngoingCallRequest { group_id: conversation_id.to_owned(), people: true };
        let ongoing: OngoingCall = match self.api().post("/v1/calls/ongoing", &request).await {
            Ok(ongoing) => ongoing,
            // Then a call has no chance either: don't ring anyone for it.
            Err(error) if error.is_temporary() => return Err(error),
            // An older server doesn't know; then just start one.
            Err(_) => return Ok(None),
        };
        for call_id in ongoing.call_ids {
            // A room lingers a while after its call. With nobody in it that
            // one's over, which may not have been heard here yet, or somebody
            // is just coming in.
            let empty = ongoing.calls.iter().any(|call| call.call_id == call_id && call.people.is_empty());
            if empty {
                let _op = self.inner.op.lock().await;
                if let Err(error) = self.sync_inbox_locked().await {
                    tracing::info!("couldn't look whether a call is over: {error}");
                }
            }
            let (ended, since) = crate::sync::state_of_call(&self.db(), conversation_id, &call_id)?;
            let begins = since.is_some_and(|since| crate::now_ms() - since < crate::sync::AT_ONCE_MS);
            if !ended && (!empty || begins) {
                return Ok(Some(call_id));
            }
        }
        Ok(None)
    }

    /// Ring somebody who isn't in a group's call yet.
    pub async fn ring(&self, conversation_id: &str, call_id: &str, user_id: &str) -> Result<()> {
        let video = self.is_video_call(conversation_id, call_id)?;
        let body = Body::Ring { call_id: call_id.to_owned(), to: vec![user_id.to_owned()], video };
        let envelope = Envelope::new(body);
        let _op = self.inner.op.lock().await;
        insist(|| self.send_envelope(conversation_id, &envelope, false)).await.map(drop)
    }

    /// Whether whoever started this call did it with video, as far as this
    /// device knows.
    fn is_video_call(&self, conversation_id: &str, call_id: &str) -> Result<bool> {
        let video: Option<bool> = self
            .db()
            .query_row(
                &format!(
                    "SELECT json_extract(body, '$.video') FROM messages
                     WHERE group_id = ?1 AND {IS_CALL} AND json_extract(body, '$.call_id') = ?2"
                ),
                params![conversation_id, call_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(video.unwrap_or_default())
    }

    /// Tell the others that a call which just started is over, without waiting
    /// for that.
    fn call_off(&self, conversation_id: &str, call_id: &str) {
        let (client, conversation_id, call_id) = (self.clone(), conversation_id.to_owned(), call_id.to_owned());
        tokio::spawn(async move {
            if let Err(error) = client.end_call(&conversation_id, &call_id, false).await {
                tracing::info!("couldn't call off the call: {error}");
            }
        });
    }

    /// Call off a call that there's another one instead of, as if it never was.
    fn drop_call(&self, conversation_id: &str, call_id: &str) -> Result<()> {
        self.db().execute(
            &format!("DELETE FROM messages WHERE group_id = ?1 AND {IS_CALL} AND json_extract(body, '$.call_id') = ?2"),
            params![conversation_id, call_id],
        )?;
        self.emit(Event::ConversationsChanged);
        self.call_off(conversation_id, call_id);
        Ok(())
    }

    /// Join a call someone started.
    pub async fn join_call(&self, conversation_id: &str, call_id: &str) -> Result<CallJoin> {
        let group_id = crate::merge::call_group(&self.db(), conversation_id, call_id)?;
        let wanted = CallTokenRequest { group_id: group_id.clone(), call_id: call_id.to_owned() };
        let token: CallToken = insist(|| self.api().post("/v1/calls/token", &wanted)).await?;
        // Written down, as your other devices would ring on without it. Not
        // worth holding up the call for.
        todo::say(&self.db(), &group_id, call_id, Body::Answered { call_id: call_id.to_owned() })?;
        let client = self.clone();
        tokio::spawn(async move {
            let _op = client.inner.op.lock().await;
            if let Err(error) = client.do_soon(Task::Say, &group_id).await {
                tracing::info!("couldn't tell your other devices about the call: {error}");
            }
        });
        let now = crate::now_ms();
        if !self.note_answered(conversation_id, call_id, now)? {
            // Someone started it while this device had no connection.
            todo::add(&self.db(), Task::Answer, conversation_id, call_id, &now.to_string())?;
            self.inner.news.notify_one();
        }
        let (key, key_index) = self.call_key(conversation_id, call_id)?;
        Ok(CallJoin {
            conversation_id: conversation_id.to_owned(),
            call_id: call_id.to_owned(),
            url: token.url,
            token: token.token,
            room: token.room,
            identity: token.identity,
            key,
            key_index,
            started: false,
        })
    }

    /// This account joined a call, on this device. `false`: it isn't known here yet.
    pub(crate) fn note_answered(&self, conversation_id: &str, call_id: &str, at: i64) -> Result<bool> {
        let me = self.account().user_id.clone();
        self.update_call(conversation_id, call_id, |call| call.answer(&me, true, at))
    }

    fn update_call(
        &self,
        conversation_id: &str,
        call_id: &str,
        change: impl FnOnce(&mut crate::sync::StoredCall),
    ) -> Result<bool> {
        let mut events = Vec::new();
        let known = crate::sync::update_call(
            &self.db(),
            &self.account().user_id,
            conversation_id,
            call_id,
            &mut events,
            change,
        )?;
        events.into_iter().for_each(|event| self.emit(event));
        Ok(known)
    }

    /// Calls whose end nobody told (the last one in lost their connection, or
    /// their battery) are over once nobody is in them: say so, rather than
    /// offering to join. Looks at the ones from `since` (ms) until `until`: a
    /// newer one may still be starting.
    #[doc(hidden)]
    pub async fn settle_calls(&self, since: i64, until: i64) -> Result<()> {
        let open: Vec<(String, String)> = self
            .db()
            .prepare(&format!(
                "SELECT group_id, json_extract(body, '$.call_id') FROM messages INDEXED BY messages_calls
                 WHERE received_at BETWEEN ?1 AND ?2 AND {IS_CALL} AND json_extract(body, '$.ended') IS NOT 1"
            ))?
            .query_map([since, until], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut asked: std::collections::HashMap<String, Option<Vec<String>>> = Default::default();
        for (conversation_id, call_id) in open {
            let group_id = crate::merge::call_group(&self.db(), &conversation_id, &call_id)?;
            if !asked.contains_key(&group_id) {
                let ongoing: Result<OngoingCall> = self
                    .api()
                    .post("/v1/calls/ongoing", &OngoingCallRequest { group_id: group_id.clone(), people: false })
                    .await;
                let answer = match ongoing {
                    Ok(ongoing) => Some(ongoing.call_ids),
                    Err(error @ Error::Network(_)) => return Err(error),
                    // Not in that conversation any more, or an older server.
                    Err(error) => {
                        tracing::info!("couldn't ask about a call: {error}");
                        None
                    }
                };
                asked.insert(group_id.clone(), answer);
            }
            if asked[&group_id].as_ref().is_some_and(|ongoing| !ongoing.contains(&call_id)) {
                self.over(&conversation_id, &call_id)?;
            }
        }
        Ok(())
    }

    /// Nobody is in a call any more, and nobody said that it's over.
    pub(crate) fn over(&self, conversation_id: &str, call_id: &str) -> Result<()> {
        self.update_call(conversation_id, call_id, |call| call.ended = true)?;
        self.emit(Event::ConversationsChanged);
        Ok(())
    }

    /// The call's media key for the conversation's current epoch. Ask again
    /// after an [`Event::EpochChanged`].
    pub fn call_key(&self, conversation_id: &str, call_id: &str) -> Result<(Vec<u8>, u8)> {
        let connection = self.db();
        let group_id = crate::merge::call_group(&connection, conversation_id, call_id)?;
        let call_id = hex::decode(call_id).map_err(|_| Error::Invalid("bad call id".into()))?;
        let provider = Provider::new(self.crypto(), &connection);
        let group = load_group(&provider, &group_id)?;
        let key = group.export_secret(provider.crypto(), "tether call", &call_id, 32).map_err(Error::crypto)?;
        Ok((key, (group.epoch().as_u64() % 16) as u8))
    }

    /// Say the call is over (or that you won't join). In a group only the last
    /// one out does, as it's over for everyone then: someone who never got in
    /// can't tell who's there.
    pub async fn end_call(&self, conversation_id: &str, call_id: &str, declined: bool) -> Result<()> {
        let action = if declined { CallAction::Decline } else { CallAction::End };
        let group_id = crate::merge::call_group(&self.db(), conversation_id, call_id)?;
        // Here it is also when the others can't be told.
        let dm = self.conversation(conversation_id).is_ok_and(|conversation| conversation.kind == ConversationKind::Dm);
        self.update_call(conversation_id, call_id, |call| {
            call.record.declined |= declined;
            if !declined || dm {
                call.end(crate::now_ms());
            }
        })?;
        // They'd go on ringing, or offer to join what's over: so it's sent once
        // there's a connection, if there's none now.
        todo::say(&self.db(), &group_id, call_id, Body::Call { call_id: call_id.to_owned(), action })?;
        let _op = self.inner.op.lock().await;
        self.do_soon(Task::Say, &group_id).await
    }

    /// Every conversation: the pinned ones, then the rest, newest activity first.
    pub fn conversations(&self) -> Result<Vec<Conversation>> {
        let ids: Vec<String> = self
            .db()
            .prepare(
                // Not a new chat that didn't get anywhere: starting it again picks it up.
                "SELECT group_id FROM conversations WHERE merged_into IS NULL AND (dm_peer IS NULL OR EXISTS
                 (SELECT 1 FROM messages WHERE messages.group_id = conversations.group_id))
                 -- Nor one that was left, with nothing (any more) to read in it.
                 AND (state != 'left' OR EXISTS (SELECT 1 FROM messages WHERE messages.group_id = conversations.group_id
                     AND json_extract(body, '$.type') != 'notice'))
                 ORDER BY pinned DESC, COALESCE((SELECT MAX(received_at) FROM messages
                     WHERE messages.group_id = conversations.group_id), last_activity) DESC",
            )?
            .query_map([], |row| row.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        let mut conversations = Vec::new();
        for id in ids {
            let conversation = self.conversation(&id)?;
            let blocked_dm = conversation.kind == ConversationKind::Dm
                && conversation.members.iter().all(|member| member.blocked)
                && !conversation.members.is_empty();
            if !blocked_dm {
                conversations.push(conversation);
            }
        }
        Ok(conversations)
    }

    /// A conversation as it is now. For one that became part of another it's that
    /// one, by its own id: whoever has the first open goes on there.
    pub fn conversation(&self, conversation_id: &str) -> Result<Conversation> {
        let connection = self.db();
        let conversation_id = crate::merge::shown_in(&connection, conversation_id)?;
        let conversation_id = conversation_id.as_str();
        type Row = (String, Option<String>, String, i64, i64, Option<String>, bool, bool, Option<i64>, bool);
        // Kept ready: the list of chats asks for each of them.
        let (kind, name, state, last_activity, unread, warning, pinned, muted, muted_until, marked): Row = connection
            .prepare_cached(
                "SELECT kind, name, state, last_activity, unread, warning, pinned,
                 muted AND (muted_until IS NULL OR muted_until > ?2), muted_until, marked AND unread = 0
                 FROM conversations WHERE group_id = ?1",
            )?
            .query_row(params![conversation_id, crate::now_ms()], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                    row.get(8)?,
                    row.get(9)?,
                ))
            })
            .optional()?
            .ok_or_else(|| Error::NotFound("That conversation".into()))?;
        let provider = Provider::new(self.crypto(), &connection);
        let users = member_ids(&provider, &connection, conversation_id);
        let mut members: Vec<Person> = users
            .iter()
            .filter(|user| **user != self.account().user_id)
            .map(|user| {
                person(&connection, user).map(|person| {
                    person.unwrap_or_else(|| Person {
                        user_id: user.clone(),
                        username: "…".into(),
                        verified: false,
                        key_changed: false,
                        contact: false,
                        blocked: false,
                    })
                })
            })
            .collect::<Result<_>>()?;
        members.sort_by(|a, b| a.username.cmp(&b.username));
        let kind: ConversationKind =
            serde_json::from_value(serde_json::Value::String(kind)).unwrap_or(ConversationKind::Pending);
        let name = name.map(|name| on_one_line(&name)).filter(|name| !name.is_empty());
        let title = match (&kind, name) {
            (ConversationKind::Group, Some(name)) => name,
            _ if members.is_empty() => "Just you".into(),
            _ => members.iter().map(|member| member.username.as_str()).collect::<Vec<_>>().join(", "),
        };
        let last_message = connection
            .prepare_cached(
                "SELECT body, sender_user_id, status = 'failed', received_at FROM messages
                 WHERE group_id = ?1 ORDER BY received_at DESC LIMIT 1",
            )?
            .query_row(params![conversation_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, bool>(2)?, row.get::<_, i64>(3)?))
            })
            .optional()?;
        // A device joining or a change of keys isn't activity anyone would see.
        let last_activity = last_message.as_ref().map_or(last_activity, |(.., received_at)| *received_at);
        let failed = last_message.as_ref().is_some_and(|(_, _, failed, _)| *failed);
        let last_message = last_message
            .and_then(|(body, sender, ..)| Some((serde_json::from_str::<MessageBody>(&body).ok()?, sender)));
        let last_unsent =
            failed && matches!(last_message, Some((MessageBody::Text { .. } | MessageBody::Attachment(_), _)));
        let last_sender = last_message.as_ref().and_then(|(body, sender)| match body {
            // These say it themselves.
            MessageBody::Notice { .. } | MessageBody::Call { .. } => None,
            _ if *sender == self.account().user_id => Some("You".to_owned()),
            _ if kind == ConversationKind::Group => {
                members.iter().find(|member| member.user_id == *sender).map(|member| member.username.clone())
            }
            _ => None,
        });
        let last_message = match last_message {
            Some((MessageBody::Attachment(Attachment { album: Some(album), .. }), sender)) => {
                let items = crate::attachments::album(&connection, conversation_id, &sender, &album)?;
                Some(crate::views::preview_of_all(&items.iter().map(|item| &item.file).collect::<Vec<_>>()))
            }
            last => last.map(|(body, sender)| body.preview_for(sender == self.account().user_id)),
        };
        let mut warning = warning;
        if members.iter().any(|member| member.key_changed) {
            warning.get_or_insert_with(|| "Someone's safety number changed. Compare it again.".into());
        }
        if state == "active" {
            warning = crate::behind::warning(&connection, conversation_id, kind)?.or(warning);
        }
        Ok(Conversation {
            id: conversation_id.to_owned(),
            kind,
            title,
            state: serde_json::from_value(serde_json::Value::String(state)).unwrap_or(ConversationState::Active),
            members,
            unread: unread as u32,
            marked_unread: marked,
            last_activity,
            last_message,
            last_sender,
            last_unsent,
            warning,
            pinned,
            muted,
            muted_until: muted_until.filter(|_| muted),
        })
    }

    /// Messages in a conversation, oldest first: `limit` of them, from before
    /// `before` (a `received_at` time) when given.
    pub fn messages(&self, conversation_id: &str, before: Option<i64>, limit: u32) -> Result<Vec<Message>> {
        let mut messages = self.stored(
            conversation_id,
            "received_at < ?2 ORDER BY received_at DESC LIMIT ?3",
            params![conversation_id, before.unwrap_or(i64::MAX), limit],
        )?;
        messages.reverse();
        Ok(messages)
    }

    /// The ones that came after `after` (a `received_at` time), oldest first:
    /// to go on from a place further back.
    pub fn messages_after(&self, conversation_id: &str, after: i64, limit: u32) -> Result<Vec<Message>> {
        self.stored(
            conversation_id,
            "received_at > ?2 ORDER BY received_at LIMIT ?3",
            params![conversation_id, after, limit],
        )
    }

    /// The conversation's messages that `which` (the rest of the query)
    /// says. Its first parameter is the conversation.
    pub(crate) fn stored(
        &self,
        conversation_id: &str,
        which: &str,
        parameters: impl rusqlite::Params,
    ) -> Result<Vec<Message>> {
        let connection = self.db();
        let mut messages: Vec<Message> = connection
            .prepare_cached(&format!(
                "SELECT id, sender_user_id, sent_at, received_at, body, status, edited_at, deleted FROM messages
                 WHERE group_id = ?1 AND {which}"
            ))?
            .query_map(parameters, |row| {
                let sender: String = row.get(1)?;
                let body: String = row.get(4)?;
                let status: String = row.get(5)?;
                let deleted: bool = row.get(7)?;
                Ok(Message {
                    id: row.get(0)?,
                    conversation_id: conversation_id.to_owned(),
                    sender_username: String::new(),
                    outgoing: sender == self.account().user_id,
                    sender_user_id: sender,
                    sent_at: row.get(2)?,
                    received_at: row.get(3)?,
                    body: if deleted {
                        MessageBody::Deleted
                    } else {
                        serde_json::from_str(&body).unwrap_or(MessageBody::Notice { text: "Unreadable message".into() })
                    },
                    status: serde_json::from_value(serde_json::Value::String(status))
                        .unwrap_or(MessageStatus::Received),
                    edited: row.get::<_, Option<i64>>(6)?.is_some(),
                    reactions: Vec::new(),
                    seen_by: 0,
                    readers: Vec::new(),
                    reply: None,
                    uploaded: None,
                })
            })?
            .collect::<std::result::Result<_, _>>()?;
        for message in &mut messages {
            message.sender_username = if message.outgoing {
                self.account().username.clone()
            } else {
                username(&connection, &message.sender_user_id)
            };
            decorate(&connection, &self.account().user_id, message)?;
            if message.status == MessageStatus::Sending {
                message.uploaded = self.uploaded(&message.id);
            }
        }
        Ok(messages)
    }

    pub fn mark_read(&self, conversation_id: &str) -> Result<()> {
        self.db()
            .execute("UPDATE conversations SET unread = 0, marked = 0 WHERE group_id = ?1", params![conversation_id])?;
        Ok(())
    }

    /// Have a conversation stand out in this device's list again, to come
    /// back to, until it's read (here or on another device).
    pub fn mark_unread(&self, conversation_id: &str) -> Result<()> {
        self.db().execute("UPDATE conversations SET marked = 1 WHERE group_id = ?1", params![conversation_id])?;
        self.emit(Event::ConversationsChanged);
        Ok(())
    }

    /// Keep a conversation at the top of this device's list, or no longer.
    pub fn set_pinned(&self, conversation_id: &str, pinned: bool) -> Result<()> {
        self.db()
            .execute("UPDATE conversations SET pinned = ?2 WHERE group_id = ?1", params![conversation_id, pinned])?;
        self.emit(Event::ConversationsChanged);
        Ok(())
    }

    /// Put the pinned conversations in this order, from the top. One that's
    /// pinned later goes under them.
    pub fn order_pinned(&self, conversation_ids: &[String]) -> Result<()> {
        for (place, id) in conversation_ids.iter().rev().enumerate() {
            // They're listed from the highest number down; new ones have a 1.
            self.db().execute(
                "UPDATE conversations SET pinned = ?2 WHERE group_id = ?1 AND pinned > 0",
                params![id, place as i64 + 2],
            )?;
        }
        self.emit(Event::ConversationsChanged);
        Ok(())
    }

    /// Whether a conversation's messages notify on this device. Muted, they
    /// do again at `until` (ms), if given.
    pub fn set_muted(&self, conversation_id: &str, muted: bool, until: Option<i64>) -> Result<()> {
        self.db().execute(
            "UPDATE conversations SET muted = ?2, muted_until = ?3 WHERE group_id = ?1",
            params![conversation_id, muted, until],
        )?;
        self.emit(Event::ConversationsChanged);
        Ok(())
    }
}

/// A group's name as apps show it. Some were pasted with line breaks in them,
/// which would push apart what's around it.
fn on_one_line(name: &str) -> String {
    let words = name.split(|c: char| c.is_whitespace() || c.is_control());
    words.filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Everyone in a conversation (user ids, this account's included): from its
/// group, or before this device has joined it, from another device's history.
pub(crate) fn member_ids(provider: &Provider, connection: &Connection, conversation_id: &str) -> Vec<String> {
    // Showing the list of conversations asks this of every one of them, and
    // loading a group reads and decodes all of its state.
    type Known = BTreeMap<String, (Vec<u8>, Vec<String>)>;
    static KNOWN: Mutex<Known> = Mutex::new(BTreeMap::new());
    let tree = group_id_from_hex(conversation_id).ok().and_then(|id| {
        let context: Option<GroupContext> = provider.storage().group_context(&id).ok().flatten();
        Some(context?.tree_hash().to_vec())
    });
    // The hash covers everyone in it: it's another one when that changes.
    if let Some((known, users)) = KNOWN.lock().get(conversation_id)
        && Some(known) == tree.as_ref()
    {
        return users.clone();
    }
    if let Ok(group) = load_group(provider, conversation_id) {
        let users: BTreeSet<String> = group_devices(&group).into_iter().map(|(user, _)| user).collect();
        let users: Vec<String> = users.into_iter().collect();
        if let Some(tree) = tree {
            KNOWN.lock().insert(conversation_id.to_owned(), (tree, users.clone()));
        }
        return users;
    }
    connection
        .query_row("SELECT members_hint FROM conversations WHERE group_id = ?1", params![conversation_id], |row| {
            row.get::<_, Option<String>>(0)
        })
        .ok()
        .flatten()
        .and_then(|hint| serde_json::from_str(&hint).ok())
        .unwrap_or_default()
}

/// Sending in a conversation from another device's history that this one
/// hasn't been added to yet.
/// Where someone's devices are in a group.
fn leaves_of(group: &MlsGroup, user_id: &str) -> Vec<LeafNodeIndex> {
    group
        .members()
        .filter(|member| {
            BasicCredential::try_from(member.credential.clone())
                .ok()
                .and_then(|credential| proto::parse_credential_identity(credential.identity()))
                .is_some_and(|(user, _)| user == user_id)
        })
        .map(|member| member.index)
        .collect()
}

fn left() -> Error {
    Error::Invalid("You're no longer in this conversation.".into())
}

fn not_joined() -> Error {
    Error::Invalid(
        "This device isn't in this conversation yet. Your other device adds it as soon as it's online.".into(),
    )
}

/// The server had no keys for any of someone's devices.
pub(crate) fn cant_be_reached(names: &str) -> Error {
    Error::Invalid(format!("{names} can't be reached right now. Try again later."))
}

/// The longest file the server takes, once it's encrypted.
pub const MAX_FILE_SIZE: usize = proto::MAX_BLOB_SIZE - 12 - 16;

impl Content {
    fn fits(&self) -> bool {
        match self {
            Self::Bytes(bytes) => bytes.len() <= MAX_FILE_SIZE,
            // One that isn't there is for `take` to say.
            Self::Copy(path) => path.metadata().map_or(true, |about| about.len() <= MAX_FILE_SIZE as u64),
        }
    }

    async fn take(self) -> std::io::Result<Vec<u8>> {
        match self {
            Self::Bytes(bytes) => Ok(bytes),
            Self::Copy(path) => {
                let bytes = tokio::fs::read(&path).await;
                let _ = tokio::fs::remove_file(&path).await;
                bytes
            }
        }
    }
}

/// What an app says a message's id is to be.
fn check_id(id: &str) -> Result<()> {
    if id.len() == 32 && id.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')) {
        Ok(())
    } else {
        Err(Error::Invalid("That's no message's id.".into()))
    }
}

/// A new message, with that id if the app has said one.
fn envelope(id: Option<&str>, body: Body) -> Envelope {
    let new = Envelope::new(body);
    Envelope { id: id.map_or(new.id, str::to_owned), ..new }
}

/// Encrypt a file, without the place a photo or video was taken at. Its
/// message can't go until it has a real `blob_id`.
fn encrypt_file(bytes: &[u8], mime: &str, name: &str) -> Result<(Attachment, Vec<u8>)> {
    if bytes.len() > MAX_FILE_SIZE {
        return Err(Error::Invalid("Files can be at most 100 MB.".into()));
    }
    let bytes = &*crate::place::without_place(bytes);
    let (ciphertext, key, sha256) = seal::encrypt_attachment(bytes)?;
    let blob_id = crate::outbox::placeholder_blob_id();
    let mut attachment = Attachment::file(blob_id, key, sha256, bytes.len() as u64, mime, name);
    if crate::attachments::has_size(&attachment) {
        (attachment.width, attachment.height) = crate::shape::size_of(bytes).unzip();
    }
    Ok((attachment, ciphertext))
}
