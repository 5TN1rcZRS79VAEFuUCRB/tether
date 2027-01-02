//! Hearing again what was said while an account had no device to hear it.
//!
//! Someone deletes Tether, or their phone breaks, and some time later they
//! restore their account with its recovery key. What they had comes back from
//! the backup. But what the others wrote meanwhile was encrypted for a device
//! that's gone, and the new one has no keys for it. So it asks for it in
//! every conversation it's let back into, and each of the others' own devices
//! says again what they said there since.
//!
//! Only to the device that asked: whoever joined a group since then isn't to
//! read what was said before. The answer is a file on the server, and what
//! opens it is sealed for that device alone. And only to someone who could
//! have read it all along: whose device the server said is gone, and from
//! when on that device was in the conversation. Nobody answers for anybody
//! else, so nobody can put words into another's mouth.

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::{
    backup::Unsaved,
    client::Client,
    error::{Error, Result},
    groups::{group_devices, load_group},
    history::HistoryRef,
    merge::shown_in,
    payload::{Body, Envelope, serde_bytes_compat},
    provider::Provider,
    seal::{self, LinkKey},
    todo::{self, Task, Todo},
    views::{Event, MessageBody},
};

/// How long after an account was restored it asks in what it's let into.
const ASK_FOR_MS: i64 = 60 * 24 * 60 * 60 * 1000;
/// It asks for what was said from a bit before the last it knows of: that may
/// have crossed with something else.
const SOONER_MS: i64 = 60 * 60 * 1000;
/// It isn't written down when a message was deleted, so that's said again of
/// those from this long before.
const DELETED_MS: i64 = 30 * 24 * 60 * 60 * 1000;
/// How many messages are said again at most, and how much: the newest.
const MESSAGES: i64 = 2000;
const BYTES: usize = 4 * 1024 * 1024;
/// How many of them are taken in at once, so that the app isn't kept waiting
/// for the database.
const CHUNK: usize = 100;
/// How often someone is answered after losing a device: the next one may be
/// gone before it's backed up what it heard.
const TIMES: i64 = 3;
/// A device lost so soon after the one before it may not have heard, or saved,
/// what that one missed.
const LOST_AGAIN_MS: i64 = 30 * 24 * 60 * 60 * 1000;
/// What's sealed with a key for answers is one.
const LABEL: &[u8] = b"tether again v1";
/// The preference that holds when the account was restored on this device.
const RESTORED: &str = "restored";

/// Something said before.
#[derive(Serialize, Deserialize)]
struct Said {
    /// The server's time of it.
    at: i64,
    #[serde(with = "serde_bytes_compat")]
    envelope: Vec<u8>,
}

/// The server says that a device is gone from someone's account: they may be
/// back on another, and ask what they missed since.
pub(crate) fn gone(
    provider: &Provider,
    connection: &Connection,
    group_id: &str,
    device: (&str, &str),
    own: (&str, &str),
) -> Result<()> {
    let there = load_group(provider, group_id)
        .is_ok_and(|group| group_devices(&group).iter().any(|(user, id)| (user.as_str(), id.as_str()) == device));
    if there {
        let since = crate::behind::in_since(connection, group_id, device, own)?;
        connection.execute(
            "INSERT OR IGNORE INTO gone (group_id, user_id, device_id, since) VALUES (?1, ?2, ?3, ?4)",
            params![group_id, device.0, device.1, since],
        )?;
    }
    Ok(())
}

/// A device was taken out of a group. Unless that's because it's gone, whoever
/// it belongs to isn't to hear what's said from now on.
pub(crate) fn taken_out(connection: &Connection, group_id: &str, user_id: &str, device_id: &str) -> Result<()> {
    let gone = connection
        .prepare_cached("SELECT 1 FROM gone WHERE group_id = ?1 AND user_id = ?2 AND device_id = ?3")?
        .exists(params![group_id, user_id, device_id])?;
    if gone { Ok(()) } else { out(connection, group_id, user_id) }
}

/// Someone is out of a group on purpose: they haven't missed what's said there
/// until they're back.
pub(crate) fn out(connection: &Connection, group_id: &str, user_id: &str) -> Result<()> {
    connection.execute("DELETE FROM gone WHERE group_id = ?1 AND user_id = ?2", params![group_id, user_id])?;
    Ok(())
}

/// Whether someone is out of a group, or was until now, only because their
/// devices are gone from their account: they may be restoring that. They never
/// left, so nobody has to read that they did, or are back.
pub(crate) fn only_gone(connection: &Connection, group_id: &str, user_id: &str) -> Result<bool> {
    Ok(connection
        .prepare_cached("SELECT 1 FROM gone WHERE group_id = ?1 AND user_id = ?2")?
        .exists(params![group_id, user_id])?)
}

/// From when on this device may have missed something in a conversation it's
/// being let into: if the account was restored on it lately.
pub(crate) fn since(connection: &Connection, group_id: &str, now: i64) -> Result<Option<i64>> {
    let asked = connection.prepare("SELECT 1 FROM asked WHERE group_id = ?1")?.exists(params![group_id])?;
    if asked || restored(connection, now)?.is_none() {
        return Ok(None);
    }
    let last: Option<i64> = connection.query_row(
        "SELECT COALESCE(
             (SELECT MAX(received_at) FROM messages WHERE group_id = ?1 AND status NOT IN ('sending', 'failed')),
             (SELECT last_activity FROM conversations WHERE group_id = ?1))",
        params![shown_in(connection, group_id)?],
        |row| row.get(0),
    )?;
    Ok(Some(last.map_or(0, |last| last - SOONER_MS)))
}

/// Someone's new device asks what was said since some time. If they may hear
/// it, that's to be done.
pub(crate) fn asked(
    connection: &Connection,
    conversation_id: &str,
    (user_id, at): (&str, i64),
    since: i64,
    key: &[u8],
) -> Result<()> {
    // If the one before it asked not long ago, it may be gone before it was
    // told, or before that was backed up.
    let (from, before): (Option<i64>, Option<i64>) = connection.query_row(
        "SELECT CASE WHEN MIN(told) < ?3 THEN MIN(since) END, MIN(CASE WHEN asked_at > ?4 THEN asked END)
         FROM gone WHERE group_id = ?1 AND user_id = ?2",
        params![conversation_id, user_id, TIMES, at - LOST_AGAIN_MS],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let Some(from) = from.filter(|_| key.len() == 32) else {
        tracing::info!(group = %conversation_id, "someone asked for what they can't have missed");
        return Ok(());
    };
    let since = before.map_or(since, |before| since.min(before)).max(from);
    connection.execute(
        "UPDATE gone SET asked = ?3, asked_at = ?4 WHERE group_id = ?1 AND user_id = ?2",
        params![conversation_id, user_id, since, at],
    )?;
    todo::add(connection, Task::SayAgain, conversation_id, &hex::encode(key), &format!("{user_id} {since}"))
}

/// Someone answered a device that asked: maybe this one, or another device of
/// this account did, so this one doesn't have to.
pub(crate) fn answered(
    connection: &Connection,
    conversation_id: &str,
    (user_id, outgoing): (&str, bool),
    to: &[u8],
    sealed: &[u8],
) -> Result<()> {
    if outgoing {
        todo::forget(connection, Task::SayAgain, conversation_id, &hex::encode(to))?;
    } else if connection.prepare("SELECT 1 FROM asked WHERE key = ?1")?.exists(params![to])? {
        let detail = format!("{} {}", hex::encode(to), hex::encode(sealed));
        todo::add(connection, Task::HearAgain, conversation_id, user_id, &detail)?;
    }
    Ok(())
}

/// When the account was restored on this device, if that was lately.
fn restored(connection: &Connection, now: i64) -> Result<Option<i64>> {
    let restored: Option<i64> = connection
        .prepare_cached("SELECT CAST(value AS INTEGER) FROM preferences WHERE name = ?1")?
        .query_row(params![RESTORED], |row| row.get(0))
        .optional()?;
    Ok(restored.filter(|restored| now - restored <= ASK_FOR_MS))
}

/// Somebody's answer may be here before the answer of whoever wrote what they
/// reacted to, and whoever said something again may take it back before this
/// device has got that far. What's about a message that isn't there yet is
/// kept until it is. Returns whether this is.
pub(crate) fn too_early(
    connection: &Connection,
    conversation_id: &str,
    sender: &str,
    at: i64,
    envelope: &Envelope,
) -> Result<bool> {
    let (Body::Edit { target, .. }
    | Body::Delete { target }
    | Body::Reaction { target, .. }
    | Body::Preview { target, .. }) = &envelope.body
    else {
        return Ok(false);
    };
    if restored(connection, at)?.is_none()
        || connection
            .prepare_cached("SELECT 1 FROM messages WHERE group_id = ?1 AND id = ?2")?
            .exists(params![conversation_id, target])?
    {
        return Ok(false);
    }
    connection.execute("DELETE FROM early WHERE at < ?1", params![at - ASK_FOR_MS])?;
    connection.execute(
        "INSERT INTO early (group_id, target, user_id, at, envelope) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![conversation_id, target, sender, at, envelope.encode()],
    )?;
    Ok(true)
}

/// What was kept about messages that are there by now: who said it, when.
fn no_longer_early(connection: &Connection, conversation_id: &str) -> Result<Vec<(String, i64, Envelope)>> {
    const THERE: &str = "group_id = ?1 AND target IN (SELECT id FROM messages WHERE group_id = ?1)";
    let kept: Vec<(String, i64, Vec<u8>)> = connection
        .prepare(&format!("SELECT user_id, at, envelope FROM early WHERE {THERE} ORDER BY at, rowid"))?
        .query_map(params![conversation_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    connection.execute(&format!("DELETE FROM early WHERE {THERE}"), params![conversation_id])?;
    kept.into_iter().map(|(user, at, envelope)| Ok((user, at, Envelope::decode(&envelope)?))).collect()
}

fn encoded(what: &impl Serialize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    ciborium::into_writer(what, &mut bytes).map_err(|error| Error::Invalid(error.to_string()))?;
    Ok(bytes)
}

fn decoded<T: for<'a> Deserialize<'a>>(bytes: &[u8]) -> Result<T> {
    ciborium::from_reader(bytes).map_err(|error| Error::Invalid(format!("unreadable answer: {error}")))
}

impl Client {
    /// The account was just restored on this device.
    pub(crate) fn note_restored(&self) -> Result<()> {
        let now = crate::now_ms() - self.api().clock_skew().unwrap_or_default() * 1000;
        self.db().execute(
            "INSERT OR REPLACE INTO preferences (name, value) VALUES (?1, ?2)",
            params![RESTORED, now.to_string()],
        )?;
        Ok(())
    }

    /// Whether one of these tasks has to wait for something else.
    pub(crate) fn too_soon(&self, todo: &Todo) -> Result<bool> {
        let connection = self.db();
        match todo.task {
            // You haven't said yet whether you want to be in it.
            Task::Missed => Ok(connection
                .prepare("SELECT 1 FROM conversations WHERE group_id = ?1 AND state = 'request'")?
                .exists(params![todo.group_id])?),
            // The device that asks hasn't been checked yet.
            Task::SayAgain => todo::is_there(&connection, Task::Verify, &todo.group_id, ""),
            _ => Ok(false),
        }
    }

    /// Ask in a conversation what was said there since this account's last
    /// device could hear it. Caller holds the op lock.
    pub(crate) async fn ask_what_was_missed(&self, todo: &Todo) -> Result<()> {
        let id = &todo.group_id;
        let (since, secret): (i64, [u8; 32]) = {
            let connection = self.db();
            let key = LinkKey::generate();
            connection.execute(
                "INSERT OR IGNORE INTO asked (group_id, since, key, secret) VALUES (?1, ?2, ?3, ?4)",
                params![id, todo.detail.parse::<i64>().unwrap_or_default(), key.public(), key.to_bytes()],
            )?;
            connection.query_row("SELECT since, secret FROM asked WHERE group_id = ?1", params![id], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?
        };
        let key = LinkKey::from_bytes(secret).public().to_vec();
        let at = self.send_envelope_with(id, &Envelope::new(Body::Missed { since, key }), false, false).await?;
        self.db().execute("UPDATE asked SET at = ?2 WHERE group_id = ?1", params![id, at])?;
        Ok(())
    }

    /// Say again to one device what this account said in a conversation since
    /// some time. Caller holds the op lock.
    pub(crate) async fn say_again(&self, todo: &Todo) -> Result<()> {
        let id = &todo.group_id;
        let to = hex::decode(&todo.about).ok().and_then(|key| <[u8; 32]>::try_from(key).ok());
        let (Some(to), Some((user_id, since))) = (to, todo.detail.split_once(' ')) else { return Ok(()) };
        // Not when someone's device isn't what their keys say.
        let warned = self
            .db()
            .prepare("SELECT 1 FROM conversations WHERE group_id = ?1 AND warning IS NOT NULL")?
            .exists(params![id])?;
        let mut all = if warned { Vec::new() } else { self.said_since(id, since.parse().unwrap_or(i64::MAX))? };
        if all.is_empty() {
            return Ok(());
        }
        for (_, envelope) in &mut all {
            for emoji in envelope.body.emojis_mut() {
                self.put_emoji(emoji).await?;
            }
        }
        all.sort_by_key(|(at, _)| *at);
        let all: Vec<Said> = all.iter().map(|(at, envelope)| Said { at: *at, envelope: envelope.encode() }).collect();
        let (ciphertext, key, sha256) = seal::encrypt_attachment(&encoded(&all)?)?;
        let blob_id = self.upload_blob(ciphertext).await?;
        let sealed = seal::seal_for_link(&to, Some(LABEL), &encoded(&HistoryRef { blob_id, key, sha256 })?)?;
        let answer = Envelope::new(Body::Again { to: to.to_vec(), sealed });
        self.send_envelope_with(id, &answer, false, true).await?;
        self.db()
            .execute("UPDATE gone SET told = told + 1 WHERE group_id = ?1 AND user_id = ?2", params![id, user_id])?;
        tracing::info!(group = %id, said = all.len(), "said again what somebody missed");
        Ok(())
    }

    /// What this account said in a conversation since some time, and did to
    /// what was said there, with the server's times.
    fn said_since(&self, id: &str, since: i64) -> Result<Vec<(i64, Envelope)>> {
        let me = &self.account().user_id;
        let connection = self.db();
        let mut all = Vec::new();
        let mut bytes = 0;
        let mut statement = connection.prepare(
            "SELECT id, sent_at, received_at, body, edited_at FROM messages
             WHERE group_id = ?1 AND sender_user_id = ?2 AND status = 'sent' AND deleted = 0
                 AND (received_at > ?3 OR edited_at > ?3)
             ORDER BY received_at DESC LIMIT ?4",
        )?;
        let mut rows = statement.query(params![id, me, since, MESSAGES])?;
        while let Some(row) = rows.next()? {
            let (target, sent_at, at): (String, i64, i64) = (row.get(0)?, row.get(1)?, row.get(2)?);
            let (body, edited_at): (String, Option<i64>) = (row.get(3)?, row.get(4)?);
            bytes += body.len();
            if bytes > BYTES {
                break;
            }
            let (body, link) = match serde_json::from_str(&body) {
                Ok(MessageBody::Text { text, reply_to, link, emojis }) => (Body::Text { text, reply_to, emojis }, link),
                Ok(MessageBody::Attachment(attachment)) => (Body::Attachment(attachment), None),
                _ => continue,
            };
            let edit = match (edited_at, &body) {
                (Some(at), Body::Text { text, emojis, .. }) => {
                    let edit = Body::Edit { target: target.clone(), text: text.clone(), emojis: emojis.clone() };
                    Some((at, Envelope::new(edit)))
                }
                _ => None,
            };
            let preview = link.map(|preview| {
                let preview = Body::Preview { target: target.clone(), preview: *preview };
                (edited_at.unwrap_or(at), Envelope::new(preview))
            });
            if at > since {
                all.push((at, Envelope { id: target, sent_at, ..Envelope::new(body) }));
            }
            // After the message itself, also if they're of the same time.
            all.extend(edit);
            all.extend(preview);
        }
        let mut statement = connection.prepare(
            "SELECT id FROM messages
             WHERE group_id = ?1 AND sender_user_id = ?2 AND deleted = 1 AND received_at > ?3",
        )?;
        for target in statement.query_map(params![id, me, since - DELETED_MS], |row| row.get(0))? {
            all.push((since, Envelope::new(Body::Delete { target: target? })));
        }
        let mut statement = connection.prepare(
            "SELECT message_id, emoji, custom, at FROM reactions WHERE group_id = ?1 AND user_id = ?2 AND at > ?3",
        )?;
        let mut rows = statement.query(params![id, me, since])?;
        while let Some(row) = rows.next()? {
            let (target, emoji, custom): (String, String, Option<String>) = (row.get(0)?, row.get(1)?, row.get(2)?);
            let custom = custom.and_then(|custom| serde_json::from_str(&custom).ok());
            let reaction = Body::Reaction { target, remove: emoji.is_empty(), emoji, custom };
            all.push((row.get(3)?, Envelope::new(reaction)));
        }
        let read: Option<i64> = connection
            .query_row("SELECT read_sent FROM conversations WHERE group_id = ?1", params![id], |row| row.get(0))
            .optional()?;
        // That alone isn't worth an answer.
        if let Some(until) = read.filter(|until| *until > since && !all.is_empty()) {
            all.push((until, Envelope::new(Body::Read { until })));
        }
        Ok(all)
    }

    /// Take in what someone said again for this device.
    pub(crate) async fn hear_again(&self, todo: &Todo) -> Result<()> {
        let (id, sender) = (&todo.group_id, &todo.about);
        let Some((key, sealed)) = todo.detail.split_once(' ') else { return Ok(()) };
        let (key, sealed) = (hex::decode(key).unwrap_or_default(), hex::decode(sealed).unwrap_or_default());
        let asked: Option<(String, i64, i64, [u8; 32])> = self
            .db()
            .query_row("SELECT group_id, since, at, secret FROM asked WHERE key = ?1", params![key], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .optional()?;
        let Some((asked_in, since, at, secret)) = asked else { return Ok(()) };
        if shown_in(&self.db(), &asked_in)? != *id {
            return Err(Error::Invalid("an answer to what was asked in another conversation".into()));
        }
        let file: HistoryRef = decoded(&LinkKey::from_bytes(secret).open(&sealed, Some(LABEL))?)?;
        let ciphertext = self.api().download_at_most(&format!("/v1/blobs/{}", file.blob_id), 2 * BYTES).await?;
        let all: Vec<Said> = decoded(&seal::decrypt_attachment(&ciphertext, &file.key, &file.sha256)?)?;
        let sender = sender.clone();
        let id = id.clone();
        self.in_background(move |client| {
            for some in all.chunks(CHUNK) {
                client.take_in_again(&id, &sender, some, (since, at))?;
            }
            Ok(())
        })
        .await?;
        // The small backup is only of what came since the whole one, going by
        // when it was said.
        self.backup_soon()?;
        self.not_saved(Unsaved::Came);
        self.emit(Event::ConversationsChanged);
        Ok(())
    }

    /// As if it came now, but from back then, and it's nothing to ring for.
    fn take_in_again(&self, id: &str, sender: &str, all: &[Said], (since, until): (i64, i64)) -> Result<()> {
        let me = &self.account().user_id;
        let mut connection = self.db();
        let transaction = connection.transaction()?;
        for said in all {
            let Ok(envelope) = Envelope::decode(&said.envelope) else { continue };
            let known = matches!(
                envelope.body,
                Body::Text { .. }
                    | Body::Attachment(_)
                    | Body::Edit { .. }
                    | Body::Delete { .. }
                    | Body::Reaction { .. }
                    | Body::Preview { .. }
                    | Body::Read { .. }
            );
            if known {
                // Nobody can say anything for a time this device was there.
                let at = said.at.clamp(since, until.max(since));
                self.apply_envelope(&transaction, id, sender, at, envelope, &mut Vec::new())?;
            }
        }
        for (user, at, envelope) in no_longer_early(&transaction, id)? {
            self.apply_envelope(&transaction, id, &user, at, envelope, &mut Vec::new())?;
        }
        // Some of it may have been read on the device before.
        let read: i64 =
            transaction
                .query_row("SELECT read_sent FROM conversations WHERE group_id = ?1", params![id], |row| row.get(0))?;
        crate::sync::apply_read(&transaction, me, id, me, read)?;
        transaction.commit()?;
        Ok(())
    }
}
