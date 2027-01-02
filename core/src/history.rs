//! A device's conversation history, packed up for another device of the same
//! account: a newly linked one, or one restored from a backup.
//!
//! It carries what the person sees (conversations, messages, reactions, how
//! far people have read, pictures, who's verified or blocked), not the
//! encryption state: a new device joins each conversation afresh and the
//! history fills in what came before. Unpacking is safe to repeat and never
//! overwrites anything newer, nor brings back what was taken away here.
//!
//! It can also be only what came since some time, to go with a whole one from
//! then: a small backup that's brought up to date often (see backup.rs).
//!
//! Both go a piece at a time, so that the app isn't kept waiting for the
//! database.

use std::{
    collections::HashMap,
    io::{Read, Write},
};

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    Client,
    error::{Error, Result},
    own::{self, KnownRow, OwnRow},
    payload::serde_bytes_compat,
    seal,
    todo::{self, Task},
    views::{CallRecord, Event, MessageBody},
};

const VERSION: u32 = 1;
/// Messages read or stored at once.
const CHUNK: usize = 500;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// What came since some time also has changes to messages that are so much
/// older: it isn't written down when one was deleted.
const CHANGES_MS: i64 = 7 * DAY_MS;
/// How a compressed history starts. One that isn't never does.
const GZIP: [u8; 2] = [0x1f, 0x8b];
/// The preference that holds which of the account's devices read compressed
/// histories.
const READERS: &str = "history_readers";

/// Bytes, written as a CBOR byte string.
#[derive(Serialize, Deserialize)]
struct Bytes(#[serde(with = "serde_bytes_compat")] Vec<u8>);

#[derive(Serialize, Deserialize)]
pub(crate) struct History {
    version: u32,
    exported_at: i64,
    users: Vec<UserRow>,
    conversations: Vec<ConversationRow>,
    messages: Vec<MessageRow>,
    reactions: Vec<ReactionRow>,
    /// Those that are no more, without an emoji: so an older history from
    /// another device doesn't bring them back. Apart, as versions up to
    /// 0.2.48 would show them.
    #[serde(default)]
    taken_back: Vec<ReactionRow>,
    read_marks: Vec<ReadMarkRow>,
    pictures: Vec<PictureRow>,
    /// The account's devices (that this one knows of) that read compressed
    /// histories: those up to 0.2.48 don't.
    #[serde(default)]
    readers: Vec<String>,
    /// Emoji that people made, and which are the account's own.
    #[serde(default)]
    emojis: Vec<KnownRow>,
    #[serde(default)]
    own_emojis: Vec<OwnRow>,
    /// Who has which colour there (see hue.rs).
    #[serde(default)]
    colours: String,
}

#[derive(Serialize, Deserialize)]
struct UserRow {
    user_id: String,
    username: String,
    identity_key: Bytes,
    verified: bool,
    key_changed: bool,
    contact: bool,
    blocked: bool,
    fetched_at: i64,
    /// When they were last blocked or unblocked, and marked as verified or
    /// not: whoever did it last is right.
    #[serde(default)]
    blocked_at: i64,
    #[serde(default)]
    verified_at: i64,
}

#[derive(Serialize, Deserialize)]
struct ConversationRow {
    group_id: String,
    kind: String,
    name: Option<String>,
    state: String,
    created_at: i64,
    last_activity: i64,
    unread: i64,
    warning: Option<String>,
    read_sent: i64,
    /// Everyone in it (user ids), for showing it before this device joins.
    #[serde(default)]
    members: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct MessageRow {
    id: String,
    group_id: String,
    sender_user_id: String,
    sender_device_id: String,
    sent_at: i64,
    received_at: i64,
    body: String,
    status: String,
    edited_at: Option<i64>,
    deleted: bool,
}

#[derive(Serialize, Deserialize)]
struct ReactionRow {
    group_id: String,
    message_id: String,
    user_id: String,
    emoji: String,
    at: i64,
    /// See the column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    custom: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct ReadMarkRow {
    group_id: String,
    user_id: String,
    until: i64,
}

#[derive(Serialize, Deserialize)]
struct PictureRow {
    user_id: String,
    changed_at: i64,
    blob_id: Option<String>,
    key: Option<Bytes>,
    sha256: Option<Bytes>,
    mime: Option<String>,
    image: Option<Bytes>,
}

/// Where a packed-up history was uploaded, and how to open it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct HistoryRef {
    pub blob_id: String,
    pub key: Vec<u8>,
    pub sha256: Vec<u8>,
}

fn rows<T>(
    connection: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
    map: impl FnMut(&rusqlite::Row) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    Ok(connection.prepare(sql)?.query_map(params, map)?.collect::<rusqlite::Result<_>>()?)
}

impl History {
    pub(crate) fn pack(&self, compress: bool) -> Result<Vec<u8>> {
        let failed = |error: std::io::Error| Error::Storage(error.to_string());
        let mut bytes = Vec::new();
        ciborium::into_writer(self, &mut bytes).map_err(|error| Error::Storage(error.to_string()))?;
        // As it is, it might not be taken by the server.
        if !compress && bytes.len() + 1024 < tether_proto::MAX_BLOB_SIZE {
            return Ok(bytes);
        }
        let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        packed.write_all(&bytes).map_err(failed)?;
        packed.finish().map_err(failed)
    }

    pub(crate) fn unpack(bytes: &[u8]) -> Result<Self> {
        let unreadable = |error: String| Error::Invalid(format!("unreadable history: {error}"));
        let mut unpacked = Vec::new();
        let bytes = if bytes.starts_with(&GZIP) {
            flate2::read::GzDecoder::new(bytes)
                .read_to_end(&mut unpacked)
                .map_err(|error| unreadable(error.to_string()))?;
            &unpacked
        } else {
            bytes
        };
        let history: Self = ciborium::from_reader(bytes).map_err(|error| unreadable(error.to_string()))?;
        if history.version > VERSION {
            return Err(Error::Invalid("That history is from a newer version of Tether.".into()));
        }
        Ok(history)
    }

    /// Says whether two histories hold the same, whichever device packed
    /// them up: without what's each device's own, like what's unread there.
    pub(crate) fn contents(&self) -> Vec<u8> {
        fn digest(item: impl Serialize) -> [u8; 32] {
            Sha256::digest(serde_json::to_vec(&item).unwrap_or_default()).into()
        }
        let mut items: Vec<[u8; 32]> = Vec::with_capacity(self.messages.len());
        items.extend(self.users.iter().map(|user| {
            digest((0, &user.user_id, user.contact, user.blocked, user.blocked_at, user.verified, user.verified_at))
        }));
        items.extend(self.conversations.iter().map(|conversation| {
            let mut members: Vec<&String> = conversation.members.iter().collect();
            members.sort();
            digest((1, &conversation.group_id, &conversation.name, members))
        }));
        items.extend(
            self.messages
                .iter()
                .map(|message| digest((2, &message.group_id, &message.id, &message.body, message.deleted))),
        );
        items.extend(
            self.reactions.iter().map(|reaction| {
                digest((3, &reaction.group_id, &reaction.message_id, &reaction.user_id, &reaction.emoji))
            }),
        );
        items.extend(self.read_marks.iter().map(|mark| digest((4, &mark.group_id, &mark.user_id, mark.until))));
        items.extend(self.pictures.iter().map(|picture| digest((5, &picture.user_id, picture.changed_at))));
        items.extend(self.readers.iter().map(|device| digest((6, device))));
        items.extend(self.own_emojis.iter().map(|own| digest((7, &own.id, &own.name, own.changed_at, own.removed))));
        items.extend(self.reactions.iter().filter(|reaction| reaction.custom.is_some()).map(|reaction| {
            digest((8, &reaction.group_id, &reaction.message_id, &reaction.user_id, &reaction.custom))
        }));
        items.sort_unstable();
        Sha256::digest(items.concat()).to_vec()
    }
}

/// Which of the account's devices are known to read compressed histories.
fn readers(connection: &Connection) -> Result<Vec<String>> {
    let known: Option<String> = connection
        .query_row("SELECT value FROM preferences WHERE name = ?1", params![READERS], |row| row.get(0))
        .optional()?;
    Ok(known.and_then(|known| serde_json::from_str(&known).ok()).unwrap_or_default())
}

fn store_people(transaction: &Transaction, users: &[UserRow]) -> Result<()> {
    for user in users {
        transaction.execute(
            "INSERT OR IGNORE INTO users
                 (user_id, username, identity_key, verified, key_changed, contact, blocked, fetched_at, blocked_at,
                  verified_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                user.user_id,
                user.username,
                user.identity_key.0,
                user.verified,
                user.key_changed,
                user.contact,
                user.blocked,
                user.fetched_at,
                user.blocked_at,
                user.verified_at
            ],
        )?;
        // What the other device knew about the same key: compared, a contact,
        // blocked. Unless it was changed here since; before there were times
        // (0.2.48), only that it was ever so.
        transaction.execute(
            "UPDATE users SET
                 verified = CASE WHEN ?6 > verified_at THEN ?3 WHEN ?6 = verified_at THEN verified OR ?3
                            ELSE verified END,
                 contact = CASE WHEN ?7 > blocked_at THEN ?4 WHEN ?7 = blocked_at THEN contact OR ?4 ELSE contact END,
                 blocked = CASE WHEN ?7 > blocked_at THEN ?5 WHEN ?7 = blocked_at THEN blocked OR ?5 ELSE blocked END,
                 verified_at = MAX(verified_at, ?6), blocked_at = MAX(blocked_at, ?7)
             WHERE user_id = ?1 AND identity_key = ?2",
            params![
                user.user_id,
                user.identity_key.0,
                user.verified,
                user.contact,
                user.blocked,
                user.verified_at,
                user.blocked_at
            ],
        )?;
    }
    Ok(())
}

fn store_pictures(transaction: &Transaction, pictures: &[PictureRow]) -> Result<()> {
    for picture in pictures {
        let new = transaction.execute(
            "INSERT INTO pictures (user_id, changed_at, blob_id, key, sha256, mime, image)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (user_id) DO UPDATE SET
                 changed_at = excluded.changed_at, blob_id = excluded.blob_id, key = excluded.key,
                 sha256 = excluded.sha256, mime = excluded.mime, image = excluded.image
             WHERE excluded.changed_at > changed_at",
            params![
                picture.user_id,
                picture.changed_at,
                picture.blob_id,
                picture.key.as_ref().map(|key| &key.0),
                picture.sha256.as_ref().map(|hash| &hash.0),
                picture.mime,
                picture.image.as_ref().map(|image| &image.0)
            ],
        )?;
        if new > 0 && picture.blob_id.is_some() && picture.image.is_none() {
            todo::add(transaction, Task::Picture, "", &picture.user_id, "")?;
        }
    }
    Ok(())
}

fn store_readers(transaction: &Transaction, more: &[String]) -> Result<()> {
    let mut known = readers(transaction)?;
    known.extend(more.iter().cloned());
    known.sort();
    known.dedup();
    transaction.execute(
        "INSERT INTO preferences (name, value) VALUES (?1, ?2) ON CONFLICT (name) DO UPDATE SET value = excluded.value",
        params![READERS, serde_json::to_string(&known).unwrap_or_default()],
    )?;
    Ok(())
}

/// `newest`: nothing says better who's in them.
fn store_conversations(transaction: &Transaction, conversations: &[ConversationRow], newest: bool) -> Result<()> {
    for conversation in conversations {
        transaction.execute(
            "INSERT INTO conversations
                 (group_id, kind, name, state, created_at, last_activity, unread, warning, read_sent, members_hint)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT (group_id) DO UPDATE SET
                 kind = CASE WHEN kind = 'pending' THEN excluded.kind ELSE kind END,
                 name = COALESCE(name, excluded.name),
                 state = CASE WHEN state = 'request' AND excluded.state = 'active' THEN 'active' ELSE state END,
                 created_at = MIN(created_at, excluded.created_at),
                 last_activity = MAX(last_activity, excluded.last_activity),
                 read_sent = MAX(read_sent, excluded.read_sent),
                 members_hint = CASE WHEN ?11 OR members_hint IS NULL THEN excluded.members_hint ELSE members_hint END",
            params![
                conversation.group_id,
                conversation.kind,
                conversation.name,
                conversation.state,
                conversation.created_at,
                conversation.last_activity,
                conversation.unread,
                conversation.warning,
                conversation.read_sent,
                serde_json::to_string(&conversation.members).unwrap_or_default(),
                newest
            ],
        )?;
    }
    Ok(())
}

/// Where what was in a conversation goes.
struct Place {
    /// Itself, unless this device folded it into another (see merge.rs).
    group_id: String,
    /// When it was deleted here, with everything in it so far.
    forgotten_at: i64,
}

#[derive(Default)]
struct Places(HashMap<String, Place>);

impl Places {
    fn find(&mut self, connection: &Connection, group_id: &str) -> Result<&Place> {
        if !self.0.contains_key(group_id) {
            let shown = crate::merge::shown_in(connection, group_id)?;
            let forgotten_at = connection
                .query_row("SELECT forgotten_at FROM conversations WHERE group_id = ?1", params![shown], |row| {
                    row.get(0)
                })
                .optional()?
                .unwrap_or(0);
            self.0.insert(group_id.to_owned(), Place { group_id: shown, forgotten_at });
        }
        Ok(&self.0[group_id])
    }
}

/// A call's message with what another device knows about it too: `None` if
/// that's nothing new.
fn both_calls(here: &str, over: bool, there: CallRecord) -> Option<String> {
    let Ok(MessageBody::Call { call_id, video, ended, record }) = serde_json::from_str(here) else { return None };
    let first = |a: Option<i64>, b: Option<i64>| a.into_iter().chain(b).min();
    let both = CallRecord {
        answered_at: first(record.answered_at, there.answered_at),
        ended_at: first(record.ended_at, there.ended_at),
        joined: record.joined || there.joined,
        declined: record.declined || there.declined,
        waits: record.waits || there.waits,
        rang_at: record.rang_at.max(there.rang_at),
    };
    if (ended || over, both) == (ended, record) {
        return None;
    }
    serde_json::to_string(&MessageBody::Call { call_id, video, ended: ended || over, record: both }).ok()
}

fn store_messages(transaction: &Transaction, messages: &[MessageRow]) -> Result<()> {
    let mut places = Places::default();
    let mut insert = transaction.prepare_cached(
        "INSERT INTO messages
             (id, group_id, sender_user_id, sender_device_id, sent_at, received_at, body, status, edited_at, deleted)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
         ON CONFLICT (group_id, id) DO UPDATE SET
             body = excluded.body, edited_at = excluded.edited_at, deleted = excluded.deleted
         -- Only an edit or deletion this device missed.
         WHERE excluded.sender_user_id = sender_user_id AND deleted = 0
             AND (excluded.deleted = 1 OR excluded.edited_at > COALESCE(edited_at, 0))",
    )?;
    let mut here = transaction.prepare_cached(
        "SELECT body FROM messages WHERE group_id = ?1 AND id = ?2 AND sender_user_id = ?3 AND deleted = 0",
    )?;
    for message in messages {
        // What another device hasn't sent is that device's to send.
        if ["sending", "failed"].contains(&message.status.as_str()) {
            continue;
        }
        let place = places.find(transaction, &message.group_id)?;
        if message.received_at <= place.forgotten_at {
            continue;
        }
        if message.body.contains("\"call\"")
            && let Ok(MessageBody::Call { call_id, ended, record, .. }) = serde_json::from_str(&message.body)
        {
            if place.group_id != message.group_id {
                crate::merge::remember_call(transaction, &call_id, &message.group_id)?;
            }
            // What became of it, which this device may have missed.
            let here: Option<String> = here
                .query_row(params![place.group_id, message.id, message.sender_user_id], |row| row.get(0))
                .optional()?;
            if let Some(here) = here
                && let Some(both) = both_calls(&here, ended, record)
            {
                transaction.execute(
                    "UPDATE messages SET body = ?3 WHERE group_id = ?1 AND id = ?2",
                    params![place.group_id, message.id, both],
                )?;
            }
        }
        insert.execute(params![
            message.id,
            place.group_id,
            message.sender_user_id,
            message.sender_device_id,
            message.sent_at,
            message.received_at,
            message.body,
            message.status,
            message.edited_at,
            message.deleted
        ])?;
    }
    Ok(())
}

fn store_reactions(transaction: &Transaction, reactions: &[ReactionRow]) -> Result<()> {
    let mut places = Places::default();
    // Only to messages that are here to react to. One that was taken back
    // here is still there, empty, and stays that way unless they reacted
    // again later.
    let mut insert = transaction.prepare_cached(
        "INSERT INTO reactions (group_id, message_id, user_id, emoji, at, custom)
         SELECT ?1, ?2, ?3, ?4, ?5, ?6 WHERE EXISTS
             (SELECT 1 FROM messages WHERE group_id = ?1 AND id = ?2 AND deleted = 0)
         ON CONFLICT (group_id, message_id, user_id) DO UPDATE SET
             emoji = excluded.emoji, at = excluded.at, custom = excluded.custom
         WHERE excluded.at > at",
    )?;
    for reaction in reactions {
        let place = places.find(transaction, &reaction.group_id)?;
        insert.execute(params![
            place.group_id,
            reaction.message_id,
            reaction.user_id,
            reaction.emoji,
            reaction.at,
            reaction.custom
        ])?;
    }
    Ok(())
}

fn store_read_marks(transaction: &Transaction, history: &History, me: &str) -> Result<()> {
    let mut places = Places::default();
    // What was read on the other device, this one may not have heard of.
    for conversation in &history.conversations {
        let place = &places.find(transaction, &conversation.group_id)?.group_id;
        transaction.execute(
            &format!(
                "UPDATE conversations SET
                     read_sent = MAX(read_sent, ?2),
                     unread = MIN(unread, (SELECT COUNT(*) FROM messages WHERE messages.group_id = conversations.group_id
                         AND received_at > MAX(read_sent, ?2) AND {}))
                 WHERE group_id = ?1 AND ?2 > 0",
                crate::sync::to_read("messages", "?3")
            ),
            params![place, conversation.read_sent, me],
        )?;
    }
    for mark in &history.read_marks {
        transaction.execute(
            "INSERT INTO read_marks (group_id, user_id, until) VALUES (?1, ?2, ?3)
             ON CONFLICT (group_id, user_id) DO UPDATE SET until = MAX(until, excluded.until)",
            params![places.find(transaction, &mark.group_id)?.group_id, mark.user_id, mark.until],
        )?;
    }
    Ok(())
}

impl Client {
    /// Pack up this device's history, encrypt it with a fresh key and upload
    /// it: the server holds only ciphertext.
    pub(crate) async fn upload_history(&self) -> Result<HistoryRef> {
        // The new device may be one that doesn't read compressed ones.
        let plaintext = self.in_background(|client| client.export_history(None)?.pack(false)).await?;
        let (ciphertext, key, sha256) = seal::encrypt_attachment(&plaintext)?;
        let uploaded: tether_proto::BlobUploaded =
            self.api().upload("/v1/blobs", ciphertext, |_| {}).await?.json().await?;
        Ok(HistoryRef { blob_id: uploaded.blob_id, key, sha256 })
    }

    /// Download, decrypt and unpack a history another device uploaded.
    pub(crate) async fn import_history(&self, history: &HistoryRef) -> Result<()> {
        let ciphertext = self.api().download(&format!("/v1/blobs/{}", history.blob_id)).await?;
        let plaintext = seal::decrypt_attachment(&ciphertext, &history.key, &history.sha256)?;
        self.in_background(move |client| client.take_in(&[History::unpack(&plaintext)?])).await
    }

    /// Something that takes a while, away from what answers the server.
    pub(crate) async fn in_background<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Client) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let client = self.clone();
        tokio::task::spawn_blocking(move || work(&client))
            .await
            .map_err(|error| Error::Storage(format!("a task failed: {error}")))?
    }

    /// Whether every device this account has now reads compressed histories.
    pub(crate) async fn all_read_compressed(&self, history: &History) -> bool {
        let path = format!("/v1/users/{}", self.account().user_id);
        let me = self.api().get::<tether_proto::UserInfo>(&path).await;
        me.is_ok_and(|me| me.devices.iter().all(|device| history.readers.contains(&device.device_id)))
    }

    /// This device's history: all of it, or (with everybody it's about) only
    /// what came or changed after `since`.
    pub(crate) fn export_history(&self, since: Option<i64>) -> Result<History> {
        let users = rows(
            &self.db(),
            "SELECT user_id, username, identity_key, verified, key_changed, contact, blocked, fetched_at, blocked_at,
                    verified_at FROM users",
            [],
            |row| {
                Ok(UserRow {
                    user_id: row.get(0)?,
                    username: row.get(1)?,
                    identity_key: Bytes(row.get(2)?),
                    verified: row.get(3)?,
                    key_changed: row.get(4)?,
                    contact: row.get(5)?,
                    blocked: row.get(6)?,
                    fetched_at: row.get(7)?,
                    blocked_at: row.get(8)?,
                    verified_at: row.get(9)?,
                })
            },
        )?;
        let mut conversations = rows(
            &self.db(),
            "SELECT group_id, kind, name, state, created_at, last_activity, unread, warning, read_sent
             FROM conversations WHERE merged_into IS NULL AND dm_peer IS NULL
                 AND (?1 IS NULL OR MAX(created_at, last_activity, read_sent) > ?1)",
            [since],
            |row| {
                Ok(ConversationRow {
                    group_id: row.get(0)?,
                    kind: row.get(1)?,
                    name: row.get(2)?,
                    state: row.get(3)?,
                    created_at: row.get(4)?,
                    last_activity: row.get(5)?,
                    unread: row.get(6)?,
                    warning: row.get(7)?,
                    read_sent: row.get(8)?,
                    members: Vec::new(),
                })
            },
        )?;
        for conversation in &mut conversations {
            let connection = self.db();
            let provider = crate::provider::Provider::new(self.crypto(), &connection);
            conversation.members = crate::groups::member_ids(&provider, &connection, &conversation.group_id);
        }
        let mut messages = Vec::new();
        let (which, order) = match since {
            None => ("rowid > ?2 AND ?4 IS NULL", "rowid"),
            Some(_) => (
                "(received_at, rowid) > (?1, ?2) AND (received_at > ?4 OR edited_at > ?4 OR deleted = 1)",
                "received_at, rowid",
            ),
        };
        let mut last = Some((since.unwrap_or(0) - CHANGES_MS, 0));
        while let Some((time, number)) = last.take() {
            let connection = self.db();
            let mut statement = connection.prepare_cached(&format!(
                "SELECT id, group_id, sender_user_id, sender_device_id, sent_at, received_at, body, status, edited_at,
                        deleted, rowid
                 FROM messages WHERE {which} ORDER BY {order} LIMIT ?3"
            ))?;
            let mut found = statement.query(params![time, number, CHUNK as i64, since])?;
            while let Some(row) = found.next()? {
                last = Some((row.get::<_, i64>(5)?, row.get::<_, i64>(10)?));
                let status: String = row.get(7)?;
                if ["sending", "failed"].contains(&status.as_str()) {
                    continue;
                }
                messages.push(MessageRow {
                    id: row.get(0)?,
                    group_id: row.get(1)?,
                    sender_user_id: row.get(2)?,
                    sender_device_id: row.get(3)?,
                    sent_at: row.get(4)?,
                    received_at: row.get(5)?,
                    body: row.get(6)?,
                    status,
                    edited_at: row.get(8)?,
                    deleted: row.get(9)?,
                });
            }
        }
        let (reactions, taken_back) = rows(
            &self.db(),
            "SELECT group_id, message_id, user_id, emoji, at, custom FROM reactions WHERE ?1 IS NULL OR at > ?1",
            [since],
            |row| {
                Ok(ReactionRow {
                    group_id: row.get(0)?,
                    message_id: row.get(1)?,
                    user_id: row.get(2)?,
                    emoji: row.get(3)?,
                    at: row.get(4)?,
                    custom: row.get(5)?,
                })
            },
        )?
        .into_iter()
        .partition(|reaction| !reaction.emoji.is_empty());
        let read_marks = rows(
            &self.db(),
            "SELECT group_id, user_id, until FROM read_marks WHERE ?1 IS NULL OR until > ?1",
            [since],
            |row| Ok(ReadMarkRow { group_id: row.get(0)?, user_id: row.get(1)?, until: row.get(2)? }),
        )?;
        // Someone's last picture, while their new one is on its way, isn't it.
        // And what came since leaves it to the server.
        let pictures = rows(
            &self.db(),
            "SELECT user_id, changed_at, blob_id, key, sha256, mime,
                    CASE WHEN ?1 IS NOT NULL
                              OR EXISTS (SELECT 1 FROM todo WHERE task = 'picture' AND about = pictures.user_id)
                         THEN NULL ELSE image END
             FROM pictures WHERE ?1 IS NULL OR changed_at > ?1",
            [since.map(|since| since - DAY_MS)],
            |row| {
                Ok(PictureRow {
                    user_id: row.get(0)?,
                    changed_at: row.get(1)?,
                    blob_id: row.get(2)?,
                    key: row.get::<_, Option<Vec<u8>>>(3)?.map(Bytes),
                    sha256: row.get::<_, Option<Vec<u8>>>(4)?.map(Bytes),
                    mime: row.get(5)?,
                    image: row.get::<_, Option<Vec<u8>>>(6)?.map(Bytes),
                })
            },
        )?;
        let mut readers = readers(&self.db())?;
        readers.push(self.account().device_id.clone());
        readers.sort();
        readers.dedup();
        let (emojis, own_emojis) = own::pack(&self.db(), since)?;
        Ok(History {
            version: VERSION,
            exported_at: crate::now_ms(),
            users,
            conversations,
            messages,
            reactions,
            taken_back,
            read_marks,
            pictures,
            readers,
            emojis,
            own_emojis,
            colours: self.colours_given()?,
        })
    }

    /// Add histories to this device's, keeping whatever is newer here: the
    /// newest first, as one may be about what only another one has.
    pub(crate) fn take_in(&self, histories: &[History]) -> Result<()> {
        let store = |work: &dyn Fn(&Transaction) -> Result<()>| -> Result<()> {
            let mut connection = self.db();
            // Not one that starts by reading: on iPhones the notification
            // extension can be writing at the same moment.
            let transaction = connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            work(&transaction)?;
            transaction.commit()?;
            Ok(())
        };
        store(&|transaction| {
            for (at, history) in histories.iter().enumerate() {
                store_people(transaction, &history.users)?;
                store_readers(transaction, &history.readers)?;
                store_conversations(transaction, &history.conversations, at == 0)?;
            }
            Ok(())
        })?;
        for messages in histories.iter().flat_map(|history| history.messages.chunks(CHUNK)) {
            store(&|transaction| store_messages(transaction, messages))?;
        }
        for history in histories {
            for reactions in history.reactions.chunks(CHUNK).chain(history.taken_back.chunks(CHUNK)) {
                store(&|transaction| store_reactions(transaction, reactions))?;
            }
        }
        let own_changed = std::cell::Cell::new(false);
        store(&|transaction| {
            for history in histories {
                store_read_marks(transaction, history, &self.account().user_id)?;
            }
            // Messages found to be deleted only now.
            transaction.execute(
                "DELETE FROM reactions WHERE EXISTS (SELECT 1 FROM messages
                 WHERE messages.group_id = reactions.group_id AND messages.id = reactions.message_id AND deleted = 1)",
                [],
            )?;
            // The oldest first: it's the one that has what they look like.
            for history in histories.iter().rev() {
                store_pictures(transaction, &history.pictures)?;
                own_changed.set(own::unpack(transaction, &history.emojis, &history.own_emojis)? || own_changed.get());
            }
            Ok(())
        })?;
        if own_changed.get() {
            self.emit(Event::OwnEmojisChanged);
        }
        for history in histories {
            self.take_colours(&history.colours)?;
        }
        self.emit(Event::ConversationsChanged);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history(messages: usize) -> History {
        History {
            version: VERSION,
            exported_at: 1,
            users: Vec::new(),
            conversations: Vec::new(),
            messages: (0..messages)
                .map(|number| MessageRow {
                    id: number.to_string(),
                    group_id: "group".into(),
                    sender_user_id: "alice".into(),
                    sender_device_id: "laptop".into(),
                    sent_at: 1,
                    received_at: 2,
                    body: format!("message {number}"),
                    status: "received".into(),
                    edited_at: None,
                    deleted: false,
                })
                .collect(),
            reactions: Vec::new(),
            taken_back: Vec::new(),
            read_marks: Vec::new(),
            pictures: Vec::new(),
            readers: vec!["laptop".into()],
            emojis: Vec::new(),
            own_emojis: Vec::new(),
            colours: String::new(),
        }
    }

    #[test]
    fn a_compressed_history_reads_the_same() {
        let history = history(200);
        let (plain, compressed) = (history.pack(false).unwrap(), history.pack(true).unwrap());
        assert!(compressed.len() * 4 < plain.len(), "{} of {}", compressed.len(), plain.len());
        for bytes in [&plain, &compressed] {
            let read = History::unpack(bytes).unwrap();
            assert_eq!(read.messages.len(), 200);
            assert_eq!(read.contents(), history.contents());
        }
        assert!(History::unpack(&compressed[..compressed.len() / 2]).is_err());
        assert!(History::unpack(b"").is_err());
    }

    #[test]
    fn contents_say_whether_theres_something_new() {
        let first = history(3);
        let mut same = history(3);
        same.messages.reverse();
        same.messages[0].status = "sent".into();
        same.exported_at = 2;
        assert_eq!(first.contents(), same.contents());
        assert_ne!(first.contents(), history(4).contents());
        same.messages[1].body = "edited".into();
        assert_ne!(first.contents(), same.contents());
    }
}
