//! Messages on their way out. One that can't be sent right now stays in the
//! database as "sending" and goes by itself, in order, once the server can be
//! reached, also after a restart. Trying again is safe when only the
//! server's answer got lost: a message keeps its id, and devices that have
//! it already ignore the second copy.

use std::{collections::BTreeSet, time::Duration};

use rusqlite::{Connection, OptionalExtension, params};

use crate::{
    backup::Unsaved,
    client::Client,
    error::{Error, Result},
    payload::{Attachment, Body, Envelope},
    todo,
    views::{Event, Message, MessageBody, MessageStatus},
};

/// One that couldn't be sent for this long isn't sent out of the blue any
/// more; it says "not sent", and trying again is up to its writer.
const GIVE_UP_AFTER_MS: i64 = 24 * 60 * 60 * 1000;
/// Calls ring now or not at all: one still "sending" is from a crash.
const CALL_GIVE_UP_AFTER_MS: i64 = 10 * 60 * 1000;

/// How often to say how far an upload is.
const TELL_EVERY: Duration = Duration::from_millis(500);

/// Stands in for the server's id of a file that isn't uploaded yet.
const NOT_UPLOADED: &str = "waiting-";

pub(crate) fn placeholder_blob_id() -> String {
    format!("{NOT_UPLOADED}{}", uuid::Uuid::new_v4().simple())
}

fn needs_upload(body: &MessageBody) -> Option<&Attachment> {
    match body {
        MessageBody::Attachment(attachment) if attachment.blob_id.starts_with(NOT_UPLOADED) => Some(attachment),
        _ => None,
    }
}

/// What still waits comes after a message that was sent at `time`, in the
/// order it was in: it was written before, but gets there later.
fn stay_behind(connection: &Connection, conversation_id: &str, time: i64) -> Result<()> {
    // By the index of what's waiting: the whole chat would be read instead.
    connection.execute(
        "UPDATE messages INDEXED BY messages_waiting SET received_at = MAX(received_at, ?2 + place) FROM
             (SELECT id AS waiting, ROW_NUMBER() OVER (ORDER BY received_at, rowid) AS place
              FROM messages INDEXED BY messages_waiting WHERE group_id = ?1 AND status = 'sending')
         WHERE group_id = ?1 AND id = waiting AND status = 'sending'",
        params![conversation_id, time],
    )?;
    Ok(())
}

/// Something waiting, as it's stored.
struct Waiting {
    conversation_id: String,
    message_id: String,
    sent_at: i64,
    body: MessageBody,
    deleted: bool,
    edited: bool,
}

fn status_of(connection: &Connection, conversation_id: &str, message_id: &str) -> Result<Option<String>> {
    Ok(connection
        .query_row(
            "SELECT status FROM messages WHERE group_id = ?1 AND id = ?2",
            params![conversation_id, message_id],
            |row| row.get(0),
        )
        .optional()?)
}

/// What's waiting, oldest first.
fn waiting(connection: &Connection) -> Result<Vec<Waiting>> {
    let rows: Vec<(String, String, i64, String, bool, bool)> = connection
        .prepare_cached(
            "SELECT group_id, id, sent_at, body, deleted, edited_at IS NOT NULL FROM messages
             WHERE status = 'sending' ORDER BY sent_at, rowid",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows
        .into_iter()
        .filter_map(|(conversation_id, message_id, sent_at, body, deleted, edited)| {
            let body: MessageBody = serde_json::from_str(&body).ok()?;
            matches!(body, MessageBody::Text { .. } | MessageBody::Attachment(_) | MessageBody::Deleted)
                .then_some(Waiting { conversation_id, message_id, sent_at, body, deleted, edited })
        })
        .collect())
}

/// The one with this id, in whichever conversation it is by now: two with the
/// same person can become one while it waits (see merge.rs).
fn waiting_one(connection: &Connection, message_id: &str) -> Result<Option<Waiting>> {
    Ok(waiting(connection)?.into_iter().find(|message| message.message_id == message_id))
}

/// Nothing is being uploaded any more, once this goes.
struct Over<'a>(&'a std::sync::Mutex<Option<(String, u8)>>);

impl Drop for Over<'_> {
    fn drop(&mut self) {
        *self.0.lock().expect("uploaded lock") = None;
    }
}

impl Client {
    fn changed(&self, conversation_id: &str, message_id: &str) {
        self.emit(Event::MessageChanged {
            conversation_id: conversation_id.to_owned(),
            message_id: message_id.to_owned(),
        });
    }

    fn give_up_on_old_ones(&self) -> Result<()> {
        let now = crate::now_ms();
        let old: Vec<(String, String)> = self
            .db()
            .prepare_cached(
                "UPDATE messages SET status = 'failed' WHERE status = 'sending' AND sent_at <
                 CASE json_extract(body, '$.type') WHEN 'call' THEN ?1 ELSE ?2 END RETURNING group_id, id",
            )?
            .query_map(params![now - CALL_GIVE_UP_AFTER_MS, now - GIVE_UP_AFTER_MS], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        for (conversation_id, message_id) in &old {
            self.changed(conversation_id, message_id);
        }
        for conversation_id in old.into_iter().map(|(conversation_id, _)| conversation_id).collect::<BTreeSet<_>>() {
            self.tell_not_sent(&conversation_id);
        }
        Ok(())
    }

    /// Send everything that's waiting, uploading files first where that's
    /// still to be done. An error means some of it is waiting still.
    pub async fn send_waiting(&self) -> Result<()> {
        self.send_ready().await?;
        let files: Vec<Waiting> =
            waiting(&self.db())?.into_iter().filter(|message| needs_upload(&message.body).is_some()).collect();
        for file in files {
            match self.upload_waiting(&file.message_id).await {
                Ok(true) => self.send_ready().await?,
                Ok(false) => {}
                Err(error) if error.is_temporary() => return Err(error),
                // The others don't wait for that one.
                Err(error) => {
                    tracing::warn!("a waiting file wasn't sent: {error}");
                    self.tell_not_sent(&file.conversation_id);
                }
            }
        }
        Ok(())
    }

    /// Something that waited wasn't sent after all, which its writer may
    /// long have stopped looking at.
    fn tell_not_sent(&self, conversation_id: &str) {
        let Ok(conversation) = self.conversation(conversation_id) else { return };
        let announcement = crate::notify::of_unsent(&self.db(), conversation_id, &conversation.title);
        if let Some(announcement) = announcement {
            self.emit(Event::Announced { announcement });
        }
    }

    /// Whether something said here (or done to a message) still has to reach
    /// the others, and can now, or something that came isn't backed up yet.
    pub fn anything_to_send(&self) -> Result<bool> {
        if self.anything_to_save()? {
            return Ok(true);
        }
        let connection = self.db();
        for message in waiting(&connection)? {
            if !crate::behind::is_behind(&connection, &message.conversation_id)? {
                return Ok(true);
            }
        }
        todo::anything_to_tell(&connection)
    }

    /// Catch up and send everything that's waiting, once: for an app that's
    /// left, or was started in the background for it. Whether that was all.
    pub async fn finish_sending(&self) -> Result<bool> {
        self.sync_messages().await?;
        self.send_waiting().await?;
        self.save_what_came().await?;
        Ok(!self.anything_to_send()?)
    }

    /// Send what's waiting and needs no upload, oldest first. Stops when the
    /// server can't be reached; one it refuses is marked as not sent, and the
    /// rest go on.
    pub(crate) async fn send_ready(&self) -> Result<()> {
        self.give_up_on_old_ones()?;
        let ready = waiting(&self.db())?;
        for message in ready.iter().filter(|message| needs_upload(&message.body).is_none()) {
            // The others don't wait for that one.
            if self.is_behind(&message.conversation_id)? {
                continue;
            }
            match self.send_one(&message.message_id).await {
                // Nor if that only turned out now.
                Ok(()) | Err(Error::Behind) => {}
                Err(error) if error.is_temporary() => return Err(error),
                Err(error) => {
                    tracing::warn!("a waiting message wasn't sent: {error}");
                    self.tell_not_sent(&message.conversation_id);
                }
            }
        }
        Ok(())
    }

    /// Send a message that was just stored, after any still waiting before
    /// it. `Ok` also when it has to wait: its status says so.
    pub(crate) async fn send_stored(&self, message_id: &str) -> Result<()> {
        let result = self.try_stored(message_id).await;
        match result {
            Err(error) if error.is_temporary() => {
                tracing::info!("a message has to wait: {error}");
                self.inner.outbox.notify_one();
                Ok(())
            }
            result => result,
        }
    }

    async fn try_stored(&self, message_id: &str) -> Result<()> {
        self.upload_waiting(message_id).await?;
        let all = waiting(&self.db())?;
        let Some(this) = all.iter().find(|message| message.message_id == message_id) else { return Ok(()) };
        let before = all.iter().take_while(|message| message.message_id != message_id);
        for message in before.filter(|message| message.conversation_id == this.conversation_id) {
            // Files go when they're uploaded; nothing waits for them.
            if needs_upload(&message.body).is_some() {
                continue;
            }
            if let Err(error) = self.send_one(&message.message_id).await
                && error.is_temporary()
            {
                return Err(error);
            }
        }
        self.send_one(message_id).await
    }

    /// Send one waiting message, unless someone else just did.
    async fn send_one(&self, message_id: &str) -> Result<()> {
        // Nothing else has to wait while these are uploaded.
        let emojis = waiting_one(&self.db(), message_id)?.map(|message| message.body.emojis().to_vec());
        self.put_emojis(&emojis.unwrap_or_default()).await?;
        let _op = self.inner.op.lock().await;
        // As it is now: it may have been sent, changed or deleted meanwhile.
        let Some(message) = waiting_one(&self.db(), message_id)? else { return Ok(()) };
        let conversation_id = message.conversation_id.as_str();
        if needs_upload(&message.body).is_some() {
            return Ok(());
        }
        let text = match &message.body {
            MessageBody::Text { text, .. } => Some(text.clone()),
            _ => None,
        };
        let result = self.send_envelopes(&message).await;
        let status = match &result {
            Ok(_) => "sent",
            Err(error) if error.is_temporary() => return result.map(drop),
            Err(_) => "failed",
        };
        {
            // All at once: in between, it would come after those behind it.
            let connection = self.db();
            let transaction = connection.unchecked_transaction()?;
            transaction.execute(
                // By the server's clock, like everything received.
                "UPDATE messages SET status = ?3, received_at = COALESCE(?4, received_at) WHERE group_id = ?1 AND id = ?2",
                params![conversation_id, message_id, status, result.as_ref().ok()],
            )?;
            if let Ok(time) = &result {
                stay_behind(&transaction, conversation_id, *time)?;
            }
            transaction.commit()?;
        }
        self.changed(conversation_id, message_id);
        self.not_saved(Unsaved::Said);
        // Reactions and the like can go after it.
        if result.is_ok() && todo::anything_about(&self.db(), conversation_id, message_id)? {
            self.inner.news.notify_one();
        }
        if result.is_ok()
            && let Some(text) = text
        {
            self.preview_link(conversation_id, message_id, &text);
        }
        result.map(drop)
    }

    async fn send_envelopes(&self, message: &Waiting) -> Result<i64> {
        let id = &message.conversation_id;
        self.finish_dm(id).await?;
        self.finish_group(id).await?;
        let target = message.message_id.clone();
        // An earlier try may have got through without this device hearing of
        // it, so what was changed or deleted since is said separately too.
        if message.deleted {
            return self.send_envelope(id, &Envelope::new(Body::Delete { target }), false).await;
        }
        let body = match &message.body {
            MessageBody::Text { text, reply_to, emojis, .. } => {
                Body::Text { text: text.clone(), reply_to: reply_to.clone(), emojis: emojis.clone() }
            }
            MessageBody::Attachment(attachment) => Body::Attachment(attachment.clone()),
            _ => return Err(Error::Invalid("That can't be sent again.".into())),
        };
        let mut envelope = Envelope::new(body);
        envelope.id = target.clone();
        envelope.sent_at = message.sent_at;
        let time = self.send_envelope(id, &envelope, false).await?;
        if message.edited
            && let MessageBody::Text { text, emojis, .. } = &message.body
        {
            let body = Body::Edit { target, text: text.clone(), emojis: emojis.clone() };
            self.send_envelope(id, &Envelope::new(body), false).await?;
        }
        Ok(time)
    }

    /// Upload a waiting message's file, if that's still to be done. Returns
    /// whether the message can go now.
    async fn upload_waiting(&self, message_id: &str) -> Result<bool> {
        let find = || waiting_one(&self.db(), message_id);
        // Nothing to wait for, whatever else is uploading.
        match find()? {
            None => return Ok(false),
            Some(message) if needs_upload(&message.body).is_none() => return Ok(true),
            Some(_) => {}
        }
        // Once at a time, however many are trying.
        let _uploading = self.inner.uploading.lock().await;
        let Some(message) = find()? else { return Ok(false) };
        let Some(attachment) = needs_upload(&message.body) else { return Ok(true) };
        let uploaded = match self.kept_ciphertext(&attachment.sha256).await {
            Some(ciphertext) => {
                let deleted = async {
                    while let Ok(Some(Waiting { deleted: false, .. })) = find() {
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                };
                tokio::select! {
                    uploaded = self.upload_telling(message_id, ciphertext) => uploaded,
                    // Nobody wants it any more.
                    () = deleted => return Ok(false),
                }
            }
            None => Err(Error::Invalid("The file isn't on this device any more.".into())),
        };
        let blob_id = match uploaded {
            Ok(blob_id) => blob_id,
            Err(error) => {
                if !error.is_temporary()
                    && let Some(message) = find()?
                {
                    let conversation_id = message.conversation_id.as_str();
                    self.db().execute(
                        "UPDATE messages SET status = 'failed' WHERE group_id = ?1 AND id = ?2 AND status = 'sending'",
                        params![conversation_id, message_id],
                    )?;
                    self.changed(conversation_id, message_id);
                }
                return Err(error);
            }
        };
        let connection = self.db();
        let Some(message) = waiting_one(&connection, message_id)? else { return Ok(false) };
        // Unless it was deleted during the upload.
        let updated = connection.execute(
            "UPDATE messages SET body = json_set(body, '$.blob_id', ?3)
             WHERE group_id = ?1 AND id = ?2 AND status = 'sending' AND deleted = 0",
            params![message.conversation_id, message_id, blob_id],
        )?;
        Ok(updated > 0)
    }

    /// Upload a message's file, saying how far it is as it goes.
    async fn upload_telling(&self, message_id: &str, ciphertext: Vec<u8>) -> Result<String> {
        let told = |percent: u8| {
            *self.inner.uploaded.lock().expect("uploaded lock") = Some((message_id.to_owned(), percent));
            let message = waiting_one(&self.db(), message_id);
            if let Ok(Some(message)) = message {
                self.changed(&message.conversation_id, message_id);
            }
        };
        // A small one is there before anyone could read it.
        if ciphertext.len() < 500_000 {
            return self.upload_blob_telling(ciphertext, |_| {}).await;
        }
        let last = std::sync::Mutex::new((0, std::time::Instant::now()));
        // However it ends, also when it's deleted.
        let _over = Over(&self.inner.uploaded);
        self.upload_blob_telling(ciphertext, |percent| {
            let mut last = last.lock().expect("progress lock");
            if percent > last.0 && last.1.elapsed() >= TELL_EVERY {
                *last = (percent, std::time::Instant::now());
                // Not all of it until the server says so.
                told(percent.min(99));
            }
        })
        .await
    }

    /// How many percent of a message's file have been uploaded, if that's
    /// going on.
    pub(crate) fn uploaded(&self, message_id: &str) -> Option<u8> {
        let uploaded = self.inner.uploaded.lock().expect("uploaded lock");
        uploaded.as_ref().filter(|(id, _)| id == message_id).map(|(_, percent)| *percent)
    }

    /// Try a message that wasn't sent once more. It moves to the end.
    pub async fn resend(&self, conversation_id: &str, message_id: &str) -> Result<()> {
        let conversation_id = &self.shown(conversation_id)?;
        let body: Option<String> = self
            .db()
            .query_row(
                "SELECT body FROM messages WHERE group_id = ?1 AND id = ?2 AND status = 'failed' AND deleted = 0",
                params![conversation_id, message_id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(mut body) = body.and_then(|body| serde_json::from_str::<MessageBody>(&body).ok()) else {
            return Ok(());
        };
        match &mut body {
            MessageBody::Text { .. } => {}
            // The server may have dropped its copy by now.
            MessageBody::Attachment(attachment) => {
                if self.kept_ciphertext(&attachment.sha256).await.is_some() {
                    attachment.blob_id = placeholder_blob_id();
                }
            }
            _ => return Err(Error::Invalid("That can't be sent again.".into())),
        }
        let body = serde_json::to_string(&body).map_err(|error| Error::Invalid(error.to_string()))?;
        let time = crate::groups::time_for_new(&self.db(), conversation_id)?;
        self.db().execute(
            "UPDATE messages SET status = 'sending', sent_at = ?3, received_at = ?5, body = ?4
             WHERE group_id = ?1 AND id = ?2 AND status = 'failed'",
            params![conversation_id, message_id, crate::now_ms(), body, time],
        )?;
        self.changed(conversation_id, message_id);
        self.send_stored(message_id).await
    }

    /// Change a message that hasn't gone yet. `false` if it has. Caller holds
    /// the op lock.
    pub(crate) fn edit_unsent(&self, conversation_id: &str, message_id: &str, text: &str) -> Result<bool> {
        let connection = self.db();
        let unsent =
            matches!(status_of(&connection, conversation_id, message_id)?.as_deref(), Some("sending" | "failed"));
        if unsent {
            let me = &self.inner.account.user_id;
            let emojis = crate::own::for_edit(&connection, conversation_id, message_id, text)?;
            crate::sync::apply_edit(&connection, conversation_id, message_id, me, text, &emojis, None)?;
        }
        Ok(unsent)
    }

    /// Whether a message is still to go (or couldn't).
    pub(crate) fn is_unsent(&self, conversation_id: &str, message_id: &str) -> Result<bool> {
        let status = status_of(&self.db(), conversation_id, message_id)?;
        Ok(matches!(status.as_deref(), Some("sending" | "failed")))
    }

    /// Delete a message that hasn't gone yet. `false` if it has. Caller holds
    /// the op lock.
    pub(crate) fn delete_unsent(&self, conversation_id: &str, message_id: &str) -> Result<bool> {
        let connection = self.db();
        let status = status_of(&connection, conversation_id, message_id)?;
        let file = crate::attachments::file_of(&connection, conversation_id, message_id)?;
        match status.as_deref() {
            // The others hear it's deleted once they can, in case it did
            // get through.
            Some("sending") => {
                let me = &self.inner.account.user_id;
                crate::sync::apply_delete(&connection, me, conversation_id, message_id, me)?;
            }
            Some("failed") => {
                connection.execute(
                    "DELETE FROM messages WHERE group_id = ?1 AND id = ?2 AND status = 'failed'",
                    params![conversation_id, message_id],
                )?;
            }
            _ => return Ok(false),
        }
        if let Some(file) = file {
            self.forget_file(&file);
        }
        self.inner.outbox.notify_one();
        Ok(true)
    }

    /// Keep sending what's waiting for as long as the app is connected.
    pub(crate) async fn keep_sending(&self) {
        loop {
            let mut backoff = Duration::from_secs(1);
            while let Err(error) = self.send_waiting().await {
                if !error.is_temporary() {
                    tracing::warn!("couldn't send what's waiting: {error}");
                    break;
                }
                tokio::select! {
                    _ = tokio::time::sleep(backoff) => {}
                    _ = self.inner.outbox.notified() => {}
                }
                backoff = (backoff * 2).min(Duration::from_secs(30));
            }
            self.inner.outbox.notified().await;
        }
    }

    /// A message as it's stored now.
    pub(crate) fn stored_status(&self, message: &mut Message) -> Result<()> {
        let connection = self.db();
        message.conversation_id = crate::merge::shown_in(&connection, &message.conversation_id)?;
        let row: Option<(String, i64, String)> = connection
            .query_row(
                "SELECT status, received_at, body FROM messages WHERE group_id = ?1 AND id = ?2",
                params![message.conversation_id, message.id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        if let Some((status, received_at, body)) = row {
            message.status = serde_json::from_value(status.into()).unwrap_or(MessageStatus::Failed);
            message.received_at = received_at;
            if let Ok(body) = serde_json::from_str(&body) {
                message.body = body;
            }
        }
        Ok(())
    }
}
