//! Files in conversations. Each device keeps the ones it has sent or
//! opened, so they show at once and outlast the server's copy. They're kept
//! exactly as they are on the server, encrypted; the keys are only in the
//! messages, in the encrypted database.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::SystemTime,
};

use rusqlite::{Connection, OptionalExtension, params};

use crate::{
    client::Client,
    error::Result,
    payload::{Album, Attachment},
    seal,
    views::{ConversationState, Event, MessageBody},
};

/// What a device keeps at most; the files not used for longest go first.
const KEEP: u64 = 1_000_000_000;

/// Fetched ahead when a conversation opens: how far back, how big a file,
/// and how much altogether.
const AHEAD_MESSAGES: u32 = 300;
const AHEAD_FILE: u64 = 20_000_000;
const AHEAD_TOTAL: u64 = 100_000_000;

pub(crate) struct Kept {
    folder: PathBuf,
    /// Files being fetched, so that two wanting the same one fetch it once.
    fetching: Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>,
}

impl Kept {
    pub fn new(data_dir: &Path) -> Self {
        Self { folder: data_dir.join("attachments"), fetching: Mutex::default() }
    }

    /// Named by what's in it. The id would do too, but the sender picks that.
    fn path(&self, sha256: &[u8]) -> PathBuf {
        self.folder.join(hex::encode(sha256))
    }
}

fn save(path: &Path, ciphertext: &[u8], keep: u64) -> std::io::Result<()> {
    let Some(folder) = path.parent() else { return Ok(()) };
    fs::create_dir_all(folder)?;
    // Whole or not at all, even if the app stops halfway.
    let unfinished = folder.join(format!("{}.new", uuid::Uuid::new_v4().simple()));
    let saved = fs::write(&unfinished, ciphertext).and_then(|()| fs::rename(&unfinished, path));
    if saved.is_err() {
        let _ = fs::remove_file(&unfinished);
    }
    saved?;
    make_room(folder, keep)
}

fn make_room(folder: &Path, keep: u64) -> std::io::Result<()> {
    let mut files: Vec<(SystemTime, u64, PathBuf)> = fs::read_dir(folder)?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let about = entry.metadata().ok()?;
            Some((about.modified().ok()?, about.len(), entry.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    files.sort();
    for (_, size, path) in files {
        if total <= keep {
            break;
        }
        if fs::remove_file(path).is_ok() {
            total -= size;
        }
    }
    Ok(())
}

/// The kept file, decrypted. One that was damaged goes, to be fetched again.
fn open(path: &Path, attachment: &Attachment) -> Option<Vec<u8>> {
    let ciphertext = fs::read(path).ok()?;
    match seal::decrypt_attachment(&ciphertext, &attachment.key, &attachment.sha256) {
        Ok(bytes) => {
            // Used now, so it's among the last to go.
            if let Ok(file) = fs::File::options().write(true).open(path) {
                let _ = file.set_modified(SystemTime::now());
            }
            Some(bytes)
        }
        Err(_) => {
            let _ = fs::remove_file(path);
            None
        }
    }
}

fn file_in(body: &MessageBody) -> Option<&Attachment> {
    match body {
        MessageBody::Attachment(attachment) => Some(attachment),
        MessageBody::Text { link: Some(link), .. } => link.media.as_ref(),
        _ => None,
    }
}

pub(crate) fn file_in_mut(body: &mut MessageBody) -> Option<&mut Attachment> {
    match body {
        MessageBody::Attachment(attachment) => Some(attachment),
        MessageBody::Text { link: Some(link), .. } => link.media.as_mut(),
        _ => None,
    }
}

/// Whether it's something with a width and height.
pub(crate) fn has_size(attachment: &Attachment) -> bool {
    attachment.mime.starts_with("image/") || attachment.mime.starts_with("video/")
}

/// Its size as measured here; `Some(None)` when it couldn't be.
fn measured(connection: &Connection, attachment: &Attachment) -> Option<Option<(u32, u32)>> {
    connection
        .prepare_cached("SELECT width, height FROM media_sizes WHERE blob_id = ?1")
        .and_then(|mut statement| {
            statement.query_row(params![attachment.blob_id], |row| Ok((row.get(0)?, row.get(1)?)))
        })
        .ok()
        .map(|(width, height)| crate::shape::sensible(width, height))
}

/// How big it is, as its sender said or as measured here.
pub(crate) fn known_size(connection: &Connection, attachment: &Attachment) -> Option<(u32, u32)> {
    attachment.dimensions().or_else(|| measured(connection, attachment).flatten())
}

/// The file a message has, if any.
pub(crate) fn file_of(connection: &Connection, conversation_id: &str, message_id: &str) -> Result<Option<Attachment>> {
    let body: Option<String> = connection
        .query_row(
            "SELECT body FROM messages WHERE group_id = ?1 AND id = ?2",
            params![conversation_id, message_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(body.and_then(|body| serde_json::from_str(&body).ok()).as_ref().and_then(file_in).cloned())
}

/// Takes a download off the list once it's over.
struct Over<'a>(&'a std::sync::Mutex<std::collections::HashMap<PathBuf, u8>>, &'a Path);

impl Drop for Over<'_> {
    fn drop(&mut self) {
        self.0.lock().expect("downloaded lock").remove(self.1);
    }
}

/// One of several files that were sent together.
pub(crate) struct AlbumItem {
    pub message_id: String,
    pub received_at: i64,
    pub file: Attachment,
}

/// What's here of an album that `sender` sent lately, the first to arrive
/// first.
pub(crate) fn album(
    connection: &Connection,
    conversation_id: &str,
    sender: &str,
    album: &Album,
) -> Result<Vec<AlbumItem>> {
    // They come one right after another. The count is only what the sender
    // says.
    let among = 2 * album.count.min(100) + 20;
    let mut items: Vec<AlbumItem> = connection
        .prepare_cached(
            "SELECT id, received_at, body, sender_user_id FROM messages WHERE group_id = ?1
             ORDER BY received_at DESC LIMIT ?2",
        )?
        .query_map(params![conversation_id, among], |row| {
            Ok((row.get::<_, String>(0)?, row.get(1)?, row.get::<_, String>(2)?, row.get::<_, String>(3)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .filter(|(.., from)| from == sender)
        .filter_map(|(message_id, received_at, body, _)| match serde_json::from_str(&body).ok()? {
            MessageBody::Attachment(file) => Some(AlbumItem { message_id, received_at, file }),
            _ => None,
        })
        .filter(|item| item.file.album.as_ref().is_some_and(|its| its.id == album.id))
        .collect();
    items.sort_by_key(|item| (item.received_at, item.file.album.as_ref().map(|album| album.index)));
    Ok(items)
}

impl Client {
    /// A file's contents: this device's copy, or else the server's.
    pub async fn download_attachment(&self, attachment: &Attachment) -> Result<Vec<u8>> {
        let path = self.inner.kept.path(&attachment.sha256);
        let turn = self.inner.kept.fetching.lock().expect("fetching lock").entry(path.clone()).or_default().clone();
        let result = {
            let _turn = turn.lock().await;
            self.fetch(&path, attachment).await
        };
        if let Ok(bytes) = &result
            && !self.size_settled(attachment)
            && let Err(error) = self.set_media_size(attachment, crate::shape::size_of(bytes))
        {
            tracing::warn!("couldn't remember a file's size: {error}");
        }
        let mut fetching = self.inner.kept.fetching.lock().expect("fetching lock");
        // The map's and this one: nobody else is waiting.
        if Arc::strong_count(&turn) <= 2 {
            fetching.remove(&path);
        }
        result
    }

    /// Whether this device has a file already, so opening it takes no download.
    pub fn is_here(&self, attachment: &Attachment) -> bool {
        self.inner.kept.path(&attachment.sha256).exists()
    }

    /// How many percent of a file are here, while it's being downloaded.
    pub fn downloaded(&self, attachment: &Attachment) -> Option<u8> {
        let path = self.inner.kept.path(&attachment.sha256);
        self.inner.downloaded.lock().expect("downloaded lock").get(&path).copied()
    }

    async fn fetch(&self, path: &Path, attachment: &Attachment) -> Result<Vec<u8>> {
        let (kept, wanted) = (path.to_owned(), attachment.clone());
        if let Ok(Some(bytes)) = tokio::task::spawn_blocking(move || open(&kept, &wanted)).await {
            return Ok(bytes);
        }
        let downloaded = |percent| {
            self.inner.downloaded.lock().expect("downloaded lock").insert(path.to_owned(), percent);
        };
        downloaded(0);
        // However it ends, also when nobody waits for it any more.
        let _over = Over(&self.inner.downloaded, path);
        let server = format!("/v1/blobs/{}", attachment.blob_id);
        let ciphertext = self.api().download_telling(&server, downloaded).await?;
        let bytes = seal::decrypt_attachment(&ciphertext, &attachment.key, &attachment.sha256)?;
        self.keep_file(&attachment.sha256, ciphertext).await;
        Ok(bytes)
    }

    /// Keep a file as it is on the server. Without it, it's fetched again.
    /// Returns whether it's kept.
    pub(crate) async fn keep_file(&self, sha256: &[u8], ciphertext: Vec<u8>) -> bool {
        let path = self.inner.kept.path(sha256);
        match tokio::task::spawn_blocking(move || save(&path, &ciphertext, KEEP).map(|()| path.exists())).await {
            Ok(Ok(kept)) => kept,
            Ok(Err(error)) => {
                tracing::warn!("couldn't keep a file: {error}");
                false
            }
            Err(_) => false,
        }
    }

    /// This device's copy of a file, still encrypted.
    pub(crate) async fn kept_ciphertext(&self, sha256: &[u8]) -> Option<Vec<u8>> {
        let path = self.inner.kept.path(sha256);
        tokio::task::spawn_blocking(move || fs::read(path).ok()).await.ok().flatten()
    }

    /// Its message was deleted: this device's copy goes too.
    pub(crate) fn forget_file(&self, attachment: &Attachment) {
        let _ = fs::remove_file(self.inner.kept.path(&attachment.sha256));
    }

    /// How big a picture or video is, to leave room for it before it's loaded.
    pub fn media_size(&self, attachment: &Attachment) -> Option<(u32, u32)> {
        known_size(&self.db(), attachment)
    }

    /// Whether there's nothing left to learn about its size.
    fn size_settled(&self, attachment: &Attachment) -> bool {
        !has_size(attachment) || attachment.dimensions().is_some() || measured(&self.db(), attachment).is_some()
    }

    /// Remember how big it is, for next time.
    pub fn set_media_size(&self, attachment: &Attachment, size: Option<(u32, u32)>) -> Result<()> {
        let (width, height) = size.unwrap_or_default();
        self.db().execute(
            "INSERT OR REPLACE INTO media_sizes (blob_id, width, height) VALUES (?1, ?2, ?3)",
            params![attachment.blob_id, width, height],
        )?;
        Ok(())
    }

    /// Fetch a conversation's recent pictures, videos and voice messages,
    /// newest first, so they're here before someone scrolls to them.
    pub async fn fetch_media(&self, conversation_id: &str) -> Result<()> {
        // Nothing from strangers until they're accepted.
        if self.conversation(conversation_id)?.state != ConversationState::Active {
            return Ok(());
        }
        let messages = self.messages(conversation_id, None, AHEAD_MESSAGES)?;
        self.fetch_emojis_of(&messages).await?;
        let mut left = AHEAD_TOTAL;
        let mut learned = None;
        for message in messages.iter().rev() {
            let Some(file) = file_in(&message.body) else { continue };
            let shown = ["image/", "video/", "audio/"].iter().any(|kind| file.mime.starts_with(kind));
            if !shown || file.size >= AHEAD_FILE {
                continue;
            }
            let (kept, settled) = (self.inner.kept.path(&file.sha256).exists(), self.size_settled(file));
            if kept && settled {
                continue;
            }
            if !kept {
                let Some(rest) = left.checked_sub(file.size) else { break };
                left = rest;
            }
            match self.download_attachment(file).await {
                Ok(_) => {
                    if !settled {
                        learned = Some(message.id.clone());
                    }
                }
                // No connection: the rest would fail as well.
                Err(error @ crate::Error::Network(_)) => return Err(error),
                // Gone from the server, most likely.
                Err(error) => tracing::debug!("couldn't fetch a file ahead: {error}"),
            }
        }
        // The apps can leave room for them now.
        if let Some(message_id) = learned {
            self.emit(Event::MessageChanged { conversation_id: conversation_id.to_owned(), message_id });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn the_longest_unused_go_first() {
        let folder = std::env::temp_dir().join(format!("tether-kept-{}", uuid::Uuid::new_v4()));
        for (name, age) in [("a", 30), ("b", 10), ("c", 20)] {
            save(&folder.join(name), &[0; 100], 1000).unwrap();
            let file = fs::File::options().write(true).open(folder.join(name)).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(age)).unwrap();
        }
        save(&folder.join("d"), &[0; 100], 250).unwrap();
        let mut left: Vec<_> = fs::read_dir(&folder).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        left.sort();
        assert_eq!(left, ["b", "d"]);
        fs::remove_dir_all(folder).unwrap();
    }
}
