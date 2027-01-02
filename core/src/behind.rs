//! Getting back into a group this device lost track of.
//!
//! Every change to a group (someone joins or leaves) makes new keys, worked
//! out from the ones before. A device that misses one change can't read
//! anything said there from then on, nor say anything itself, and can't make
//! up for it: versions before 0.2.50 could skip one while their database was
//! busy or the disk was full.
//!
//! Someone else in the group can: they take the device out and put it back,
//! as if it were new. It asks them to in another conversation it has with
//! them, or a new one. That's no way in for anybody else: whoever asks is
//! known by their own keys, and only a device that's in the group is put
//! back, checked like any new one, by the very device that took it out for
//! that. So whoever is taken out on purpose stays out, no matter who hears of
//! what first.

use std::collections::BTreeSet;

use openmls::prelude::*;
use openmls_traits::public_storage::PublicStorageProvider as _;
use rusqlite::{Connection, OptionalExtension, params};
use tether_proto::{self as proto, GroupStatus};

use crate::{
    client::Client,
    error::{Error, Result},
    groups::{cant_be_reached, group_devices, group_id_from_hex, load_group, member_ids},
    payload::{Body, Envelope},
    provider::Provider,
    todo::{self, Task, Todo},
    views::{ConversationKind, Event},
};

/// How long to give the others before asking again.
const ASK_AGAIN_MS: i64 = 6 * 60 * 60 * 1000;
/// How `Task::Behind` says since when it's trying to ask; once it has, it's
/// just the time.
const TRIED: &str = "trying ";
/// How it says when it last found nobody to ask.
const ALONE: &str = "alone ";
/// How `Task::PutBack` says that this device is taking it out.
const TAKING: &str = "taking ";
/// After asking, how long being out of the group can mean being put back.
const SOON_MS: i64 = 10 * 60 * 1000;
/// How long someone who's taken out counts as about to be put back.
const RETURNING_MS: i64 = 24 * 60 * 60 * 1000;
/// How often a device is put back into a group with less than a day between:
/// a broken one mustn't keep everybody busy.
const TIMES: i64 = 10;
/// In how many conversations to ask at most.
const ASK_IN: usize = 5;

/// Whether this device lost track of a group, or may have: then it asks the
/// server first.
pub(crate) fn is_behind(connection: &Connection, group_id: &str) -> Result<bool> {
    todo::is_there(connection, Task::Behind, group_id, "")
}

/// What to say in a conversation this device lost track of for certain.
pub(crate) fn warning(connection: &Connection, group_id: &str, kind: ConversationKind) -> Result<Option<String>> {
    let lost = todo::list(connection, &[Task::Behind], Some(group_id))?.pop();
    Ok(lost.and_then(|lost| match lost.detail.strip_prefix(ALONE) {
        Some(_) if kind == ConversationKind::Group => Some(
            "This device missed something in this chat, and can't read what's new. Someone here has to remove you \
             and add you again."
                .into(),
        ),
        None if lost.detail.parse::<i64>().is_err() => None,
        _ => Some(
            "This device missed something in this chat, and can't read what's new until it's added again. That \
             happens by itself once someone else here is online."
                .into(),
        ),
    }))
}

/// What it can't read, though it was said while the group was as it is here.
/// Then it's another group by now for this device than for the others, or for
/// whoever said it.
pub(crate) const UNREADABLE: &str = "the message can't be read with the group's keys";

/// It may have, going by a message from after a change that never came, say.
pub(crate) fn lost_track(connection: &Connection, group_id: &str) -> Result<()> {
    if !is_behind(connection, group_id)? {
        tracing::warn!(group = %group_id, "this device may have missed a change to a group");
        todo::for_group(connection, Task::Behind, group_id)?;
    }
    Ok(())
}

/// It's back in. Returns whether it was behind.
pub(crate) fn back_in(connection: &Connection, group_id: &str) -> Result<bool> {
    // What it noted about the others may be from another way it went.
    connection.execute("DELETE FROM came WHERE group_id = ?1", params![group_id])?;
    connection.execute("DELETE FROM gone WHERE group_id = ?1", params![group_id])?;
    // Nor does it know what became of them meanwhile.
    for todo in todo::list(connection, &[Task::AddBack], Some(group_id))? {
        if !todo.detail.is_empty() {
            todo::done(connection, &todo)?;
        }
    }
    todo::forget(connection, Task::Behind, group_id, "")
}

/// This device came in: whoever was there before it isn't noted one by one.
pub(crate) fn came_in(connection: &Connection, group: &MlsGroup, own: (&str, &str), at: i64) -> Result<()> {
    connection.execute(
        "INSERT OR REPLACE INTO came (group_id, user_id, device_id, epoch, at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![hex::encode(group.group_id().as_slice()), own.0, own.1, group.epoch().as_u64() as i64, at],
    )?;
    Ok(())
}

/// Someone was let in here: maybe there's someone to ask now.
pub(crate) fn may_ask(connection: &Connection, group_id: &str) -> Result<()> {
    for lost in todo::list(connection, &[Task::Behind], Some(group_id))? {
        if lost.detail.starts_with(ALONE) {
            todo::keep_detail(connection, &lost, "")?;
        }
    }
    Ok(())
}

/// How a device came into a group, as far as this one knows.
struct Came {
    /// The group's epoch from then on.
    epoch: u64,
    at: i64,
    /// How many times, with less than a day between.
    times: i64,
}

fn came(connection: &Connection, group_id: &str, user_id: &str, device_id: &str) -> Result<Option<Came>> {
    Ok(connection
        .query_row(
            "SELECT epoch, at, times FROM came WHERE group_id = ?1 AND user_id = ?2 AND device_id = ?3",
            params![group_id, user_id, device_id],
            |row| Ok(Came { epoch: row.get::<_, i64>(0)? as u64, at: row.get(1)?, times: row.get(2)? }),
        )
        .optional()?)
}

/// Since when a device has been in a group without a break: as long as this
/// one can be sure of.
pub(crate) fn in_since(
    connection: &Connection,
    group_id: &str,
    device: (&str, &str),
    own: (&str, &str),
) -> Result<i64> {
    // Who isn't noted was there before this device was, or before it noted that.
    for (user, device) in [device, own] {
        if let Some(came) = came(connection, group_id, user, device)?.filter(|came| came.at > 0) {
            return Ok(came.at);
        }
    }
    let noting = "SELECT CAST(value AS INTEGER) FROM preferences WHERE name = 'came_since'";
    Ok(connection.query_row(noting, [], |row| row.get(0))?)
}

fn named(user_id: &str, device_id: &str) -> String {
    format!("{user_id}:{device_id}")
}

/// Where a device is in a group, and the key it's there with.
fn leaf_of(group: &MlsGroup, user_id: &str, device_id: &str) -> Option<(LeafNodeIndex, String)> {
    group
        .members()
        .find(|member| {
            BasicCredential::try_from(member.credential.clone())
                .ok()
                .and_then(|credential| proto::parse_credential_identity(credential.identity()))
                .is_some_and(|(user, device)| user == user_id && device == device_id)
        })
        .map(|member| (member.index, hex::encode(member.encryption_key)))
}

/// Someone's device (maybe another of this account's) asks to be put back
/// into a group. It's stuck at `epoch`.
pub(crate) fn asked(
    provider: &Provider,
    connection: &Connection,
    group_id: &str,
    (sender, device_id): (&str, &str),
    epoch: u64,
    at: i64,
) -> Result<()> {
    if let Some(came) = came(connection, group_id, sender, device_id)? {
        // It asks in more than one conversation, and has been put back by
        // now. Later on, that didn't work out: what let it in got lost, say.
        if came.epoch > epoch && at < came.at + SOON_MS {
            return Ok(());
        }
        if came.times >= TIMES && at < came.at + RETURNING_MS {
            tracing::warn!(group = %group_id, device = %device_id, "put back too often already");
            return Ok(());
        }
    }
    let Ok(group) = load_group(provider, group_id) else { return Ok(()) };
    // One that isn't there was taken out: to be put back by whoever did it,
    // or for good.
    let Some((_, key)) = leaf_of(&group, sender, device_id).filter(|_| group.is_active()) else { return Ok(()) };
    let device = named(sender, device_id);
    todo::forget(connection, Task::Returning, group_id, &device)?;
    todo::add(connection, Task::Returning, group_id, &device, &at.to_string())?;
    // As it's there now: once someone has done it, it's there anew.
    let taking = format!("{TAKING}{key}");
    let before = todo::list(connection, &[Task::PutBack], Some(group_id))?;
    if before.iter().any(|todo| todo.about == device && todo.detail == taking) {
        return Ok(());
    }
    todo::forget(connection, Task::PutBack, group_id, &device)?;
    todo::add(connection, Task::PutBack, group_id, &device, &key)
}

/// Whether a device asked for it lately enough to be put back.
fn is_returning(connection: &Connection, group_id: &str, device: &str, now: i64) -> Result<bool> {
    Ok(todo::list(connection, &[Task::Returning], Some(group_id))?
        .iter()
        .any(|todo| todo.about == device && now - todo.detail.parse::<i64>().unwrap_or_default() < RETURNING_MS))
}

/// Someone is to be taken out on purpose: then nothing of theirs is put back.
pub(crate) fn is_to_stay_out(connection: &Connection, group_id: &str, user_id: &str) -> Result<()> {
    for todo in todo::list(connection, &[Task::Returning, Task::PutBack, Task::AddBack], Some(group_id))? {
        if todo.about.split(':').next() == Some(user_id) {
            todo::done(connection, &todo)?;
        }
    }
    crate::missed::out(connection, group_id, user_id)
}

/// Those this device's own change, not made yet, takes out to put them back.
pub(crate) fn being_taken(connection: &Connection, group: &MlsGroup) -> Result<Vec<Todo>> {
    let group_id = &hex::encode(group.group_id().as_slice());
    let mut taking = todo::list(connection, &[Task::PutBack], Some(group_id))?;
    taking.retain(|todo| {
        let key = todo.about.split_once(':').and_then(|(user, device)| leaf_of(group, user, device));
        key.is_some_and(|(_, key)| todo.detail.strip_prefix(TAKING) == Some(key.as_str()))
    });
    Ok(taking)
}

/// It has been made: putting back those it took out is up to this device now,
/// and nobody else.
pub(crate) fn took_out(connection: &Connection, group: &MlsGroup, taken: Vec<Todo>) -> Result<()> {
    for todo in taken {
        let Some((user, device)) = todo.about.split_once(':') else { continue };
        if leaf_of(group, user, device).is_none() {
            todo::add(connection, Task::AddBack, &todo.group_id, user, device)?;
            todo::done(connection, &todo)?;
        }
    }
    Ok(())
}

/// A conversation that was begun only to ask in, on either side, shows once
/// somebody writes there: until then it's like a new one that hasn't got
/// anywhere.
pub(crate) fn hide_if_empty(provider: &Provider, connection: &Connection, id: &str, me: &str) -> Result<()> {
    if let [peer] = &member_ids(provider, connection, id).into_iter().filter(|user| user != me).collect::<Vec<_>>()[..]
    {
        connection.execute(
            "UPDATE conversations SET dm_peer = ?2 WHERE group_id = ?1 AND kind = 'dm' AND merged_into IS NULL
             AND NOT EXISTS (SELECT 1 FROM messages WHERE messages.group_id = conversations.group_id)",
            params![id, peer],
        )?;
    }
    Ok(())
}

/// Who came and who went with a change to a group, as far as it's news: not
/// those whose device is only taken out to be put back. Nor those whose devices
/// are gone from their account: whether they left is looked up first.
pub(crate) fn came_and_went(
    connection: &Connection,
    group: &MlsGroup,
    before: &[(String, String)],
    at: i64,
) -> Result<(BTreeSet<String>, BTreeSet<String>)> {
    let group_id = &hex::encode(group.group_id().as_slice());
    let after = &group_devices(group);
    let returning = todo::list(connection, &[Task::Returning], Some(group_id))?;
    for (user, device) in after.iter().filter(|device| !before.contains(device)) {
        // Not before it asked, which is by the server's clock: this device's
        // may be slow.
        let asked = returning.iter().filter(|todo| todo.about == named(user, device));
        let at = asked.filter_map(|todo| todo.detail.parse().ok()).fold(at, i64::max);
        connection.execute(
            "INSERT INTO came (group_id, user_id, device_id, epoch, at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (group_id, user_id, device_id) DO UPDATE SET
                 epoch = excluded.epoch, at = excluded.at,
                 times = CASE WHEN excluded.at - at < ?6 THEN times + 1 ELSE 1 END",
            params![group_id, user, device, group.epoch().as_u64() as i64, at, RETURNING_MS],
        )?;
    }
    for (user, device) in before.iter().filter(|device| !after.contains(device)) {
        if returning.iter().all(|todo| todo.about != named(user, device)) {
            crate::missed::taken_out(connection, group_id, user, device)?;
        }
    }
    let users = |devices: &[(String, String)]| devices.iter().map(|(user, _)| user.clone()).collect::<BTreeSet<_>>();
    let (were, are) = (users(before), users(after));
    let mut came: BTreeSet<String> = are.difference(&were).cloned().collect();
    let mut went: BTreeSet<String> = were.difference(&are).cloned().collect();
    // Nobody is left there of whose other devices one was to be put back:
    // they were taken out on purpose.
    for todo in todo::list(connection, &[Task::AddBack], Some(group_id))? {
        if !todo.detail.is_empty() && went.contains(&todo.about) {
            todo::done(connection, &todo)?;
        }
    }
    for todo in returning {
        let late = at - todo.detail.parse::<i64>().unwrap_or_default() > RETURNING_MS;
        let there = |devices: &[(String, String)]| devices.iter().any(|(user, id)| named(user, id) == todo.about);
        if !late && there(before) != there(after) {
            let user = todo.about.split(':').next().unwrap_or_default();
            came.remove(user);
            went.remove(user);
        }
        if late || (there(after) && !there(before)) {
            todo::done(connection, &todo)?;
        }
    }
    for user in went.clone() {
        if crate::missed::only_gone(connection, group_id, &user)? {
            todo::add(connection, Task::Left, group_id, &user, &at.to_string())?;
            went.remove(&user);
        }
    }
    Ok((came, went))
}

impl Client {
    pub(crate) fn is_behind(&self, group_id: &str) -> Result<bool> {
        is_behind(&self.db(), group_id)
    }

    /// Take a device out of a group that asked for it, and put it back.
    /// Caller holds the op lock.
    pub(crate) async fn put_back(&self, todo: &Todo) -> Result<()> {
        let id = &todo.group_id;
        let Some((user, device)) = todo.about.split_once(':') else { return Ok(()) };
        let key = todo.detail.strip_prefix(TAKING).unwrap_or(&todo.detail);
        let leaf = |group: &MlsGroup| {
            let (leaf, there) = leaf_of(group, user, device)?;
            (group.is_active() && there == key).then_some(leaf)
        };
        self.settle_pending_commit(id).await?;
        let there = {
            let connection = self.db();
            leaf(&load_group(&Provider::new(self.crypto(), &connection), id)?).is_some()
        };
        if !there {
            // Somebody else has seen to it.
            return Ok(());
        }
        // What it needs to be put back comes first: it's worse off out of the
        // group than behind in it.
        self.refresh_user(user).await?;
        let key_packages = self.claim(&[user.to_owned()], &[device.to_owned()]).await?;
        if key_packages.is_empty() {
            tracing::warn!(group = %id, device = %device, "it can't be put back, so it isn't taken out either");
            return Ok(());
        }
        todo::keep_detail(&self.db(), todo, &format!("{TAKING}{key}"))?;
        let taken = self
            .commit_with_retry(id, |group, provider, signer| {
                let Some(leaf) = leaf(group) else { return Ok(None) };
                let (commit, welcome, _) = group.remove_members(provider, signer, &[leaf]).map_err(Error::crypto)?;
                Ok(Some((commit, welcome)))
            })
            .await?;
        if taken { self.add_back_with(id, user, device, key_packages).await } else { Ok(()) }
    }

    /// Put back a device that this one took out for that, unless something
    /// came of it meanwhile. Caller holds the op lock.
    pub(crate) async fn finish_putting_back(&self, group_id: &str, user: &str, device: &str) -> Result<()> {
        self.settle_pending_commit(group_id).await?;
        let (back, returning) = {
            let connection = self.db();
            let group = load_group(&Provider::new(self.crypto(), &connection), group_id)?;
            let returning = is_returning(&connection, group_id, &named(user, device), crate::now_ms())?;
            (leaf_of(&group, user, device).is_some(), returning)
        };
        if back {
            return self.tell_whats_new(group_id, user);
        }
        if !returning {
            return Ok(());
        }
        self.refresh_user(user).await?;
        let key_packages = self.claim(&[user.to_owned()], &[device.to_owned()]).await?;
        if key_packages.is_empty() {
            return Err(cant_be_reached(user));
        }
        self.add_back_with(group_id, user, device, key_packages).await
    }

    async fn add_back_with(&self, group_id: &str, user: &str, device: &str, with: Vec<KeyPackage>) -> Result<()> {
        // Unless it was taken out for good between the two.
        let still = |connection: &Connection| -> Result<bool> {
            let todo = todo::list(connection, &[Task::AddBack], Some(group_id))?;
            Ok(todo.iter().any(|todo| todo.about == user && todo.detail == device))
        };
        if self.add_claimed(group_id, &with, still).await? {
            self.tell_whats_new(group_id, user)?;
        }
        let connection = self.db();
        for todo in todo::list(&connection, &[Task::AddBack], Some(group_id))? {
            if todo.about == user && todo.detail == device {
                todo::done(&connection, &todo)?;
            }
        }
        Ok(())
    }

    /// For a device that's back in a group.
    fn tell_whats_new(&self, group_id: &str, user: &str) -> Result<()> {
        todo::for_group(&self.db(), Task::Meta, group_id)?;
        if user == self.account().user_id {
            // What it missed, it can only get from there.
            self.backup_soon()?;
        }
        Ok(())
    }

    /// Ask to be put back into the groups this device lost track of. Once
    /// everything waiting is in; caller holds the op lock.
    pub(crate) async fn get_back_in(&self) -> Result<()> {
        let mut result = Ok(());
        let lost = todo::list(&self.db(), &[Task::Behind], None)?;
        for lost in lost {
            let got_in = self.get_back_into(&lost).await;
            result = result.and(self.bear_with(&lost, got_in)?);
        }
        result
    }

    /// One group in which that went wrong doesn't keep this device from the
    /// others. Returns what it's worth trying again for, and fails if it's no
    /// use to go on.
    fn bear_with(&self, lost: &Todo, result: Result<()>) -> Result<Result<()>> {
        match result {
            Ok(()) => Ok(Ok(())),
            Err(error @ (Error::Network(_) | Error::StorageUnavailable(_))) => Err(error),
            Err(error) if error.is_temporary() => Ok(Err(error)),
            // This device doesn't have that group.
            Err(Error::NotFound(_)) => todo::done(&self.db(), lost).map(Ok),
            Err(error) => {
                tracing::warn!(group = %lost.group_id, "couldn't get back into a group: {error}");
                Ok(Ok(()))
            }
        }
    }

    async fn get_back_into(&self, lost: &Todo) -> Result<()> {
        let id = &lost.group_id;
        let looked: i64 = lost.detail.strip_prefix(ALONE).unwrap_or(&lost.detail).parse().unwrap_or_default();
        if crate::now_ms() - looked < ASK_AGAIN_MS {
            return Ok(());
        }
        // It may have asked, but never got to hear whether that went out.
        let tried: i64 = lost.detail.strip_prefix(TRIED).and_then(|at| at.parse().ok()).unwrap_or_default();
        let there = match self.really_behind(id).await {
            Ok(Some(there)) => there,
            Ok(None) => {
                todo::done(&self.db(), lost)?;
                // What waited for this can go on.
                self.inner.outbox.notify_one();
                self.inner.news.notify_one();
                return Ok(());
            }
            // This device was taken out meanwhile, or all of the account.
            Err(Error::Server { status: 403 | 404, .. }) => {
                // Or it's just about to be put back.
                if crate::now_ms() - tried > SOON_MS {
                    self.is_out_of(id)?;
                }
                return Ok(());
            }
            Err(error) => return Err(error),
        };
        let asked = if self.wants_in(id)? {
            todo::keep_detail(&self.db(), lost, &format!("{TRIED}{}", crate::now_ms()))?;
            self.ask_to_be_put_back(id, there).await?
        } else {
            false
        };
        let alone = if asked { "" } else { ALONE };
        todo::keep_detail(&self.db(), lost, &format!("{alone}{}", crate::now_ms()))?;
        self.emit(Event::ConversationsChanged);
        Ok(())
    }

    /// Not into a request; and into one that was left only to be able to say
    /// so.
    fn wants_in(&self, group_id: &str) -> Result<bool> {
        let connection = self.db();
        Ok(todo::is_there(&connection, Task::Leave, group_id, "")?
            || connection.query_row(
                "SELECT EXISTS (SELECT 1 FROM conversations WHERE group_id = ?1 AND state = 'active')",
                params![group_id],
                |row| row.get::<_, bool>(0),
            )?)
    }

    /// How many changes to a group this device knows of, and which.
    fn changes_here(&self, group_id: &str) -> Result<(u64, String)> {
        let connection = self.db();
        let provider = Provider::new(self.crypto(), &connection);
        let id = group_id_from_hex(group_id)?;
        let context: Option<GroupContext> = provider.storage().group_context(&id).map_err(Error::crypto)?;
        let context = context.ok_or_else(|| Error::NotFound("That conversation".into()))?;
        Ok((context.epoch().as_u64(), hex::encode(context.confirmed_transcript_hash())))
    }

    /// Whether the group has moved on in a way that nothing waiting here
    /// makes up for: then, how it is by now.
    async fn really_behind(&self, group_id: &str) -> Result<Option<GroupStatus>> {
        loop {
            let here = self.changes_here(group_id)?;
            let there: GroupStatus = self.api().get(&format!("/v1/groups/{group_id}")).await?;
            if there.epoch <= here.0 {
                // As far as the others, but maybe another way.
                let other = there.epoch == here.0 && there.changes.as_ref().is_some_and(|changes| *changes != here.1);
                return Ok(other.then_some(there));
            }
            // It may just have changed.
            self.sync_inbox_locked().await?;
            if self.changes_here(group_id)? == here {
                return Ok(Some(there));
            }
        }
    }

    /// Whether a device that may have lost track of a group has, going by the
    /// server. Caller holds the op lock.
    pub(crate) async fn still_behind(&self, group_id: &str) -> Result<bool> {
        let Some(lost) = todo::list(&self.db(), &[Task::Behind], Some(group_id))?.pop() else { return Ok(false) };
        // It knows, and has asked to be put back.
        if !lost.detail.is_empty() {
            return Ok(true);
        }
        match self.really_behind(group_id).await {
            Ok(None) => {
                todo::done(&self.db(), &lost)?;
                Ok(false)
            }
            // The next sync sees to it: see `get_back_in`.
            Ok(Some(_)) | Err(Error::Server { status: 403 | 404, .. }) => Ok(true),
            Err(error) => Err(error),
        }
    }

    /// `still_behind`, before saying or changing something there, which has
    /// to wait then.
    pub(crate) async fn check_not_behind(&self, group_id: &str) -> Result<()> {
        if !self.still_behind(group_id).await? {
            return Ok(());
        }
        // Only if nothing was done about it yet: this isn't news otherwise.
        if todo::list(&self.db(), &[Task::Behind], Some(group_id))?.iter().any(|lost| lost.detail.is_empty()) {
            self.inner.news.notify_one();
        }
        Err(Error::Behind)
    }

    /// The groups this device may have lost track of but hasn't: what's to be
    /// done in them can be.
    pub(crate) async fn clear_doubts(&self) -> Result<()> {
        let mut result = Ok(());
        let lost = todo::list(&self.db(), &[Task::Behind], None)?;
        for lost in lost.into_iter().filter(|lost| lost.detail.is_empty()) {
            let behind = self.still_behind(&lost.group_id).await;
            result = result.and(self.bear_with(&lost, behind.map(drop))?);
        }
        result
    }

    /// The server says this device is in a group no longer.
    pub(crate) fn is_out_of(&self, group_id: &str) -> Result<()> {
        let mut events = vec![Event::ConversationsChanged];
        {
            let mut connection = self.db();
            let transaction = connection.transaction()?;
            crate::sync::leave_behind(&transaction, group_id)?;
            let text = "You're no longer in this conversation.".into();
            crate::sync::add_notice(&transaction, group_id, text, None, &mut events)?;
            transaction.commit()?;
        }
        // Whatever waits to be sent there won't be.
        self.inner.outbox.notify_one();
        events.into_iter().for_each(|event| self.emit(event));
        Ok(())
    }

    /// Ask the others in a group, by what the server says (`there`). Returns
    /// whether anyone was asked.
    async fn ask_to_be_put_back(&self, group_id: &str, there: GroupStatus) -> Result<bool> {
        let me = self.account().user_id.clone();
        let request = Body::Behind {
            group_id: group_id.to_owned(),
            device_id: self.account().device_id.clone(),
            epoch: self.changes_here(group_id)?.0,
        };
        let others: BTreeSet<String> = {
            let connection = self.db();
            // Older servers don't say.
            let members = there.members.unwrap_or_else(|| {
                member_ids(&Provider::new(self.crypto(), &connection), &connection, group_id).into_iter().collect()
            });
            members.into_iter().filter(|user| *user != me).collect()
        };
        let (conversations, unasked) = self.shared_with(group_id, &others)?;
        let mut asked = false;
        for conversation in conversations {
            match self.send_envelope(&conversation, &Envelope::new(request.clone()), false).await {
                Ok(_) => asked = true,
                Err(error @ (Error::Network(_) | Error::StorageUnavailable(_))) => return Err(error),
                Err(error) => tracing::info!("couldn't ask there: {error}"),
            }
        }
        // At least one of them, not only this account's other devices, which
        // may have missed the same.
        if asked && (others.is_empty() || unasked.len() < others.len()) {
            return Ok(true);
        }
        // There's no other conversation with anyone in it: start one. It's
        // shown as one with the one there is, if it's direct (see merge.rs).
        let known: Vec<String> = {
            let connection = self.db();
            let mut contact =
                connection.prepare_cached("SELECT 1 FROM users WHERE user_id = ?1 AND contact = 1 AND blocked = 0")?;
            let mut known = Vec::new();
            for user in unasked {
                if contact.exists(params![user])? {
                    known.push(user);
                }
            }
            known
        };
        for user in known.into_iter().take(ASK_IN) {
            let asking = async {
                let id = match self.unfinished_dms(&user)?.into_iter().find(|id| id != group_id) {
                    Some(id) => id,
                    None => self.new_dm(&user).await?,
                };
                self.finish_dm(&id).await?;
                self.send_envelope(&id, &Envelope::new(request.clone()), false).await?;
                let connection = self.db();
                hide_if_empty(&Provider::new(self.crypto(), &connection), &connection, &id, &me)
            };
            match asking.await {
                Ok(()) => asked = true,
                Err(error) if error.is_temporary() => return Err(error),
                Err(error) => tracing::info!("couldn't start a conversation to ask in: {error}"),
            }
        }
        Ok(asked)
    }

    /// Other conversations with people from a group, and this account's other
    /// devices, that this device can write in: as few as reach them all. And
    /// whom they don't reach.
    fn shared_with(&self, group_id: &str, others: &BTreeSet<String>) -> Result<(Vec<String>, BTreeSet<String>)> {
        let connection = self.db();
        let provider = Provider::new(self.crypto(), &connection);
        let me = &self.account().user_id;
        let mut missing = others.clone();
        missing.insert(me.clone());
        let ids: Vec<String> = connection
            .prepare(
                "SELECT group_id FROM conversations WHERE state = 'active' AND kind != 'pending' AND group_id != ?1
                 ORDER BY kind = 'dm' DESC, last_activity DESC",
            )?
            .query_map(params![group_id], |row| row.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        let mut found = Vec::new();
        for id in ids {
            if missing.is_empty() || found.len() == ASK_IN {
                break;
            }
            let Ok(group) = load_group(&provider, &id) else { continue };
            if !group.is_active() || is_behind(&connection, &id)? {
                continue;
            }
            let there: Vec<String> = group_devices(&group)
                .into_iter()
                .filter(|(_, device)| *device != self.account().device_id)
                .map(|(user, _)| user)
                .collect();
            let before = missing.len();
            missing.retain(|user| !there.contains(user));
            if missing.len() < before {
                found.push(id);
            }
        }
        missing.remove(me);
        Ok((found, missing))
    }
}
