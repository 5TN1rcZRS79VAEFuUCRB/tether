//! `tether-server admin ...`: run on the server itself.

use clap::Subcommand;
use rand::RngCore;
use rusqlite::params;

use crate::{
    db::{Db, now_ms, set_setting, setting},
    error::AppError,
};

#[derive(Debug, Subcommand)]
pub enum Action {
    /// Stop an account from logging in or being found.
    Ban { username: String },
    /// Undo a ban.
    Unban { username: String },
    /// Delete an account and everything the server keeps for it.
    Delete { username: String },
    /// Make a one-time invite code (used while sign-ups are invite-only).
    Invite,
    /// Turn invite-only sign-ups on or off: `open` or `invite-only`.
    Signups { mode: String },
    /// Show counts of accounts, devices, groups and waiting messages.
    Stats,
}

pub fn run(db: &Db, action: Action) -> anyhow::Result<()> {
    db.with(|connection| {
        match action {
            Action::Ban { username } => {
                let changed = connection.execute("UPDATE users SET banned = 1 WHERE username = ?1", params![username])?;
                connection.execute(
                    "DELETE FROM sessions WHERE device_id IN
                     (SELECT d.device_id FROM devices d JOIN users u ON u.user_id = d.user_id WHERE u.username = ?1)",
                    params![username],
                )?;
                println!("{}", if changed > 0 { "banned" } else { "no such user" });
            }
            Action::Unban { username } => {
                let changed = connection.execute("UPDATE users SET banned = 0 WHERE username = ?1", params![username])?;
                println!("{}", if changed > 0 { "unbanned" } else { "no such user" });
            }
            Action::Delete { username } => {
                let changed = connection.execute("DELETE FROM users WHERE username = ?1", params![username])?;
                println!("{}", if changed > 0 { "deleted" } else { "no such user" });
            }
            Action::Invite => {
                let mut bytes = [0u8; 9];
                rand::thread_rng().fill_bytes(&mut bytes);
                let code = tether_proto::b64::encode(&bytes);
                connection.execute(
                    "INSERT INTO invites (code, created_at) VALUES (?1, ?2)",
                    params![code, now_ms()],
                )?;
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
