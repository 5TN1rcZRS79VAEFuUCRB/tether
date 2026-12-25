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
//! known by their own keys, and only devices of people who are in the group
//! are put back, each checked like any new one.

use std::collections::BTreeSet;

use openmls::prelude::*;
use openmls_traits::public_storage::PublicStorageProvider as _;
use rusqlite::{Connection, OptionalExtension, params};
use tether_proto::{self as proto, GroupStatus};

use crate::{
    client::Client,
    error::{Error, Result},
    groups::{group_devices, group_id_from_hex, load_group, member_ids},
    payload::{Body, Envelope},
    provider::Provider,
    todo::{self, Task},
    views::{ConversationKind, Event},
};

/// How long to give the others before asking again.
const ASK_AGAIN_MS: i64 = 6 * 60 * 60 * 1000;
/// How `Task::Behind` says since when it's trying to ask; once it has, it's
/// just the time.
const TRIED: &str = "trying ";
/// After asking, how long being out of the group can mean being put back.
const SOON_MS: i64 = 10 * 60 * 1000;
/// How long someone who's taken out counts as about to be put back.
const RETURNING_MS: i64 = 24 * 60 * 60 * 1000;
/// In how many conversations to ask at most.
const ASK_IN: usize = 5;

/// Whether this device lost track of a group, or may have: then it asks the
/// server first.
pub(crate) fn is_behind(connection: &Connection, group_id: &str) -> Result<bool> {
    todo::is_there(connection, Task::Behind, group_id, "")
}

/// Whether it did for certain, and has asked to be put back.
pub(crate) fn has_asked(connection: &Connection, group_id: &str) -> Result<bool> {
    Ok(todo::list(connection, &[Task::Behind], Some(group_id))?.iter().any(|lost| lost.detail.parse::<i64>().is_ok()))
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
    todo::forget(connection, Task::Behind, group_id, "")
}

/// The epoch a device came in with, as far as this one knows.
fn came_with(connection: &Connection, group_id: &str, user_id: &str, device_id: &str) -> Result<Option<u64>> {
    let epoch: Option<i64> = connection
        .query_row(
            "SELECT epoch FROM came WHERE group_id = ?1 AND user_id = ?2 AND device_id = ?3",
            params![group_id, user_id, device_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(epoch.map(|epoch| epoch as u64))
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
    // It asks in more than one conversation, and has been put back by now.
    if came_with(connection, group_id, sender, device_id)?.is_some_and(|came| came > epoch) {
        return Ok(());
    }
    let Ok(group) = load_group(provider, group_id) else { return Ok(()) };
    if !group.is_active() || !group_devices(&group).iter().any(|(user, _)| user == sender) {
        return Ok(());
    }
    let device = named(sender, device_id);
    todo::add(connection, Task::Returning, group_id, &device, &at.to_string())?;
    match leaf_of(&group, sender, device_id) {
        // As it's there now: once someone has done it, it's there anew.
        Some((_, key)) => todo::add(connection, Task::PutBack, group_id, &device, &key),
        None => todo::add(connection, Task::AddBack, group_id, sender, ""),
    }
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
/// those whose device is only taken out to be put back.
pub(crate) fn came_and_went(
    connection: &Connection,
    group: &MlsGroup,
    before: &[(String, String)],
    at: i64,
) -> Result<(BTreeSet<String>, BTreeSet<String>)> {
    let group_id = &hex::encode(group.group_id().as_slice());
    let after = &group_devices(group);
    for (user, device) in after.iter().filter(|device| !before.contains(device)) {
        connection.execute(
            "INSERT OR REPLACE INTO came (group_id, user_id, device_id, epoch) VALUES (?1, ?2, ?3, ?4)",
            params![group_id, user, device, group.epoch().as_u64() as i64],
        )?;
    }
    let users = |devices: &[(String, String)]| devices.iter().map(|(user, _)| user.clone()).collect::<BTreeSet<_>>();
    let (were, are) = (users(before), users(after));
    let mut came: BTreeSet<String> = are.difference(&were).cloned().collect();
    let mut went: BTreeSet<String> = were.difference(&are).cloned().collect();
    for todo in todo::list(connection, &[Task::Returning], Some(group_id))? {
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
    Ok((came, went))
}

impl Client {
    pub(crate) fn is_behind(&self, group_id: &str) -> Result<bool> {
        is_behind(&self.db(), group_id)
    }

    /// Take a device out of a group that asked for it, to be put back. `key`:
    /// what it was there with then.
    pub(crate) async fn take_out(&self, group_id: &str, device: &str, key: &str) -> Result<()> {
        let Some((user, device)) = device.split_once(':') else { return Ok(()) };
        // First, as it's worse off if only half of this gets done.
        todo::add(&self.db(), Task::AddBack, group_id, user, "")?;
        self.commit_with_retry(group_id, |group, provider, signer| {
            let Some((leaf, there)) = leaf_of(group, user, device) else { return Ok(None) };
            if !group.is_active() || there != key {
                return Ok(None);
            }
            let (commit, welcome, _) = group.remove_members(provider, signer, &[leaf]).map_err(Error::crypto)?;
            Ok(Some((commit, welcome)))
        })
        .await
        .map(drop)
    }

    /// Ask to be put back into the groups this device lost track of. Once
    /// everything waiting is in; caller holds the op lock.
    pub(crate) async fn get_back_in(&self) -> Result<()> {
        let lost = todo::list(&self.db(), &[Task::Behind], None)?;
        for lost in lost {
            let id = &lost.group_id;
            let asked: i64 = lost.detail.parse().unwrap_or_default();
            if crate::now_ms() - asked < ASK_AGAIN_MS {
                continue;
            }
            // It may have asked, but never got to hear whether that went out.
            let tried: i64 = lost.detail.strip_prefix(TRIED).and_then(|at| at.parse().ok()).unwrap_or_default();
            let there = match self.really_behind(id).await {
                Ok(Some(there)) => there,
                Ok(None) => {
                    todo::done(&self.db(), &lost)?;
                    // What waited for this can go on.
                    self.inner.outbox.notify_one();
                    self.inner.news.notify_one();
                    continue;
                }
                // This device was taken out meanwhile, or all of the account.
                Err(Error::Server { status: 403 | 404, .. }) => {
                    // Or it's just about to be put back.
                    if crate::now_ms() - tried > SOON_MS {
                        self.is_out_of(id)?;
                    }
                    continue;
                }
                Err(error) => return Err(error),
            };
            if !self.wants_in(id)? {
                continue;
            }
            todo::keep_detail(&self.db(), &lost, &format!("{TRIED}{}", crate::now_ms()))?;
            let asked = self.ask_to_be_put_back(id, there).await?;
            let detail = if asked { crate::now_ms().to_string() } else { String::new() };
            todo::keep_detail(&self.db(), &lost, &detail)?;
            if asked {
                self.emit(Event::ConversationsChanged);
            }
        }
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
            Ok(Some(_)) | Err(Error::Server { status: 403 | 404, .. }) => {
                self.inner.news.notify_one();
                Ok(true)
            }
            Err(error) => Err(error),
        }
    }

    /// The groups this device may have lost track of but hasn't: what's to be
    /// done in them can be.
    pub(crate) async fn clear_doubts(&self) -> Result<()> {
        let lost = todo::list(&self.db(), &[Task::Behind], None)?;
        for lost in lost.into_iter().filter(|lost| lost.detail.is_empty()) {
            self.still_behind(&lost.group_id).await?;
        }
        Ok(())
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
                let id = self.new_group(ConversationKind::Dm, None).await?;
                self.db().execute("UPDATE conversations SET dm_peer = ?2 WHERE group_id = ?1", params![id, user])?;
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
