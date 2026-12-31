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

use std::time::{Duration, Instant};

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

/// How often to look for a newer backup.
const CHECK_EVERY: Duration = Duration::from_secs(15 * 60);
/// How often this device uploads its own.
const UPLOAD_EVERY_MS: i64 = 6 * 3600 * 1000;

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
    /// Take in a newer backup, and upload this device's history when it's
    /// due. At most every 15 minutes unless `now`; never two at once.
    pub(crate) async fn share_history(&self, now: bool) {
        let Ok(mut last) = self.inner.backup.try_lock() else { return };
        if !now && last.is_some_and(|last| last.elapsed() < CHECK_EVERY) {
            return;
        }
        *last = Some(Instant::now());
        if let Err(error) = self.share_history_now(false).await {
            tracing::warn!("couldn't share history with this account's other devices: {error}");
        }
    }

    /// Take in a newer backup, then upload this device's history if it's due
    /// (or `upload`). Public for tests.
    #[doc(hidden)]
    pub async fn share_history_now(&self, upload: bool) -> Result<()> {
        let status: BackupStatus = self.api().get("/v1/account/backup").await?;
        let (seen, uploaded_at): (Option<String>, i64) =
            self.db().query_row("SELECT backup_seen, backup_uploaded_at FROM account WHERE id = 1", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
        let secret = self.inner.identity.to_bytes();
        let user_id = self.account().user_id.clone();
        if let Some(blob_id) = status.blob_id.as_ref().filter(|blob_id| Some(*blob_id) != seen.as_ref()) {
            let sealed = self.api().download(&format!("/v1/blobs/{blob_id}")).await?;
            let opened = {
                let user_id = user_id.clone();
                self.in_background(move |_| History::unpack(&decrypt(&secret, Use::Backup, &user_id, &sealed)?)).await
            };
            let contents = match opened {
                Ok(history) => {
                    let contents = self
                        .in_background(move |client| {
                            client.take_in(&history)?;
                            Ok(history.contents())
                        })
                        .await?;
                    tracing::info!("took in the history another device backed up");
                    Some(contents)
                }
                // Replaced by this device's own below.
                Err(error) => {
                    tracing::warn!("skipping a backup: {error}");
                    None
                }
            };
            self.db().execute(
                "UPDATE account SET backup_seen = ?1, backup_contents = ?2 WHERE id = 1",
                params![blob_id, contents],
            )?;
        }
        if !upload && status.blob_id.is_some() && now_ms() - uploaded_at < UPLOAD_EVERY_MS {
            return Ok(());
        }
        let (history, contents) = self
            .in_background(|client| {
                let history = client.export_history()?;
                let contents = history.contents();
                Ok((history, contents))
            })
            .await?;
        // Nothing the backup doesn't have already?
        let kept: Option<Vec<u8>> =
            self.db().query_row("SELECT backup_contents FROM account WHERE id = 1", [], |row| row.get(0))?;
        if !upload && status.blob_id.is_some() && kept.as_ref() == Some(&contents) {
            self.db().execute("UPDATE account SET backup_uploaded_at = ?1 WHERE id = 1", params![now_ms()])?;
            return Ok(());
        }
        let compress = self.all_read_compressed(&history).await;
        let sealed = {
            let user_id = user_id.clone();
            self.in_background(move |_| encrypt(&secret, Use::Backup, &user_id, &history.pack(compress)?)).await?
        };
        let bytes = sealed.len();
        let uploaded: BlobUploaded = self.api().upload("/v1/blobs", sealed, |_| {}).await?.json().await?;
        self.api().put_empty("/v1/account/backup", &SetBackup { blob_id: uploaded.blob_id.clone() }).await?;
        self.db().execute(
            "UPDATE account SET backup_seen = ?1, backup_uploaded_at = ?2, backup_contents = ?3 WHERE id = 1",
            params![uploaded.blob_id, now_ms(), contents],
        )?;
        tracing::info!(bytes, "backed up this device's history for the others");
        Ok(())
    }

    /// Something changed that this account's other devices only hear of from
    /// the backup: don't leave it for hours. Public for tests.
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
