//! The server's SQLite database.
//!
//! One connection, shared behind a mutex. Work runs on the blocking thread pool
//! so slow disk access never stalls the async runtime.

use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use openmls_sqlite_storage::{Codec, SqliteStorageProvider};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use crate::error::{AppError, AppResult};

#[derive(Clone)]
pub struct Db(Arc<Mutex<Connection>>);

/// The codec OpenMLS uses to store its state.
#[derive(Default)]
pub struct JsonCodec;

impl Codec for JsonCodec {
    type Error = serde_json::Error;

    fn to_vec<T: serde::Serialize>(value: &T) -> Result<Vec<u8>, Self::Error> {
        serde_json::to_vec(value)
    }

    fn from_slice<T: serde::de::DeserializeOwned>(slice: &[u8]) -> Result<T, Self::Error> {
        serde_json::from_slice(slice)
    }
}

pub type MlsStorage<'a> = SqliteStorageProvider<JsonCodec, &'a Connection>;

/// Our tables. Each entry upgrades the schema by one version.
const MIGRATIONS: &[&str] = &[
    r#"
CREATE TABLE users (
    user_id TEXT PRIMARY KEY,
    username TEXT NOT NULL UNIQUE,
    identity_key BLOB NOT NULL,
    created_at INTEGER NOT NULL,
    banned INTEGER NOT NULL DEFAULT 0,
    storage_used INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE devices (
    device_id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(user_id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    platform TEXT NOT NULL,
    signature_key BLOB NOT NULL UNIQUE,
    certificate BLOB NOT NULL,
    created_at INTEGER NOT NULL,
    last_seen INTEGER NOT NULL,
    push_service TEXT,
    push_token TEXT,
    voip_token TEXT,
    removed INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX devices_user ON devices(user_id);
CREATE TABLE sessions (
    token_hash BLOB PRIMARY KEY,
    device_id TEXT NOT NULL REFERENCES devices(device_id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL
);
CREATE TABLE challenges (
    challenge BLOB PRIMARY KEY,
    device_id TEXT NOT NULL,
    expires_at INTEGER NOT NULL
);
CREATE TABLE key_packages (
    id INTEGER PRIMARY KEY,
    device_id TEXT NOT NULL REFERENCES devices(device_id) ON DELETE CASCADE,
    data BLOB NOT NULL,
    last_resort INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX key_packages_device ON key_packages(device_id, last_resort);
CREATE TABLE groups (
    group_id TEXT PRIMARY KEY,
    epoch INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE TABLE group_members (
    group_id TEXT NOT NULL REFERENCES groups(group_id) ON DELETE CASCADE,
    device_id TEXT NOT NULL,
    PRIMARY KEY (group_id, device_id)
);
CREATE INDEX group_members_device ON group_members(device_id);
CREATE TABLE inbox (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    device_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    group_id TEXT NOT NULL,
    sender_user_id TEXT NOT NULL,
    sender_device_id TEXT NOT NULL,
    payload BLOB NOT NULL,
    server_time INTEGER NOT NULL
);
CREATE INDEX inbox_device ON inbox(device_id, seq);
CREATE TABLE blobs (
    blob_id TEXT PRIMARY KEY,
    owner_user_id TEXT NOT NULL,
    size INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE TABLE links (
    link_id TEXT PRIMARY KEY,
    ephemeral_key BLOB NOT NULL,
    sealed BLOB,
    approver_user_id TEXT,
    expires_at INTEGER NOT NULL
);
CREATE TABLE blocks (
    user_id TEXT NOT NULL,
    blocked_user_id TEXT NOT NULL,
    PRIMARY KEY (user_id, blocked_user_id)
);
CREATE TABLE invites (
    code TEXT PRIMARY KEY,
    created_at INTEGER NOT NULL,
    used_by TEXT
);
CREATE TABLE settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"#,
    // A linked device is announced to the account's other devices once it has key
    // packages, so they can add it to their conversations right away.
    r#"
ALTER TABLE devices ADD COLUMN announced INTEGER NOT NULL DEFAULT 1;
"#,
    // The upload holding each person's (encrypted) profile picture, kept until
    // they change it.
    r#"
ALTER TABLE users ADD COLUMN picture_blob_id TEXT;
"#,
    // The upload holding each group's (encrypted) picture.
    r#"
ALTER TABLE groups ADD COLUMN picture_blob_id TEXT;
"#,
    // Recovery: the recovery key's check value and the identity secret it
    // unlocks (both opaque to the server), and the newest encrypted backup.
    // `rejoins` lists the conversations a recovered device should be added
    // back to, by the people in them, once it can be.
    r#"
ALTER TABLE users ADD COLUMN recovery_auth_hash BLOB;
ALTER TABLE users ADD COLUMN recovery_wrapped BLOB;
ALTER TABLE users ADD COLUMN backup_blob_id TEXT;
ALTER TABLE users ADD COLUMN backup_at INTEGER;
CREATE TABLE rejoins (
    device_id TEXT NOT NULL REFERENCES devices(device_id) ON DELETE CASCADE,
    group_id TEXT NOT NULL,
    PRIMARY KEY (device_id, group_id)
);
"#,
    // Reports about people. Names are copied: either account may be deleted
    // before anyone looks.
    r#"
CREATE TABLE reports (
    id INTEGER PRIMARY KEY,
    reporter_user_id TEXT NOT NULL,
    reporter TEXT NOT NULL,
    reported TEXT NOT NULL,
    reason TEXT NOT NULL,
    messages TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
"#,
    // Items that came while another of the account's devices was in use.
    r#"
ALTER TABLE inbox ADD COLUMN silent INTEGER NOT NULL DEFAULT 0;
"#,
    // Short link codes: both halves of the password check.
    r#"
ALTER TABLE links ADD COLUMN pake BLOB;
ALTER TABLE links ADD COLUMN pake_answer BLOB;
"#,
    // Changing usernames (the old one stays held for a while), and the new
    // people each account reached, for the daily limit.
    r#"
ALTER TABLE users ADD COLUMN renamed_at INTEGER;
CREATE TABLE username_holds (
    username TEXT PRIMARY KEY,
    user_id TEXT NOT NULL,
    until INTEGER NOT NULL
);
CREATE TABLE reached (
    user_id TEXT NOT NULL,
    other_user_id TEXT NOT NULL,
    at INTEGER NOT NULL,
    PRIMARY KEY (user_id, other_user_id)
);
"#,
    // What's looked up by these without going through all of them, and the
    // messages a phone is still to be told of, for when the server stops
    // before that.
    r#"
CREATE INDEX sessions_device ON sessions(device_id);
CREATE INDEX blobs_owner ON blobs(owner_user_id);
CREATE INDEX blocks_blocked ON blocks(blocked_user_id);
CREATE INDEX links_expiry ON links(expires_at);
ALTER TABLE inbox ADD COLUMN announce INTEGER NOT NULL DEFAULT 0;
CREATE INDEX inbox_announce ON inbox(device_id, seq) WHERE announce = 1;
"#,
    // Who began a conversation or has ever sent anything in it, which accepting
    // it does too: only then may the others in it make a phone ring. Everybody
    // who's in one already may go on.
    r#"
CREATE TABLE taking_part (
    group_id TEXT NOT NULL REFERENCES groups(group_id) ON DELETE CASCADE,
    user_id TEXT NOT NULL REFERENCES users(user_id) ON DELETE CASCADE,
    PRIMARY KEY (group_id, user_id)
) WITHOUT ROWID;
CREATE INDEX taking_part_user ON taking_part(user_id);
INSERT INTO taking_part
    SELECT DISTINCT m.group_id, d.user_id FROM group_members m JOIN devices d ON d.device_id = m.device_id;
"#,
    // A second, small backup with what came since the other was made, which
    // is brought up to date much more often.
    r#"
ALTER TABLE users ADD COLUMN backup_since_blob_id TEXT;
ALTER TABLE users ADD COLUMN backup_since_at INTEGER;
"#,
    // Whether a device's push tokens are tickets for another server, which
    // wakes it for this one.
    r#"
ALTER TABLE devices ADD COLUMN push_tickets INTEGER NOT NULL DEFAULT 0;
"#,
];

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|duration| duration.as_millis() as i64).unwrap_or_default()
}

impl Db {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        let mut connection = Connection::open(path)?;
        // An admin command may be writing too. One that only starts to write
        // halfway wouldn't wait for that, but fail.
        connection.set_transaction_behavior(TransactionBehavior::Immediate);
        // FULL, so that a power cut takes back nothing that was accepted: if a
        // group's last change were gone, its people's devices would be ahead
        // of it for good.
        connection.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL; PRAGMA foreign_keys = ON;")?;
        migrate(&mut connection)?;
        Ok(Self(Arc::new(Mutex::new(connection))))
    }

    /// Run `work` with the connection on the blocking thread pool.
    pub async fn call<T, F>(&self, work: F) -> AppResult<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> AppResult<T> + Send + 'static,
    {
        let db = self.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut connection = db.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            work(&mut connection)
        })
        .await
        .map_err(AppError::internal)?
    }

    /// Run `work` right here. For the admin commands, which are not async.
    pub fn with<T>(&self, work: impl FnOnce(&mut Connection) -> AppResult<T>) -> AppResult<T> {
        let mut connection = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        work(&mut connection)
    }
}

fn migrate(connection: &mut Connection) -> anyhow::Result<()> {
    let version: usize = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    for (index, migration) in MIGRATIONS.iter().enumerate().skip(version) {
        let transaction = connection.transaction()?;
        transaction.execute_batch(migration)?;
        transaction.execute_batch(&format!("PRAGMA user_version = {}", index + 1))?;
        transaction.commit()?;
    }
    SqliteStorageProvider::<JsonCodec, &mut Connection>::new(connection)
        .run_migrations()
        .map_err(|error| anyhow::anyhow!("OpenMLS storage migration failed: {error}"))?;
    Ok(())
}

/// A setting stored in the database, or `None`.
pub fn setting(connection: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    connection.query_row("SELECT value FROM settings WHERE key = ?1", params![key], |row| row.get(0)).optional()
}

pub fn set_setting(connection: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}
