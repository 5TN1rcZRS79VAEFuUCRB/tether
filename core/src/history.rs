//! A device's conversation history, packed up for another device of the same
//! account: a newly linked one, or one restored from a backup.
//!
//! It carries what the person sees (conversations, messages, reactions, how
//! far people have read, pictures, who's verified or blocked), not the
//! encryption state: a new device joins each conversation afresh and the
//! history fills in what came before. Unpacking is safe to repeat and never
//! overwrites anything newer.

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use crate::{
    Client,
    error::{Error, Result},
    payload::serde_bytes_compat,
    seal,
    views::Event,
};

const VERSION: u32 = 1;

/// Bytes, written as a CBOR byte string.
#[derive(Serialize, Deserialize)]
struct Bytes(#[serde(with = "serde_bytes_compat")] Vec<u8>);

#[derive(Serialize, Deserialize)]
struct History {
    version: u32,
    exported_at: i64,
    users: Vec<UserRow>,
    conversations: Vec<ConversationRow>,
    messages: Vec<MessageRow>,
    reactions: Vec<ReactionRow>,
    read_marks: Vec<ReadMarkRow>,
    pictures: Vec<PictureRow>,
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
    map: impl FnMut(&rusqlite::Row) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    Ok(connection.prepare(sql)?.query_map([], map)?.collect::<rusqlite::Result<_>>()?)
}

/// Pack up this device's history. `members` says who's in each conversation.
pub(crate) fn export(connection: &Connection, members: &dyn Fn(&str) -> Vec<String>) -> Result<Vec<u8>> {
    let history = History {
        version: VERSION,
        exported_at: crate::now_ms(),
        users: rows(
            connection,
            "SELECT user_id, username, identity_key, verified, key_changed, contact, blocked, fetched_at FROM users",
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
                })
            },
        )?,
        conversations: rows(
            connection,
            "SELECT group_id, kind, name, state, created_at, last_activity, unread, warning, read_sent
             FROM conversations WHERE merged_into IS NULL AND dm_peer IS NULL",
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
        )?
        .into_iter()
        .map(|conversation| ConversationRow { members: members(&conversation.group_id), ..conversation })
        .collect(),
        messages: rows(
            connection,
            "SELECT id, group_id, sender_user_id, sender_device_id, sent_at, received_at, body, status, edited_at,
                    deleted
             FROM messages WHERE status NOT IN ('sending', 'failed')",
            |row| {
                Ok(MessageRow {
                    id: row.get(0)?,
                    group_id: row.get(1)?,
                    sender_user_id: row.get(2)?,
                    sender_device_id: row.get(3)?,
                    sent_at: row.get(4)?,
                    received_at: row.get(5)?,
                    body: row.get(6)?,
                    status: row.get(7)?,
                    edited_at: row.get(8)?,
                    deleted: row.get(9)?,
                })
            },
        )?,
        reactions: rows(connection, "SELECT group_id, message_id, user_id, emoji, at FROM reactions", |row| {
            Ok(ReactionRow {
                group_id: row.get(0)?,
                message_id: row.get(1)?,
                user_id: row.get(2)?,
                emoji: row.get(3)?,
                at: row.get(4)?,
            })
        })?,
        read_marks: rows(connection, "SELECT group_id, user_id, until FROM read_marks", |row| {
            Ok(ReadMarkRow { group_id: row.get(0)?, user_id: row.get(1)?, until: row.get(2)? })
        })?,
        pictures: rows(
            connection,
            "SELECT user_id, changed_at, blob_id, key, sha256, mime, image FROM pictures",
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
        )?,
    };
    let mut bytes = Vec::new();
    ciborium::into_writer(&history, &mut bytes).map_err(|error| Error::Storage(error.to_string()))?;
    Ok(bytes)
}

/// Unpack a history into this device's, keeping whatever is newer here.
pub(crate) fn import(connection: &mut Connection, bytes: &[u8]) -> Result<()> {
    let history: History =
        ciborium::from_reader(bytes).map_err(|error| Error::Invalid(format!("unreadable history: {error}")))?;
    if history.version > VERSION {
        return Err(Error::Invalid("That history is from a newer version of Tether.".into()));
    }
    let transaction = connection.transaction()?;
    for user in &history.users {
        transaction.execute(
            "INSERT OR IGNORE INTO users
                 (user_id, username, identity_key, verified, key_changed, contact, blocked, fetched_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                user.user_id,
                user.username,
                user.identity_key.0,
                user.verified,
                user.key_changed,
                user.contact,
                user.blocked,
                user.fetched_at
            ],
        )?;
        // What the other device knew about the same key: compared, a contact, blocked.
        transaction.execute(
            "UPDATE users SET verified = verified OR ?3, contact = contact OR ?4, blocked = blocked OR ?5
             WHERE user_id = ?1 AND identity_key = ?2",
            params![user.user_id, user.identity_key.0, user.verified, user.contact, user.blocked],
        )?;
    }
    for conversation in &history.conversations {
        transaction.execute(
            "INSERT INTO conversations
                 (group_id, kind, name, state, created_at, last_activity, unread, warning, read_sent, members_hint)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT (group_id) DO UPDATE SET
                 kind = CASE WHEN kind = 'pending' THEN excluded.kind ELSE kind END,
                 name = COALESCE(name, excluded.name),
                 created_at = MIN(created_at, excluded.created_at),
                 last_activity = MAX(last_activity, excluded.last_activity),
                 read_sent = MAX(read_sent, excluded.read_sent),
                 members_hint = excluded.members_hint",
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
                serde_json::to_string(&conversation.members).unwrap_or_default()
            ],
        )?;
    }
    // A conversation this device folded into another (see merge.rs): what
    // was in it shows in the one it was folded into.
    let shown = |group_id: &str| crate::merge::shown_in(&transaction, group_id);
    // What another device hasn't sent is that device's to send.
    for message in history.messages.iter().filter(|message| !["sending", "failed"].contains(&message.status.as_str())) {
        let group_id = shown(&message.group_id)?;
        if group_id != message.group_id
            && let Ok(body) = serde_json::from_str::<serde_json::Value>(&message.body)
            && body["type"] == "call"
            && let Some(call_id) = body["call_id"].as_str()
        {
            crate::merge::remember_call(&transaction, call_id, &message.group_id)?;
        }
        transaction.execute(
            "INSERT INTO messages
                 (id, group_id, sender_user_id, sender_device_id, sent_at, received_at, body, status, edited_at, deleted)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT (group_id, id) DO UPDATE SET
                 body = excluded.body, edited_at = excluded.edited_at, deleted = excluded.deleted
             -- Only an edit or deletion this device missed.
             WHERE excluded.sender_user_id = sender_user_id AND deleted = 0
                 AND (excluded.deleted = 1 OR (edited_at IS NULL AND excluded.edited_at IS NOT NULL))",
            params![
                message.id,
                group_id,
                message.sender_user_id,
                message.sender_device_id,
                message.sent_at,
                message.received_at,
                message.body,
                message.status,
                message.edited_at,
                message.deleted
            ],
        )?;
    }
    for reaction in &history.reactions {
        transaction.execute(
            "INSERT OR IGNORE INTO reactions (group_id, message_id, user_id, emoji, at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![shown(&reaction.group_id)?, reaction.message_id, reaction.user_id, reaction.emoji, reaction.at],
        )?;
    }
    transaction.execute(
        "DELETE FROM reactions WHERE EXISTS (SELECT 1 FROM messages
         WHERE messages.group_id = reactions.group_id AND messages.id = reactions.message_id AND deleted = 1)",
        [],
    )?;
    for mark in &history.read_marks {
        transaction.execute(
            "INSERT INTO read_marks (group_id, user_id, until) VALUES (?1, ?2, ?3)
             ON CONFLICT (group_id, user_id) DO UPDATE SET until = MAX(until, excluded.until)",
            params![shown(&mark.group_id)?, mark.user_id, mark.until],
        )?;
    }
    for picture in &history.pictures {
        transaction.execute(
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
    }
    transaction.commit()?;
    Ok(())
}

impl Client {
    /// Pack up this device's history, encrypt it with a fresh key and upload
    /// it: the server holds only ciphertext.
    pub(crate) async fn upload_history(&self) -> Result<HistoryRef> {
        let plaintext = self.export_history()?;
        let (ciphertext, key, sha256) = seal::encrypt_attachment(&plaintext)?;
        let uploaded: tether_proto::BlobUploaded = self.api().upload("/v1/blobs", ciphertext).await?.json().await?;
        Ok(HistoryRef { blob_id: uploaded.blob_id, key, sha256 })
    }

    /// This device's history, packed up.
    pub(crate) fn export_history(&self) -> Result<Vec<u8>> {
        let connection = self.db();
        let provider = crate::provider::Provider::new(self.crypto(), &connection);
        export(&connection, &|conversation_id| crate::groups::member_ids(&provider, &connection, conversation_id))
    }

    /// Download, decrypt and unpack a history another device uploaded.
    pub(crate) async fn import_history(&self, history: &HistoryRef) -> Result<()> {
        let ciphertext = self.api().download(&format!("/v1/blobs/{}", history.blob_id)).await?;
        let plaintext = seal::decrypt_attachment(&ciphertext, &history.key, &history.sha256)?;
        self.import_history_bytes(&plaintext)
    }

    pub(crate) fn import_history_bytes(&self, plaintext: &[u8]) -> Result<()> {
        import(&mut self.db(), plaintext)?;
        self.emit(Event::ConversationsChanged);
        Ok(())
    }
}
