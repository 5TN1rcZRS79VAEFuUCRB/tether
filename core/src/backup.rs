//! History shared between this account's own devices. Every few hours a
//! device packs up its history (as for linking), encrypts it with a key
//! derived from the account's identity secret, which only the account's
//! devices have, and stores it on the server as the account's backup. The
//! others fill in whatever they're missing from it: messages from before
//! they joined a conversation, which MLS can't give them.
//!
//! Before uploading, a device first takes in the backup already there, so a
//! backup holds everything any device had; and if it has nothing to add to
//! it, it leaves it at that.
//!
//! With a recovery key, the backup may be all that's left of an account one
//! day, and hours are a lot then. So there's a second, small one: only what
//! came since the whole one. It's brought up to date soon after something was
//! said here, and when the app is left (see `save_what_came`).

use std::{
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

use aes_gcm::{
    Aes256Gcm, KeyInit,
    aead::{Aead, Payload},
};
use hkdf::Hkdf;
use rand::RngCore;
use rusqlite::params;
use sha2::Sha256;
use tether_proto::{BackupStatus, BlobUploaded, SetBackup};

use crate::{
    Client,
    error::{Error, Result},
    history::History,
    now_ms,
};

/// How often to look for a newer backup, and to save what came.
const CHECK_EVERY: Duration = Duration::from_secs(15 * 60);
/// How often this device uploads its whole history.
const UPLOAD_EVERY_MS: i64 = 6 * 3600 * 1000;
/// The small backup starts so long before the whole one was there: packing
/// that up and uploading it took a while, too.
const OVERLAP_MS: i64 = 3600 * 1000;

/// How often to save what was said here (much more in tests that ask).
fn said_every() -> Duration {
    Duration::from_secs(if std::env::var_os("TETHER_TEST_FAST_STREAM").is_some() { 1 } else { 60 })
}

const WHOLE: &str = "/v1/account/backup";
const SINCE: &str = "/v1/account/backup/since";

/// What the small backup may lack.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Unsaved {
    Nothing,
    /// Something came, or it isn't known.
    Came,
    /// Something was said here: nobody may have that but this device.
    Said,
}

impl Unsaved {
    fn of(number: u8) -> Self {
        [Self::Nothing, Self::Came, Self::Said][usize::from(number.min(2))]
    }
}

/// What something is that only this account's devices can read.
#[derive(Clone, Copy)]
pub(crate) enum Use {
    Backup,
    /// Said in a conversation, for those of them that are in it (see own.rs).
    Said,
}

/// The key for that: the same on every device of the account, and nothing
/// else can make it.
fn key(identity_secret: &[u8; 32], what: Use) -> [u8; 32] {
    let label: &[u8] = match what {
        Use::Backup => b"tether history backup v1",
        Use::Said => b"tether own devices v1",
    };
    let mut key = [0; 32];
    Hkdf::<Sha256>::new(Some(b"tether"), identity_secret)
        .expand(label, &mut key)
        .expect("32 bytes is a valid HKDF output length");
    key
}

/// Nonce, then AES-256-GCM over it, bound to the account.
pub(crate) fn encrypt(identity_secret: &[u8; 32], what: Use, user_id: &str, plaintext: &[u8]) -> Result<Vec<u8>> {
    let cipher = Aes256Gcm::new_from_slice(&key(identity_secret, what)).map_err(Error::crypto)?;
    let mut nonce = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce);
    let mut sealed = nonce.to_vec();
    sealed.extend(
        cipher.encrypt(&nonce.into(), Payload { msg: plaintext, aad: user_id.as_bytes() }).map_err(Error::crypto)?,
    );
    Ok(sealed)
}

pub(crate) fn decrypt(identity_secret: &[u8; 32], what: Use, user_id: &str, sealed: &[u8]) -> Result<Vec<u8>> {
    if sealed.len() < 12 {
        return Err(Error::Crypto("it's truncated".into()));
    }
    let (nonce, body) = sealed.split_at(12);
    let nonce: [u8; 12] = nonce.try_into().expect("split at 12");
    let cipher = Aes256Gcm::new_from_slice(&key(identity_secret, what)).map_err(Error::crypto)?;
    cipher
        .decrypt(&nonce.into(), Payload { msg: body, aad: user_id.as_bytes() })
        .map_err(|_| Error::Crypto("it can't be decrypted".into()))
}

impl Client {
    /// Something came that isn't backed up yet, or was said here.
    pub(crate) fn not_saved(&self, what: Unsaved) {
        self.inner.unsaved.fetch_max(what as u8, Ordering::SeqCst);
        if what == Unsaved::Said {
            self.inner.history.notify_one();
        }
    }

    /// What there is to save, if this account has a small backup.
    fn unsaved(&self) -> Result<Unsaved> {
        let often = self.db().query_row("SELECT backup_often FROM account WHERE id = 1", [], |row| row.get(0))?;
        Ok(if often { Unsaved::of(self.inner.unsaved.load(Ordering::SeqCst)) } else { Unsaved::Nothing })
    }

    pub(crate) fn anything_to_save(&self) -> Result<bool> {
        Ok(self.unsaved()? != Unsaved::Nothing)
    }

    /// Take in a newer backup, and upload this device's history when it's
    /// due: every 15 minutes at most, or every minute if something was said
    /// here. Returns how long that still has to wait. Never two at once.
    pub(crate) async fn share_history(&self) -> Option<Duration> {
        let said = self.unsaved().is_ok_and(|unsaved| unsaved == Unsaved::Said);
        let Ok(mut last) = self.inner.backup.try_lock() else { return said.then_some(said_every()) };
        let every = if said { said_every() } else { CHECK_EVERY };
        if let Some(wait) = last.and_then(|last| every.checked_sub(last.elapsed())) {
            return said.then_some(wait);
        }
        *last = Some(Instant::now());
        self.try_to_share().await;
        None
    }

    /// For an app that's left: it may not get to it later, and what's on this
    /// device may be gone next. So what isn't backed up yet is now.
    pub(crate) async fn save_what_came(&self) -> Result<()> {
        if self.anything_to_save()? {
            let mut last = self.inner.backup.lock().await;
            // Unless that was just done.
            if self.anything_to_save()? {
                *last = Some(Instant::now());
                self.try_to_share().await;
            }
        }
        Ok(())
    }

    async fn try_to_share(&self) {
        if let Err(error) = self.share_history_now(false).await {
            tracing::warn!("couldn't share history with this account's other devices: {error}");
        }
    }

    /// Take in a newer backup, then upload this device's history if it's due
    /// (or `upload`), or else what came since. Public for tests.
    #[doc(hidden)]
    pub async fn share_history_now(&self, upload: bool) -> Result<()> {
        let status: BackupStatus = self.api().get(WHOLE).await?;
        let often = status.enabled && status.since.is_some();
        self.db().execute("UPDATE account SET backup_often = ?1 WHERE id = 1", params![often])?;
        // What comes from now on may be too late for this time.
        let unsaved = self.inner.unsaved.swap(Unsaved::Nothing as u8, Ordering::SeqCst);
        let result = self.share_with(&status, upload, often && unsaved != Unsaved::Nothing as u8).await;
        if result.as_ref().is_err_and(Error::is_temporary) {
            self.inner.unsaved.fetch_max(unsaved, Ordering::SeqCst);
        }
        result
    }

    async fn share_with(&self, status: &BackupStatus, upload: bool, save: bool) -> Result<()> {
        self.take_in_newer(status).await?;
        let uploaded_at: i64 =
            self.db().query_row("SELECT backup_uploaded_at FROM account WHERE id = 1", [], |row| row.get(0))?;
        if upload || status.blob_id.is_none() || now_ms() - uploaded_at >= UPLOAD_EVERY_MS {
            return self.upload_whole(status, upload).await;
        }
        if save { self.upload_since(status).await } else { Ok(()) }
    }

    /// Take in what another device backed up.
    async fn take_in_newer(&self, status: &BackupStatus) -> Result<()> {
        let (whole_seen, since_seen): (Option<String>, Option<String>) =
            self.db().query_row("SELECT backup_seen, since_seen FROM account WHERE id = 1", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
        // What came since the whole one before this is in this one, too.
        let since = status.since.as_ref().filter(|since| since.at > status.backup_at);
        // The newest first.
        let both = [
            (since.and_then(|since| since.blob_id.as_ref()), since_seen, "since_seen = ?1, since_contents = ?2"),
            (status.blob_id.as_ref(), whole_seen, "backup_seen = ?1, backup_contents = ?2"),
        ];
        let mut new = Vec::new();
        for (blob_id, seen, columns) in both {
            let Some(blob_id) = blob_id.filter(|blob_id| Some(*blob_id) != seen.as_ref()) else { continue };
            match self.download_history(blob_id).await {
                Ok(history) => new.push((blob_id.clone(), columns, history)),
                // Another device has just replaced it. But one that was just
                // restored has nothing without the whole one.
                Err(Error::Server { status: 404, .. }) if seen.is_some() || columns.starts_with("since") => {
                    tracing::info!("a backup is gone from the server");
                }
                Err(error) => return Err(error),
            }
        }
        if new.is_empty() {
            return Ok(());
        }
        self.in_background(move |client| {
            let mut histories = Vec::new();
            let mut seen = Vec::new();
            for (blob_id, columns, history) in new {
                // One that can't be read is replaced by this device's own.
                seen.push((blob_id, columns, history.as_ref().map(History::contents)));
                histories.extend(history);
            }
            client.take_in(&histories)?;
            for (blob_id, columns, contents) in seen {
                client
                    .db()
                    .execute(&format!("UPDATE account SET {columns} WHERE id = 1"), params![blob_id, contents])?;
            }
            tracing::info!("took in the history another device backed up");
            Ok(())
        })
        .await
    }

    /// One of the account's backups; none if it can't be read.
    async fn download_history(&self, blob_id: &str) -> Result<Option<History>> {
        let sealed = self.api().download(&format!("/v1/blobs/{blob_id}")).await?;
        let (secret, user_id) = (self.inner.identity.to_bytes(), self.account().user_id);
        let opened =
            self.in_background(move |_| History::unpack(&decrypt(&secret, Use::Backup, &user_id, &sealed)?)).await;
        Ok(opened.inspect_err(|error| tracing::warn!("skipping a backup: {error}")).ok())
    }

    async fn upload_whole(&self, status: &BackupStatus, upload: bool) -> Result<()> {
        let (history, contents) = self.packed(None).await?;
        if !upload && self.is_there(status.blob_id.as_ref(), &contents, "backup_seen, backup_contents")? {
            self.db().execute("UPDATE account SET backup_uploaded_at = ?1 WHERE id = 1", params![now_ms()])?;
            return Ok(());
        }
        let compress = self.all_read_compressed(&history).await;
        let blob_id = self.back_up(history, compress, WHOLE).await?;
        self.db().execute(
            "UPDATE account SET backup_seen = ?1, backup_uploaded_at = ?2, backup_contents = ?3 WHERE id = 1",
            params![blob_id, now_ms(), contents],
        )?;
        Ok(())
    }

    async fn upload_since(&self, status: &BackupStatus) -> Result<()> {
        let (history, contents) = self.packed(Some(status.backup_at.unwrap_or(0) - OVERLAP_MS)).await?;
        let there = status.since.as_ref().and_then(|since| since.blob_id.as_ref());
        if self.is_there(there, &contents, "since_seen, since_contents")? {
            return Ok(());
        }
        // Whoever reads these reads compressed ones.
        let blob_id = self.back_up(history, true, SINCE).await?;
        self.db().execute(
            "UPDATE account SET since_seen = ?1, since_contents = ?2 WHERE id = 1",
            params![blob_id, contents],
        )?;
        Ok(())
    }

    /// Whether the backup that's there has all of this already.
    fn is_there(&self, blob_id: Option<&String>, contents: &[u8], columns: &str) -> Result<bool> {
        let (seen, kept): (Option<String>, Option<Vec<u8>>) =
            self.db().query_row(&format!("SELECT {columns} FROM account WHERE id = 1"), [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
        Ok(blob_id.is_some() && blob_id == seen.as_ref() && kept.as_deref() == Some(contents))
    }

    /// This device's history, and what's in it.
    async fn packed(&self, since: Option<i64>) -> Result<(History, Vec<u8>)> {
        self.in_background(move |client| {
            let history = client.export_history(since)?;
            let contents = history.contents();
            Ok((history, contents))
        })
        .await
    }

    async fn back_up(&self, history: History, compress: bool, path: &str) -> Result<String> {
        let (secret, user_id) = (self.inner.identity.to_bytes(), self.account().user_id);
        let sealed =
            self.in_background(move |_| encrypt(&secret, Use::Backup, &user_id, &history.pack(compress)?)).await?;
        let bytes = sealed.len();
        let uploaded: BlobUploaded = self.api().upload("/v1/blobs", sealed, |_| {}).await?.json().await?;
        self.api().put_empty(path, &SetBackup { blob_id: uploaded.blob_id.clone() }).await?;
        tracing::info!(bytes, path, "backed up this device's history");
        Ok(uploaded.blob_id)
    }

    /// Something changed that this account's other devices only hear of from
    /// the whole backup: don't leave it for hours. Public for tests.
    #[doc(hidden)]
    pub fn backup_soon(&self) -> Result<()> {
        self.db().execute("UPDATE account SET backup_uploaded_at = 0 WHERE id = 1", [])?;
        Ok(())
    }

    /// Tests: lose a conversation's messages, as a device that joined it
    /// late never had them.
    #[doc(hidden)]
    pub fn forget_messages(&self, conversation_id: &str) -> Result<()> {
        self.db().execute("DELETE FROM messages WHERE group_id = ?1", params![conversation_id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_account_opens_it() {
        let secret = [7u8; 32];
        let sealed = encrypt(&secret, Use::Backup, "alice", b"history").unwrap();
        assert_eq!(decrypt(&secret, Use::Backup, "alice", &sealed).unwrap(), b"history");
        assert!(decrypt(&[8u8; 32], Use::Backup, "alice", &sealed).is_err(), "another identity");
        assert!(decrypt(&secret, Use::Backup, "bob", &sealed).is_err(), "moved to another account");
        assert!(decrypt(&secret, Use::Said, "alice", &sealed).is_err(), "taken for something else");
        let mut changed = sealed.clone();
        *changed.last_mut().unwrap() ^= 1;
        assert!(decrypt(&secret, Use::Backup, "alice", &changed).is_err(), "changed on the server");
    }
}
