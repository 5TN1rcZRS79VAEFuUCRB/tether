//! One conversation per person. Before 0.2.5 a device whose live connection
//! had quietly died never heard that another device of the same account
//! talked to someone, and could start a second direct conversation with
//! them. Every device in both then shows them as one: the duplicate's
//! messages move into the other, it leaves the list, and anything still
//! sent in it shows up in the one that's kept.
//!
//! Calls belong to the encrypted group they were started in (their key
//! comes from it), so a call from a merged conversation remembers its
//! group: joining it, its key and ending it all use that group.

use std::collections::BTreeMap;

use rusqlite::{Connection, OptionalExtension, params};

use crate::{
    Result,
    groups::{load_group, member_ids},
    provider::Provider,
    todo::{self, Task},
};

/// Where a conversation's messages show: itself, or the conversation it
/// was merged into.
pub(crate) fn shown_in(connection: &Connection, group_id: &str) -> Result<String> {
    let merged: Option<String> = connection
        .query_row("SELECT merged_into FROM conversations WHERE group_id = ?1", params![group_id], |row| row.get(0))
        .optional()?
        .flatten();
    Ok(merged.unwrap_or_else(|| group_id.to_owned()))
}

/// Whether the conversation was merged into another.
pub(crate) fn is_merged(connection: &Connection, group_id: &str) -> Result<bool> {
    Ok(shown_in(connection, group_id)? != group_id)
}

/// The group call `call_id`, shown in `conversation_id`, belongs to.
pub(crate) fn call_group(connection: &Connection, conversation_id: &str, call_id: &str) -> Result<String> {
    let group: Option<String> = connection
        .query_row("SELECT group_id FROM call_groups WHERE call_id = ?1", params![call_id], |row| row.get(0))
        .optional()?;
    Ok(group.unwrap_or_else(|| conversation_id.to_owned()))
}

/// Remember that call `call_id` belongs to `group_id`, though it shows in
/// another conversation.
pub(crate) fn remember_call(connection: &Connection, call_id: &str, group_id: &str) -> Result<()> {
    connection.execute(
        "INSERT OR REPLACE INTO call_groups (call_id, group_id) VALUES (?1, ?2)",
        params![call_id, group_id],
    )?;
    Ok(())
}

/// Someone you know is in it, so it's no request: they may have become a
/// contact after it came, maybe on another device. Without this, one device
/// would go on asking about what the others have long let in. Returns whether
/// there was one.
pub(crate) fn let_contacts_in(provider: &Provider, connection: &Connection, me: &str) -> Result<bool> {
    let requests: Vec<String> = connection
        .prepare_cached("SELECT group_id FROM conversations WHERE state = 'request' AND merged_into IS NULL")?
        .query_map([], |row| row.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    let mut known =
        connection.prepare_cached("SELECT 1 FROM users WHERE user_id = ?1 AND contact = 1 AND blocked = 0")?;
    let mut any = false;
    for id in requests {
        for user in member_ids(provider, connection, &id).iter().filter(|user| *user != me) {
            if known.exists(params![user])? {
                connection.execute("UPDATE conversations SET state = 'active' WHERE group_id = ?1", params![id])?;
                todo::for_group(connection, Task::Profile, &id)?;
                any = true;
                break;
            }
        }
    }
    Ok(any)
}

/// Merge direct conversations with the same person. Only once this device
/// is in all of them, so every device keeps the same one (the lowest id)
/// and can send there. Returns whether anything was merged.
pub(crate) fn merge_duplicate_dms(provider: &Provider, connection: &Connection, me: &str) -> Result<bool> {
    let ids: Vec<String> = connection
        .prepare(
            "SELECT group_id FROM conversations
             WHERE kind = 'dm' AND state IN ('active', 'request') AND merged_into IS NULL ORDER BY group_id",
        )?
        .query_map([], |row| row.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    let mut by_person: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for id in ids {
        let others: Vec<String> = member_ids(provider, connection, &id).into_iter().filter(|user| user != me).collect();
        if let [person] = others.as_slice() {
            by_person.entry(person.clone()).or_default().push(id);
        }
    }
    let mut merged = false;
    for ids in by_person.into_values() {
        if ids.len() < 2 || ids.iter().any(|id| load_group(provider, id).is_err()) {
            continue;
        }
        let (keep, duplicates) = ids.split_first().expect("two or more");
        for duplicate in duplicates {
            merge(connection, keep, duplicate)?;
            tracing::info!(%keep, %duplicate, "merged a second conversation with the same person");
            merged = true;
        }
    }
    Ok(merged)
}

fn merge(connection: &Connection, keep: &str, duplicate: &str) -> Result<()> {
    // As a part of the one that's going on, if there is one.
    if !connection.is_autocommit() {
        return merge_in(connection, keep, duplicate);
    }
    let transaction = connection.unchecked_transaction()?;
    merge_in(&transaction, keep, duplicate)?;
    transaction.commit()?;
    Ok(())
}

fn merge_in(transaction: &Connection, keep: &str, duplicate: &str) -> Result<()> {
    // Calls keep their own group.
    transaction.execute(
        "INSERT OR IGNORE INTO call_groups (call_id, group_id)
         SELECT json_extract(body, '$.call_id'), group_id FROM messages
         WHERE group_id = ?1 AND json_extract(body, '$.type') = 'call'",
        params![duplicate],
    )?;
    transaction.execute("UPDATE OR IGNORE messages SET group_id = ?1 WHERE group_id = ?2", params![keep, duplicate])?;
    transaction.execute("DELETE FROM messages WHERE group_id = ?1", params![duplicate])?;
    transaction
        .execute("UPDATE OR IGNORE reactions SET group_id = ?1 WHERE group_id = ?2", params![keep, duplicate])?;
    transaction.execute("DELETE FROM reactions WHERE group_id = ?1", params![duplicate])?;
    transaction.execute(
        "INSERT INTO read_marks (group_id, user_id, until)
         SELECT ?1, user_id, until FROM read_marks WHERE group_id = ?2 AND true
         ON CONFLICT (group_id, user_id) DO UPDATE SET until = MAX(until, excluded.until)",
        params![keep, duplicate],
    )?;
    transaction.execute("DELETE FROM read_marks WHERE group_id = ?1", params![duplicate])?;
    transaction.execute("UPDATE OR IGNORE drafts SET group_id = ?1 WHERE group_id = ?2", params![keep, duplicate])?;
    transaction.execute("DELETE FROM drafts WHERE group_id = ?1", params![duplicate])?;
    transaction.execute(
        "UPDATE conversations SET
            state = CASE WHEN 'active' IN (state, (SELECT state FROM conversations WHERE group_id = ?2))
                    THEN 'active' ELSE state END,
            unread = unread + (SELECT unread FROM conversations WHERE group_id = ?2),
            marked = MAX(marked, (SELECT marked FROM conversations WHERE group_id = ?2)),
            last_activity = MAX(last_activity, (SELECT last_activity FROM conversations WHERE group_id = ?2)),
            read_sent = MAX(read_sent, (SELECT read_sent FROM conversations WHERE group_id = ?2)),
            pinned = MAX(pinned, (SELECT pinned FROM conversations WHERE group_id = ?2)),
            muted_until = CASE WHEN muted THEN muted_until ELSE (SELECT muted_until FROM conversations WHERE group_id = ?2) END,
            muted = MAX(muted, (SELECT muted FROM conversations WHERE group_id = ?2))
         WHERE group_id = ?1",
        params![keep, duplicate],
    )?;
    // With what was merged into that one before.
    transaction.execute(
        "UPDATE conversations SET merged_into = ?1, unread = 0 WHERE group_id = ?2 OR merged_into = ?2",
        params![keep, duplicate],
    )?;
    Ok(())
}
