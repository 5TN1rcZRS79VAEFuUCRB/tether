//! The device's encrypted local database (SQLCipher).
//!
//! It holds the account secrets, OpenMLS group state, contacts,
//! conversations and messages. The app keeps the 32-byte database key in the
//! platform's key store (Keychain, Android Keystore, Secret Service).

use std::path::Path;

use openmls_sqlite_storage::{Codec, SqliteStorageProvider};
use rusqlite::{Connection, OptionalExtension, params};

use crate::error::{Error, Result};

/// The codec OpenMLS uses to store its state.
#[derive(Default)]
pub struct JsonCodec;

impl Codec for JsonCodec {
    type Error = serde_json::Error;

    fn to_vec<T: serde::Serialize>(value: &T) -> std::result::Result<Vec<u8>, Self::Error> {
        serde_json::to_vec(value)
    }

    fn from_slice<T: serde::de::DeserializeOwned>(slice: &[u8]) -> std::result::Result<T, Self::Error> {
        serde_json::from_slice(slice)
    }
}

pub type MlsStorage<'a> = SqliteStorageProvider<JsonCodec, &'a Connection>;

const MIGRATIONS: &[&str] = &[
    r#"
CREATE TABLE account (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    server_url TEXT NOT NULL,
    user_id TEXT NOT NULL,
    username TEXT NOT NULL,
    device_id TEXT NOT NULL,
    identity_secret BLOB NOT NULL,
    device_secret BLOB NOT NULL,
    session_token TEXT,
    inbox_seq INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE users (
    user_id TEXT PRIMARY KEY,
    username TEXT NOT NULL,
    identity_key BLOB NOT NULL,
    verified INTEGER NOT NULL DEFAULT 0,
    key_changed INTEGER NOT NULL DEFAULT 0,
    contact INTEGER NOT NULL DEFAULT 0,
    blocked INTEGER NOT NULL DEFAULT 0,
    fetched_at INTEGER NOT NULL
);
CREATE TABLE devices (
    device_id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL,
    name TEXT NOT NULL,
    platform TEXT NOT NULL,
    signature_key BLOB NOT NULL
);
CREATE INDEX devices_user ON devices(user_id);
CREATE TABLE conversations (
    group_id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    name TEXT,
    state TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    last_activity INTEGER NOT NULL,
    unread INTEGER NOT NULL DEFAULT 0,
    warning TEXT
);
CREATE TABLE messages (
    id TEXT NOT NULL,
    group_id TEXT NOT NULL,
    sender_user_id TEXT NOT NULL,
    sender_device_id TEXT NOT NULL,
    sent_at INTEGER NOT NULL,
    received_at INTEGER NOT NULL,
    body TEXT NOT NULL,
    status TEXT NOT NULL,
    edited_at INTEGER,
    deleted INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (group_id, id)
);
CREATE INDEX messages_order ON messages(group_id, received_at);
"#,
    r#"
-- One reaction per person per message.
CREATE TABLE reactions (
    group_id TEXT NOT NULL,
    message_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    emoji TEXT NOT NULL,
    at INTEGER NOT NULL,
    PRIMARY KEY (group_id, message_id, user_id)
);
-- How far each person has read: a server time.
CREATE TABLE read_marks (
    group_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    until INTEGER NOT NULL,
    PRIMARY KEY (group_id, user_id)
);
-- How far this account last said it had read.
ALTER TABLE conversations ADD COLUMN read_sent INTEGER NOT NULL DEFAULT 0;
"#,
    r#"
-- Profile pictures: the newest each person has announced (this account's own
-- included), and the decrypted picture once it's been downloaded.
CREATE TABLE pictures (
    user_id TEXT PRIMARY KEY,
    changed_at INTEGER NOT NULL,
    blob_id TEXT,
    key BLOB,
    sha256 BLOB,
    mime TEXT,
    image BLOB
);
"#,
    r#"
-- Who's in a conversation, from another device's history: shown until this
-- device has joined the conversation itself. A JSON list of user ids.
ALTER TABLE conversations ADD COLUMN members_hint TEXT;
"#,
    r#"
-- A second direct conversation with the same person, shown in this one.
ALTER TABLE conversations ADD COLUMN merged_into TEXT;
-- Calls shown in another conversation than the group they belong to.
CREATE TABLE call_groups (
    call_id TEXT PRIMARY KEY,
    group_id TEXT NOT NULL
);
"#,
    r#"
-- The account's history backup this device last took in or uploaded, and
-- when it last uploaded its own (ms).
ALTER TABLE account ADD COLUMN backup_seen TEXT;
ALTER TABLE account ADD COLUMN backup_uploaded_at INTEGER NOT NULL DEFAULT 0;
"#,
    r#"
-- People whose devices the server said were removed from a conversation
-- (they restored their account on a new device): their new device may be
-- added back, and only theirs.
CREATE TABLE rejoins (
    group_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    PRIMARY KEY (group_id, user_id)
);
"#,
    r#"
-- How big pictures and videos are, once seen, to leave room for them before
-- they've loaded.
CREATE TABLE media_sizes (
    blob_id TEXT PRIMARY KEY,
    width INTEGER NOT NULL,
    height INTEGER NOT NULL
);
"#,
    r#"
-- Messages still to be sent (see outbox.rs).
CREATE INDEX messages_waiting ON messages(sent_at) WHERE status = 'sending';
-- A direct conversation that isn't set up yet: whom it's with, until they've
-- been added and told what it is.
ALTER TABLE conversations ADD COLUMN dm_peer TEXT;
"#,
    r#"
-- Kept at the top of the list, and not making a sound: this device's own say.
ALTER TABLE conversations ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;
ALTER TABLE conversations ADD COLUMN muted INTEGER NOT NULL DEFAULT 0;
"#,
    r#"
-- When a muted conversation makes itself heard again (ms); never, if null.
ALTER TABLE conversations ADD COLUMN muted_until INTEGER;
-- What this device's owner chose for it, such as what notifications show.
CREATE TABLE preferences (
    name TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"#,
    r#"
-- For searching all conversations, the newest message first (see find.rs).
CREATE INDEX messages_time ON messages(received_at);
-- The few messages with files, and those with links, of a conversation.
CREATE INDEX messages_files ON messages(group_id, received_at)
    WHERE deleted = 0 AND substr(body, 1, 20) = '{"type":"attachment"';
CREATE INDEX messages_links ON messages(group_id, received_at)
    WHERE deleted = 0 AND substr(body, 1, 14) = '{"type":"text"' AND instr(body, '://') > 0;
"#,
    r#"
-- When someone was last blocked or unblocked, and marked as verified or not,
-- on whichever device; and when a conversation was deleted from this one.
-- An older history from another device then doesn't undo it.
ALTER TABLE users ADD COLUMN blocked_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE users ADD COLUMN verified_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE conversations ADD COLUMN forgotten_at INTEGER NOT NULL DEFAULT 0;
-- What's in the account's backup (see History::contents).
ALTER TABLE account ADD COLUMN backup_contents BLOB;
"#,
    r#"
-- What's left to do that needs the network (see todo.rs).
CREATE TABLE todo (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task TEXT NOT NULL,
    group_id TEXT NOT NULL,
    about TEXT NOT NULL,
    detail TEXT NOT NULL,
    tries INTEGER NOT NULL DEFAULT 0,
    UNIQUE (task, group_id, about, detail)
);
"#,
    r#"
-- What's written but not sent (see drafts.rs).
CREATE TABLE drafts (
    group_id TEXT PRIMARY KEY,
    text TEXT NOT NULL,
    reply_to TEXT
);
"#,
    r#"
-- Marked as unread by hand, to come back to: this device's own say.
ALTER TABLE conversations ADD COLUMN marked INTEGER NOT NULL DEFAULT 0;
"#,
    r#"
-- The server said that this device isn't part of the account any more.
ALTER TABLE account ADD COLUMN signed_out INTEGER NOT NULL DEFAULT 0;
"#,
    r#"
-- When a group got its name.
ALTER TABLE conversations ADD COLUMN named_at INTEGER NOT NULL DEFAULT 0;
"#,
    r#"
-- The change to a group that brought someone's device in, by the group's
-- epoch from then on (see behind.rs).
CREATE TABLE came (
    group_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    device_id TEXT NOT NULL,
    epoch INTEGER NOT NULL,
    PRIMARY KEY (group_id, user_id, device_id)
);
"#,
    r#"
-- The few messages that are calls, by the call (see IS_CALL in sync.rs). A
-- damaged one mustn't keep this from being made.
CREATE INDEX messages_calls ON messages(group_id, json_extract(body, '$.call_id'))
    WHERE substr(body, 1, 14) = '{"type":"call"' AND json_valid(body);
"#,
    r#"
-- And when that was, and how many times it came in lately.
ALTER TABLE came ADD COLUMN at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE came ADD COLUMN times INTEGER NOT NULL DEFAULT 1;
"#,
    r#"
-- Whether the server has key packages of this device that last (see
-- `replenish_key_packages`): those of versions up to 0.2.51 didn't.
ALTER TABLE account ADD COLUMN lasting_keys INTEGER NOT NULL DEFAULT 0;
"#,
    r#"
-- Emoji that somebody made (see own.rs), by the hash of the encrypted
-- picture.
CREATE TABLE emojis (
    id TEXT PRIMARY KEY,
    -- Where it is on the server, and when this device put it there itself.
    blob_id TEXT NOT NULL,
    put_at INTEGER NOT NULL DEFAULT 0,
    key BLOB NOT NULL,
    mime TEXT NOT NULL,
    -- As it is there. NULL until it's here.
    sealed BLOB,
    -- It isn't there any more.
    gone INTEGER NOT NULL DEFAULT 0,
    seen_at INTEGER NOT NULL
);
-- The account's own, and those that were.
CREATE TABLE own_emojis (
    id TEXT PRIMARY KEY REFERENCES emojis(id),
    name TEXT NOT NULL,
    added_at INTEGER NOT NULL,
    changed_at INTEGER NOT NULL,
    removed INTEGER NOT NULL DEFAULT 0
);
-- Which were used here last, of all emoji there are: the highest turn is the
-- last one. Those that somebody made are here by their ids.
CREATE TABLE emoji_used (
    emoji TEXT PRIMARY KEY,
    turn INTEGER NOT NULL
);
-- What somebody reacted with, as JSON, if somebody made it. In `emoji` is its
-- name between colons then.
ALTER TABLE reactions ADD COLUMN custom TEXT;
"#,
    r#"
-- The small backup with what came since the whole one (see backup.rs): which
-- this device last took in or uploaded, what's in it, and whether there's
-- one: with a recovery key, on a server that keeps it.
ALTER TABLE account ADD COLUMN since_seen TEXT;
ALTER TABLE account ADD COLUMN since_contents BLOB;
ALTER TABLE account ADD COLUMN backup_often INTEGER NOT NULL DEFAULT 0;
"#,
    r#"
-- Devices that the server said are gone from someone's account, and since
-- when they were in a conversation: whoever restored their account may hear
-- again what was said there since (see missed.rs). How often they did, and
-- since when (and when) they asked for it last.
CREATE TABLE gone (
    group_id TEXT NOT NULL,
    user_id TEXT NOT NULL,
    device_id TEXT NOT NULL,
    since INTEGER NOT NULL,
    told INTEGER NOT NULL DEFAULT 0,
    asked INTEGER,
    asked_at INTEGER,
    PRIMARY KEY (group_id, user_id, device_id)
);
-- What this device asked for after the account was restored on it: since when,
-- at what time, and the key for the answers.
CREATE TABLE asked (
    group_id TEXT PRIMARY KEY,
    since INTEGER NOT NULL,
    at INTEGER NOT NULL DEFAULT 0,
    key BLOB NOT NULL,
    secret BLOB NOT NULL
);
-- What's about a message that isn't there yet, but may still be said again:
-- who said it, and when.
CREATE TABLE early (
    group_id TEXT NOT NULL,
    target TEXT NOT NULL,
    user_id TEXT NOT NULL,
    at INTEGER NOT NULL,
    envelope BLOB NOT NULL
);
-- From now on, `came` has everyone who comes into a conversation this device
-- is in. Who isn't there was in it before, but there's no telling since when.
INSERT OR REPLACE INTO preferences (name, value)
    VALUES ('came_since', CAST(strftime('%s', 'now') * 1000 AS TEXT));
"#,
];

/// Open (or create) the database at `path`, unlocked with `key`.
pub fn open(path: &Path, key: &[u8; 32]) -> Result<Connection> {
    // On iPhones the database is shared with the notification extension,
    // in a folder iOS ends the app for holding a file lock in when it
    // suspends it. A WAL database is locked as long as it's open; a
    // rollback journal only while writing.
    let journal = if cfg!(target_os = "ios") { "DELETE" } else { "WAL" };
    let mut connection = connect(path, key, journal)?;
    migrate(&mut connection)?;
    Ok(connection)
}

fn connect(path: &Path, key: &[u8; 32], journal: &str) -> Result<Connection> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| Error::Storage(error.to_string()))?;
    }
    let mut connection = Connection::open(path)?;
    // Another process (the iPhone app's notification extension) can be
    // writing for a moment: wait for it rather than fail.
    connection.busy_timeout(std::time::Duration::from_secs(10))?;
    // It only waits before a change has begun: one that starts out reading
    // and then finds someone else writing fails at once.
    connection.set_transaction_behavior(rusqlite::TransactionBehavior::Immediate);
    connection.execute_batch(&format!("PRAGMA key = \"x'{}'\";", hex::encode(key)))?;
    // Fails here, rather than later, when the key is wrong.
    connection.query_row("SELECT count(*) FROM sqlite_master", [], |row| row.get::<_, i64>(0)).map_err(|error| {
        match Error::from(error) {
            // That says nothing about the key.
            unavailable @ Error::StorageUnavailable(_) => unavailable,
            _ => Error::Unreadable,
        }
    })?;
    connection.execute_batch(&format!("PRAGMA journal_mode = {journal}; PRAGMA foreign_keys = ON;"))?;
    Ok(connection)
}

fn migrate(connection: &mut Connection) -> Result<()> {
    let version: usize = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    for (index, migration) in MIGRATIONS.iter().enumerate().skip(version) {
        let transaction = connection.transaction()?;
        // Another process may have done it while this one waited for it.
        if transaction.query_row("PRAGMA user_version", [], |row| row.get::<_, usize>(0))? > index {
            continue;
        }
        transaction.execute_batch(migration)?;
        transaction.execute_batch(&format!("PRAGMA user_version = {}", index + 1))?;
        transaction.commit()?;
    }
    // OpenMLS doesn't look: what another process did meanwhile fails here. The
    // next time it's found done.
    let mut tries = 0;
    while let Err(error) = SqliteStorageProvider::<JsonCodec, &mut Connection>::new(&mut *connection).run_migrations() {
        if tries == 20 {
            return Err(Error::Storage(format!("OpenMLS storage migration failed: {error}")));
        }
        tries += 1;
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    Ok(())
}

/// The account row, if this database has one.
pub struct AccountRow {
    pub server_url: String,
    pub user_id: String,
    pub username: String,
    pub device_id: String,
    pub identity_secret: Vec<u8>,
    /// The device's Ed25519 key: its MLS signature key and login key.
    pub device_secret: Vec<u8>,
    pub session_token: Option<String>,
    pub inbox_seq: u64,
    /// The server said this device isn't part of the account any more.
    pub signed_out: bool,
}

pub fn load_account(connection: &Connection) -> Result<Option<AccountRow>> {
    Ok(connection
        .query_row(
            "SELECT server_url, user_id, username, device_id, identity_secret, device_secret, session_token, inbox_seq,
                    signed_out FROM account WHERE id = 1",
            [],
            |row| {
                Ok(AccountRow {
                    server_url: row.get(0)?,
                    user_id: row.get(1)?,
                    username: row.get(2)?,
                    device_id: row.get(3)?,
                    identity_secret: row.get(4)?,
                    device_secret: row.get(5)?,
                    session_token: row.get(6)?,
                    inbox_seq: row.get::<_, i64>(7)? as u64,
                    signed_out: row.get(8)?,
                })
            },
        )
        .optional()?)
}

pub fn save_account(connection: &Connection, account: &AccountRow) -> Result<()> {
    connection.execute(
        "INSERT INTO account (id, server_url, user_id, username, device_id, identity_secret, device_secret, session_token, inbox_seq)
         VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            account.server_url,
            account.user_id,
            account.username,
            account.device_id,
            account.identity_secret,
            account.device_secret,
            account.session_token,
            account.inbox_seq as i64
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Barrier;

    use super::*;

    const KEY: [u8; 32] = [1; 32];

    /// By the iPhone app and its notification extension, say right after an
    /// update, or before there is one.
    #[test]
    fn several_can_open_and_upgrade_it_at_once() {
        for (journal, tables) in [("DELETE", 17), ("DELETE", 0), ("WAL", 17)].repeat(20) {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("tether.db");
            // As version 0.2.51 left it, or empty.
            let older = connect(&path, &KEY, journal).unwrap();
            MIGRATIONS[..tables].iter().for_each(|migration| older.execute_batch(migration).unwrap());
            older.execute_batch(&format!("PRAGMA user_version = {tables}")).unwrap();
            drop(older);
            let start = Barrier::new(3);
            let open = || {
                start.wait();
                let mut connection = connect(&path, &KEY, journal)?;
                migrate(&mut connection)?;
                Ok::<usize, Error>(connection.query_row("PRAGMA user_version", [], |row| row.get(0))?)
            };
            let versions: Vec<_> = std::thread::scope(|scope| {
                let opening: Vec<_> = (0..3).map(|_| scope.spawn(open)).collect();
                opening.into_iter().map(|opening| opening.join().unwrap().map_err(|error| error.to_string())).collect()
            });
            assert_eq!(versions, vec![Ok(MIGRATIONS.len()); 3], "{journal}, {tables} tables");
        }
    }

    /// Of a phone's messages copied to a new one, whose key can't come along.
    #[test]
    fn another_key_doesnt_open_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tether.db");
        drop(open(&path, &KEY).unwrap());
        assert!(matches!(open(&path, &[2; 32]), Err(Error::Unreadable)));
        // Nor did that do any harm.
        drop(open(&path, &KEY).unwrap());
        // It isn't the key's fault when the file can't be had.
        assert!(matches!(open(dir.path(), &KEY), Err(Error::StorageUnavailable(_))));
    }

    #[test]
    fn a_call_is_found_without_reading_everything() {
        let dir = tempfile::tempdir().unwrap();
        let connection = open(&dir.path().join("tether.db"), &KEY).unwrap();
        let body = crate::views::MessageBody::Call {
            call_id: "a1".into(),
            video: true,
            ended: false,
            record: Default::default(),
        };
        connection
            .execute(
                "INSERT INTO messages (id, group_id, sender_user_id, sender_device_id, sent_at, received_at, body, status)
                 VALUES ('1', 'group', 'them', '', 1, 1, ?1, 'received')",
                params![serde_json::to_string(&body).unwrap()],
            )
            .unwrap();
        let find = format!(
            "SELECT id FROM messages WHERE group_id = 'group' AND {} AND json_extract(body, '$.call_id') = 'a1'",
            crate::sync::IS_CALL
        );
        assert_eq!(connection.query_row(&find, [], |row| row.get::<_, String>(0)).unwrap(), "1");
        let plan: String = connection.query_row(&format!("EXPLAIN QUERY PLAN {find}"), [], |row| row.get(3)).unwrap();
        assert!(plan.contains("messages_calls (group_id=? AND <expr>=?)"), "{plan}");
        // One that's damaged isn't found, and does no harm.
        connection.execute("UPDATE messages SET body = substr(body, 1, 30)", []).unwrap();
        connection.execute_batch("REINDEX messages_calls").unwrap();
        assert_eq!(connection.query_row(&find, [], |row| row.get::<_, String>(0)).optional().unwrap(), None);
    }
}
