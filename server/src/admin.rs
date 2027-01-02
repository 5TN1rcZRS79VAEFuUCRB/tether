//! `tether-server admin ...`: run on the server itself.

use std::path::Path;

use clap::Subcommand;
use rand::seq::SliceRandom;
use rusqlite::{Connection, OptionalExtension, params};

use crate::{
    db::{Db, now_ms, set_setting, setting},
    ds::{self, Delivery, DeviceRef},
    error::{AppError, AppResult},
};

#[derive(Debug, Subcommand)]
pub enum Action {
    /// Stop an account from logging in or being found.
    Ban { username: String },
    /// Undo a ban.
    Unban { username: String },
    /// Delete an account and everything the server keeps for it.
    Delete { username: String },
    /// Show the reports people sent about others, oldest first.
    Reports,
    /// Remove a report that's been dealt with.
    Resolve { id: i64 },
    /// Make a one-time invite code (used while sign-ups are invite-only).
    Invite,
    /// Turn invite-only sign-ups on or off: `open` or `invite-only`.
    Signups { mode: String },
    /// Show counts of accounts, devices, groups and waiting messages.
    Stats,
    /// List the accounts made in the last `hours` (24 if left out), newest first.
    Recent { hours: Option<i64> },
}

/// What's left to do after an account's rows are gone.
pub struct Deleted {
    /// Files to delete from disk.
    pub blobs: Vec<String>,
    /// For the people it had conversations with.
    pub deliveries: Vec<Delivery>,
    /// Its devices, whose connections end.
    pub devices: Vec<String>,
    /// The conversations they were in, whose calls they leave.
    pub calls: Vec<(String, DeviceRef)>,
}

/// Delete an account: its devices leave every conversation (the other
/// members' apps finish the removal), and its files and queued items go.
/// `None` if there's no such user.
pub fn delete_account(connection: &mut Connection, username: &str) -> AppResult<Option<Deleted>> {
    let mut deliveries = Vec::new();
    let transaction = connection.transaction()?;
    let Some(user_id) = transaction
        .query_row("SELECT user_id FROM users WHERE username = ?1", params![username], |row| row.get::<_, String>(0))
        .optional()?
    else {
        return Ok(None);
    };
    let devices: Vec<String> = transaction
        .prepare("SELECT device_id FROM devices WHERE user_id = ?1")?
        .query_map(params![user_id], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    let mut calls = Vec::new();
    for device_id in &devices {
        let device = DeviceRef { user_id: user_id.clone(), device_id: device_id.clone() };
        let (groups, told) = ds::take_out(&transaction, &device)?;
        calls.extend(groups.into_iter().map(|group_id| (group_id, device.clone())));
        deliveries.extend(told);
        transaction.execute("DELETE FROM inbox WHERE device_id = ?1", params![device_id])?;
    }
    let blobs: Vec<String> = transaction
        .prepare("SELECT blob_id FROM blobs WHERE owner_user_id = ?1")?
        .query_map(params![user_id], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    transaction.execute("DELETE FROM blobs WHERE owner_user_id = ?1", params![user_id])?;
    transaction.execute("DELETE FROM blocks WHERE user_id = ?1 OR blocked_user_id = ?1", params![user_id])?;
    transaction.execute("DELETE FROM reached WHERE user_id = ?1 OR other_user_id = ?1", params![user_id])?;
    transaction.execute("DELETE FROM links WHERE approver_user_id = ?1", params![user_id])?;
    // Devices, sessions and key packages go with the user.
    transaction.execute("DELETE FROM users WHERE user_id = ?1", params![user_id])?;
    transaction.execute("DELETE FROM reports WHERE reporter_user_id = ?1", params![user_id])?;
    transaction.commit()?;
    // Its own devices were in those conversations too.
    deliveries.retain(|delivery| !devices.contains(&delivery.device_id));
    Ok(Some(Deleted { blobs, deliveries, devices, calls }))
}

/// Something like "k7f2-m9qd-x4tw": people read it out to each other, so
/// there's nothing in it that looks like something else. Nor are there vowels:
/// they would make words.
fn invite_code() -> String {
    let mut random = rand::thread_rng();
    let mut letter = || char::from(*b"23456789bcdfghjkmnpqrstvwxyz".choose(&mut random).expect("there are some"));
    [0; 3].map(|_| [0; 4].map(|_| letter()).iter().collect::<String>()).join("-")
}

/// A code as it's written above, however it was typed: phones like to begin
/// with a capital letter, and people leave the dashes out.
pub fn as_written(typed: &str) -> String {
    let letters: Vec<_> = typed.chars().filter(char::is_ascii_alphanumeric).collect();
    let parts: Vec<_> = letters.chunks(4).map(|part| part.iter().collect::<String>().to_lowercase()).collect();
    parts.join("-")
}

pub fn run(db: &Db, blob_dir: &Path, action: Action) -> anyhow::Result<()> {
    db.with(|connection| {
        match action {
            Action::Ban { username } => {
                let changed =
                    connection.execute("UPDATE users SET banned = 1 WHERE username = ?1", params![username])?;
                connection.execute(
                    "DELETE FROM sessions WHERE device_id IN
                     (SELECT d.device_id FROM devices d JOIN users u ON u.user_id = d.user_id WHERE u.username = ?1)",
                    params![username],
                )?;
                println!("{}", if changed > 0 { "banned" } else { "no such user" });
            }
            Action::Unban { username } => {
                let changed =
                    connection.execute("UPDATE users SET banned = 0 WHERE username = ?1", params![username])?;
                println!("{}", if changed > 0 { "unbanned" } else { "no such user" });
            }
            Action::Delete { username } => match delete_account(connection, &username)? {
                Some(deleted) => {
                    for blob in deleted.blobs {
                        let _ = std::fs::remove_file(blob_dir.join(blob));
                    }
                    println!("deleted");
                }
                None => println!("no such user"),
            },
            Action::Reports => {
                let mut reports = connection.prepare(
                    "SELECT id, reporter, reported, reason, messages, created_at / 1000 FROM reports ORDER BY id",
                )?;
                let mut rows = reports.query([])?;
                while let Some(row) = rows.next()? {
                    let (id, reporter, reported): (i64, String, String) = (row.get(0)?, row.get(1)?, row.get(2)?);
                    let (reason, messages, at): (String, String, i64) = (row.get(3)?, row.get(4)?, row.get(5)?);
                    // Escaped, so a report can't play tricks on the terminal.
                    println!("#{id} at {at}: {reporter} reported {reported}: {reason:?}");
                    for message in serde_json::from_str::<Vec<String>>(&messages).unwrap_or_default() {
                        println!("    {message:?}");
                    }
                }
            }
            Action::Resolve { id } => {
                let changed = connection.execute("DELETE FROM reports WHERE id = ?1", params![id])?;
                println!("{}", if changed > 0 { "resolved" } else { "no such report" });
            }
            Action::Invite => {
                let code = invite_code();
                connection
                    .execute("INSERT INTO invites (code, created_at) VALUES (?1, ?2)", params![code, now_ms()])?;
                println!("{code}");
            }
            Action::Signups { mode } => {
                let value = match mode.as_str() {
                    "open" => "false",
                    "invite-only" => "true",
                    _ => return Err(AppError::bad_request("bad_mode", "Use `open` or `invite-only`.")),
                };
                set_setting(connection, "invite_only", value)?;
                println!("sign-ups are now {mode}");
            }
            Action::Recent { hours } => {
                let since = now_ms() - hours.unwrap_or(24) * 3600 * 1000;
                let mut statement = connection.prepare(
                    "SELECT username, created_at, banned FROM users WHERE created_at > ?1 ORDER BY created_at DESC",
                )?;
                let rows = statement.query_map(params![since], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?, row.get::<_, bool>(2)?))
                })?;
                for row in rows {
                    let (username, created_at, banned) = row?;
                    println!("{created_at}\t{username}{}", if banned { "\t(banned)" } else { "" });
                }
            }
            Action::Stats => {
                let count = |table: &str| -> rusqlite::Result<i64> {
                    connection.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0))
                };
                println!("accounts: {}", count("users")?);
                println!("devices: {}", count("devices")?);
                println!("groups: {}", count("groups")?);
                println!("waiting inbox items: {}", count("inbox")?);
                println!("attachments: {}", count("blobs")?);
                println!(
                    "invite-only override: {}",
                    setting(connection, "invite_only")?.unwrap_or_else(|| "none".into())
                );
            }
        }
        Ok(())
    })
    .map_err(|error| anyhow::anyhow!(error.body.message))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_invite_code_can_be_read_out() {
        let code = invite_code();
        let parts: Vec<_> = code.split('-').collect();
        assert_eq!(parts.iter().map(|part| part.len()).collect::<Vec<_>>(), [4, 4, 4], "{code}");
        assert!(!code.contains(|letter| "01aeioul".contains(letter)) && code == code.to_lowercase(), "{code}");
        assert_ne!(code, invite_code());
    }

    #[test]
    fn a_code_is_known_however_its_typed() {
        for typed in ["k7f2-m9qd-x4tw", "K7F2 M9QD X4TW", "k7f2m9qdx4tw", " k7f2–m9qd–x4tw.\n"] {
            assert_eq!(as_written(typed), "k7f2-m9qd-x4tw", "{typed}");
        }
        assert_eq!(as_written(" -\n"), "");
    }
}
