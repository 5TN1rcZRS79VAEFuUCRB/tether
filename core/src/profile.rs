//! Profile pictures, and groups' pictures.
//!
//! A picture is encrypted on the device and uploaded like an attachment; the
//! server keeps that upload (it can't read it) until the picture changes. The
//! key travels on what you send (`Envelope::profile`), inside each
//! conversation's encryption, so the people you talk to, and anyone who joins
//! a conversation later, can fetch it. Each device keeps its own copy.
//!
//! A group's picture works the same way, kept under the conversation's id:
//! its key travels in the group's `Meta` (sent whenever it changes and
//! whenever members are added), and any member can change it.

use rusqlite::{Connection, OptionalExtension, params};
use tether_proto::{BlobUploaded, SetPicture};

use crate::{
    Client,
    error::{Error, Result},
    payload::{Body, Envelope, Picture, Profile},
    seal,
    todo::{self, Task},
    views::Event,
};

/// The apps send small squares; this is plenty.
pub const MAX_PICTURE_BYTES: usize = 1024 * 1024;

impl Client {
    /// Set your profile picture: a small square image (PNG or JPEG, `mime`)
    /// the app made from the one chosen. `None` removes it. Everyone you talk
    /// to gets it, without their phones being woken for it.
    pub async fn set_picture(&self, image: Option<&[u8]>, mime: &str) -> Result<()> {
        let picture = self.upload_picture(image, mime).await?;
        let blob_id = picture.as_ref().map(|picture| picture.blob_id.clone());
        self.api().put_empty("/v1/account/picture", &SetPicture { blob_id }).await?;
        let me = self.account().user_id.clone();
        let profile = Profile { changed_at: crate::now_ms(), picture };
        {
            let mut connection = self.db();
            let transaction = connection.transaction()?;
            record_profile(&transaction, &me, &profile)?;
            if let Some(bytes) = image {
                store_image(&transaction, &me, profile.changed_at, bytes)?;
            }
            let conversations: Vec<String> = transaction
                .prepare("SELECT group_id FROM conversations WHERE state = 'active'")?
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for id in conversations {
                todo::for_group(&transaction, Task::Profile, &id)?;
            }
            transaction.commit()?;
        }
        self.emit(Event::PictureChanged { id: me });

        let _op = self.inner.op.lock().await;
        if let Err(error) = self.run_tasks(&[&[Task::Profile]], None).await {
            tracing::warn!("couldn't send the new profile everywhere: {error}");
            self.inner.news.notify_one();
        }
        Ok(())
    }

    /// Set a group's picture (as `set_picture`), or remove it with `None`.
    /// Everyone in the group gets it.
    pub async fn set_group_picture(&self, conversation_id: &str, image: Option<&[u8]>, mime: &str) -> Result<()> {
        let (kind, state): (String, String) = self.db().query_row(
            "SELECT kind, state FROM conversations WHERE group_id = ?1",
            params![conversation_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if kind != "group" || state != "active" {
            return Err(Error::Invalid("Only groups you're in have pictures.".into()));
        }
        let picture = self.upload_picture(image, mime).await?;
        let blob_id = picture.as_ref().map(|picture| picture.blob_id.clone());
        self.api().put_empty(&format!("/v1/groups/{conversation_id}/picture"), &SetPicture { blob_id }).await?;
        let profile = Profile { changed_at: crate::now_ms(), picture };
        {
            let mut connection = self.db();
            let transaction = connection.transaction()?;
            record_profile(&transaction, conversation_id, &profile)?;
            if let Some(bytes) = image {
                store_image(&transaction, conversation_id, profile.changed_at, bytes)?;
            }
            todo::for_group(&transaction, Task::Meta, conversation_id)?;
            transaction.commit()?;
        }
        self.emit(Event::PictureChanged { id: conversation_id.to_owned() });
        let _op = self.inner.op.lock().await;
        self.do_soon(Task::Meta, conversation_id).await?;
        self.emit(Event::ConversationsChanged);
        Ok(())
    }

    /// Encrypt and upload a picture; `None` stays `None`.
    async fn upload_picture(&self, image: Option<&[u8]>, mime: &str) -> Result<Option<Picture>> {
        let Some(bytes) = image else { return Ok(None) };
        if bytes.is_empty() || bytes.len() > MAX_PICTURE_BYTES {
            return Err(Error::Invalid("That picture is too big.".into()));
        }
        let (ciphertext, key, sha256) = seal::encrypt_attachment(bytes)?;
        let uploaded: BlobUploaded = self.api().upload("/v1/blobs", ciphertext, |_| {}).await?.json().await?;
        Ok(Some(Picture { blob_id: uploaded.blob_id, key, sha256, mime: mime.to_owned() }))
    }

    /// Someone's profile picture (yours too), or a group's (by its
    /// conversation id), once this device has it.
    pub fn picture(&self, user_id: &str) -> Result<Option<Vec<u8>>> {
        Ok(self
            .db()
            .query_row(
                "SELECT image FROM pictures WHERE user_id = ?1 AND blob_id IS NOT NULL",
                params![user_id],
                |row| row.get::<_, Option<Vec<u8>>>(0),
            )
            .optional()?
            .flatten())
    }

    /// This account's profile, to put on what it sends; `None` until it has one.
    pub(crate) fn own_profile(&self) -> Option<Profile> {
        profile_of(&self.db(), &self.account().user_id).ok().flatten()
    }

    /// Send this account's profile to one conversation, quietly. Caller
    /// holds the op lock.
    pub(crate) async fn send_profile(&self, conversation_id: &str) -> Result<()> {
        if self.own_profile().is_none() {
            return Ok(());
        }
        self.send_envelope_with(conversation_id, &Envelope::new(Body::Profile), false, true).await.map(drop)
    }

    /// Download and decrypt the picture someone (or a group) announced.
    pub(crate) async fn fetch_picture(&self, user_id: &str) -> Result<()> {
        let Some(Profile { changed_at, picture: Some(picture) }) = profile_of(&self.db(), user_id)? else {
            return Ok(());
        };
        // It's a little longer there than the picture itself.
        let path = format!("/v1/blobs/{}", picture.blob_id);
        let ciphertext = self.api().download_at_most(&path, MAX_PICTURE_BYTES + 1024).await?;
        let image = seal::decrypt_attachment(&ciphertext, &picture.key, &picture.sha256)?;
        if image.len() > MAX_PICTURE_BYTES {
            return Err(Error::Invalid("the picture is too big".into()));
        }
        store_image(&self.db(), user_id, changed_at, &image)?;
        self.emit(Event::PictureChanged { id: user_id.to_owned() });
        Ok(())
    }
}

/// What changed when a profile arrived.
pub(crate) enum Recorded {
    /// Not newer than the one known.
    Same,
    /// A new picture, to download.
    Download,
    /// They removed their picture.
    Removed,
}

/// Note someone's profile, if it's newer than the one known. Their last
/// picture stays until the new one is here.
pub(crate) fn record_profile(connection: &Connection, user_id: &str, profile: &Profile) -> Result<Recorded> {
    let known: Option<i64> = connection
        .query_row("SELECT changed_at FROM pictures WHERE user_id = ?1", params![user_id], |row| row.get(0))
        .optional()?;
    if known.is_some_and(|known| known >= profile.changed_at) {
        return Ok(Recorded::Same);
    }
    let picture = profile.picture.as_ref();
    connection.execute(
        "INSERT INTO pictures (user_id, changed_at, blob_id, key, sha256, mime, image)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)
         ON CONFLICT (user_id) DO UPDATE SET
             changed_at = ?2, blob_id = ?3, key = ?4, sha256 = ?5, mime = ?6,
             image = CASE WHEN ?3 IS NULL THEN NULL ELSE image END",
        params![
            user_id,
            profile.changed_at,
            picture.map(|picture| &picture.blob_id),
            picture.map(|picture| &picture.key),
            picture.map(|picture| &picture.sha256),
            picture.map(|picture| &picture.mime),
        ],
    )?;
    Ok(if picture.is_some() { Recorded::Download } else { Recorded::Removed })
}

pub(crate) fn profile_of(connection: &Connection, user_id: &str) -> Result<Option<Profile>> {
    Ok(connection
        .query_row(
            "SELECT changed_at, blob_id, key, sha256, mime FROM pictures WHERE user_id = ?1",
            params![user_id],
            |row| {
                let blob_id: Option<String> = row.get(1)?;
                Ok(Profile {
                    changed_at: row.get(0)?,
                    picture: match blob_id {
                        Some(blob_id) => Some(Picture {
                            blob_id,
                            key: row.get(2)?,
                            sha256: row.get(3)?,
                            mime: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                        }),
                        None => None,
                    },
                })
            },
        )
        .optional()?)
}

/// Keep a downloaded picture, unless a newer one was announced meanwhile.
fn store_image(connection: &Connection, user_id: &str, changed_at: i64, image: &[u8]) -> Result<()> {
    connection.execute(
        "UPDATE pictures SET image = ?3 WHERE user_id = ?1 AND changed_at = ?2",
        params![user_id, changed_at, image],
    )?;
    Ok(())
}
