//! The MLS delivery service.
//!
//! The server follows every group with an OpenMLS [`PublicGroup`]: it sees
//! commits (they're signed but not encrypted), checks them, and so always knows
//! exactly which devices are in a group. Application messages stay encrypted;
//! the server only checks their epoch and passes them on.

use std::collections::BTreeSet;

use openmls::prelude::{hash_ref::ProposalRef, tls_codec::Deserialize as _, *};
use openmls_rust_crypto::RustCrypto;
use openmls_traits::public_storage::PublicStorageProvider as _;
use rusqlite::{Connection, OptionalExtension, params};
use tether_proto::{GroupStatus, InboxKind, SendMessage, credential_identity, parse_credential_identity};

use crate::{
    db::{MlsStorage, now_ms},
    error::{AppError, AppResult},
};

/// A device that the server knows, from the device's MLS credential.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct DeviceRef {
    pub user_id: String,
    pub device_id: String,
}

/// An inbox item that was just stored, so the device can be woken up.
#[derive(Debug, Clone)]
pub struct Delivery {
    pub device_id: String,
    pub seq: u64,
    /// The conversation it's in.
    pub group_id: String,
    /// Ring for a call rather than a plain wake-up.
    pub ring: bool,
    /// Don't wake a sleeping device for it.
    pub quiet: bool,
    /// Someone else's new message: something to announce.
    pub announce: bool,
    /// From another device of the same account.
    pub own: bool,
    /// Someone else's new message, kept quiet because its owner was using
    /// another device: announced after all if they don't look at it.
    pub held: Option<Held>,
    /// Only to take back notifications this device shows for the
    /// conversation: its owner read it on another device.
    pub tidy: bool,
}

impl Delivery {
    pub fn new(device_id: &str, seq: u64, group_id: &str) -> Self {
        Self {
            device_id: device_id.to_owned(),
            seq,
            group_id: group_id.to_owned(),
            ring: false,
            quiet: false,
            announce: false,
            own: false,
            held: None,
            tidy: false,
        }
    }
}

/// What's needed to tell later whether a held message was looked at.
#[derive(Debug, Clone)]
pub struct Held {
    pub user_id: String,
    pub group_id: String,
    pub server_time: i64,
}

/// Enough of a device id to tell devices apart in the log.
pub fn short(device_id: &str) -> &str {
    device_id.get(..8).unwrap_or(device_id)
}

pub fn parse_group_id(hex_id: &str) -> AppResult<GroupId> {
    let bytes = hex::decode(hex_id).map_err(|_| AppError::bad_request("bad_group_id", "Bad group id."))?;
    if bytes.len() != 16 {
        return Err(AppError::bad_request("bad_group_id", "Group ids are 16 bytes."));
    }
    Ok(GroupId::from_slice(&bytes))
}

/// Check that an MLS member is a registered, working device, and that its key
/// is the one the device registered.
fn member_device(connection: &Connection, credential: &Credential, signature_key: &[u8]) -> AppResult<DeviceRef> {
    let basic = BasicCredential::try_from(credential.clone())
        .map_err(|_| AppError::bad_request("bad_credential", "Only basic credentials are allowed."))?;
    let (user_id, device_id) = parse_credential_identity(basic.identity())
        .ok_or_else(|| AppError::bad_request("bad_credential", "Malformed credential."))?;
    let row: Option<(String, Vec<u8>, bool, bool)> = connection
        .query_row(
            "SELECT d.user_id, d.signature_key, d.removed, u.banned
             FROM devices d JOIN users u ON u.user_id = d.user_id WHERE d.device_id = ?1",
            params![device_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    match row {
        Some((owner, key, false, false)) if owner == user_id && key == signature_key => {
            Ok(DeviceRef { user_id, device_id })
        }
        Some(_) => Err(AppError::forbidden("bad_member", "A device in this group isn't valid.")),
        None => Err(AppError::bad_request("unknown_device", "A device in this group isn't registered.")),
    }
}

/// Every device in the group's tree, as its credential names it. Existing
/// members aren't re-checked: banned or deleted devices stay in the tree
/// until someone removes them, and that must keep working.
fn tree_members(group: &PublicGroup) -> BTreeSet<DeviceRef> {
    group
        .members()
        .filter_map(|member| {
            let basic = BasicCredential::try_from(member.credential).ok()?;
            let (user_id, device_id) = parse_credential_identity(basic.identity())?;
            Some(DeviceRef { user_id, device_id })
        })
        .collect()
}

/// Everyone in the group's tree: what they call themselves, and their key.
fn leaves(group: &PublicGroup) -> BTreeSet<(Vec<u8>, Vec<u8>)> {
    group.members().map(|member| (member.credential.serialized_content().to_vec(), member.signature_key)).collect()
}

/// Check everyone who wasn't in the group `before` a change: also those who
/// call themselves a device that's in it already.
fn check_added(connection: &Connection, group: &PublicGroup, before: &BTreeSet<(Vec<u8>, Vec<u8>)>) -> AppResult<()> {
    for member in group.members() {
        let named = member.credential.serialized_content().to_vec();
        if !before.contains(&(named, member.signature_key.clone())) {
            member_device(connection, &member.credential, &member.signature_key)?;
        }
    }
    Ok(())
}

pub fn is_member(connection: &Connection, group_id: &str, device_id: &str) -> AppResult<bool> {
    Ok(connection
        .query_row(
            "SELECT 1 FROM group_members WHERE group_id = ?1 AND device_id = ?2",
            params![group_id, device_id],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

fn group_epoch(connection: &Connection, group_id: &str) -> AppResult<u64> {
    connection
        .query_row("SELECT epoch FROM groups WHERE group_id = ?1", params![group_id], |row| row.get::<_, i64>(0))
        .optional()?
        .map(|epoch| epoch as u64)
        .ok_or_else(|| AppError::not_found("unknown_group", "No such group."))
}

#[allow(clippy::too_many_arguments)]
pub fn enqueue(
    connection: &Connection,
    device_id: &str,
    kind: InboxKind,
    group_id: &str,
    sender: &DeviceRef,
    payload: &[u8],
    ring: bool,
) -> AppResult<Delivery> {
    enqueue_at(connection, device_id, kind, group_id, sender, payload, ring, now_ms())
}

/// The time to stamp a message with: never the same twice, and never earlier
/// than the last one's, because everyone puts messages in this order.
fn message_time() -> i64 {
    static LAST: std::sync::Mutex<i64> = std::sync::Mutex::new(0);
    let mut last = LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    *last = now_ms().max(*last + 1);
    *last
}

/// Like `enqueue`, stamped `server_time`: every copy of one message carries
/// the same time, which the sender is told too.
#[allow(clippy::too_many_arguments)]
pub fn enqueue_at(
    connection: &Connection,
    device_id: &str,
    kind: InboxKind,
    group_id: &str,
    sender: &DeviceRef,
    payload: &[u8],
    ring: bool,
    server_time: i64,
) -> AppResult<Delivery> {
    let kind = serde_json::to_value(kind).ok().and_then(|value| value.as_str().map(str::to_owned)).unwrap_or_default();
    connection.execute(
        "INSERT INTO inbox (device_id, kind, group_id, sender_user_id, sender_device_id, payload, server_time)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![device_id, kind, group_id, sender.user_id, sender.device_id, payload, server_time],
    )?;
    Ok(Delivery { ring, ..Delivery::new(device_id, connection.last_insert_rowid() as u64, group_id) })
}

/// Take a device that's gone out of every conversation, and have the people
/// in them do so too. Which ones those were, and whom to wake.
pub fn take_out(connection: &Connection, device: &DeviceRef) -> AppResult<(Vec<String>, Vec<Delivery>)> {
    let groups: Vec<String> = connection
        .prepare("SELECT group_id FROM group_members WHERE device_id = ?1")?
        .query_map(params![device.device_id], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    let payload = credential_identity(&device.user_id, &device.device_id);
    let mut deliveries = Vec::new();
    for group_id in &groups {
        connection.execute(
            "DELETE FROM group_members WHERE group_id = ?1 AND device_id = ?2",
            params![group_id, device.device_id],
        )?;
        let others: Vec<String> = connection
            .prepare("SELECT device_id FROM group_members WHERE group_id = ?1")?
            .query_map(params![group_id], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        for other in others {
            deliveries.push(enqueue(
                connection,
                &other,
                InboxKind::DeviceRemoved,
                group_id,
                device,
                payload.as_bytes(),
                false,
            )?);
        }
    }
    Ok((groups, deliveries))
}

/// Those that aren't in the conversations named with them (any more).
pub fn still_gone(connection: &Connection, mut gone: Vec<(String, DeviceRef)>) -> AppResult<Vec<(String, DeviceRef)>> {
    let mut there = Vec::new();
    for (group_id, device) in &gone {
        there.push(is_member(connection, group_id, &device.device_id)?);
    }
    let mut there = there.into_iter();
    gone.retain(|_| there.next() == Some(false));
    Ok(gone)
}

/// Forget the conversations nobody is in any more: everyone's devices were
/// signed out or their accounts deleted.
pub fn forget_empty(connection: &Connection) -> AppResult<usize> {
    let empty: Vec<String> = connection
        .prepare(
            "SELECT group_id FROM groups WHERE group_id NOT IN (SELECT group_id FROM group_members)
             AND group_id NOT IN (SELECT group_id FROM rejoins)",
        )?
        .query_map([], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    for id in &empty {
        let (storage, group_id) = (MlsStorage::new(connection), parse_group_id(id)?);
        PublicGroup::delete(&storage, &group_id)?;
        storage.clear_proposal_queue::<GroupId, ProposalRef>(&group_id)?;
        connection.execute("DELETE FROM groups WHERE group_id = ?1", params![id])?;
    }
    Ok(empty.len())
}

fn blocked_between(connection: &Connection, blocker: &str, blocked: &str) -> AppResult<bool> {
    Ok(connection
        .query_row(
            "SELECT 1 FROM blocks WHERE user_id = ?1 AND blocked_user_id = ?2",
            params![blocker, blocked],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Start following a new group. Only its creator's device may be in it.
pub fn create_group(
    connection: &mut Connection,
    crypto: &RustCrypto,
    caller: &DeviceRef,
    group_info: &[u8],
) -> AppResult<String> {
    let message = MlsMessageIn::tls_deserialize_exact(group_info)
        .map_err(|_| AppError::bad_request("bad_message", "Malformed group info."))?;
    let MlsMessageBodyIn::GroupInfo(group_info) = message.extract() else {
        return Err(AppError::bad_request("bad_message", "Expected a group info."));
    };
    let ratchet_tree = group_info
        .extensions()
        .ratchet_tree()
        .ok_or_else(|| AppError::bad_request("bad_message", "The group info needs its ratchet tree."))?
        .ratchet_tree()
        .clone();
    let group_id = hex::encode(group_info.group_id().as_slice());
    parse_group_id(&group_id)?;

    let transaction = connection.transaction()?;
    let exists = transaction
        .query_row("SELECT 1 FROM groups WHERE group_id = ?1", params![group_id], |_| Ok(()))
        .optional()?
        .is_some();
    if exists {
        return Err(AppError::conflict("group_exists", "That group id is taken."));
    }
    let storage = MlsStorage::new(&transaction);
    let (group, _) = PublicGroup::from_external(crypto, &storage, ratchet_tree, group_info, ProposalStore::new())
        .map_err(|error| AppError::bad_request("bad_group", format!("The group isn't valid: {error}")))?;
    let devices = tree_members(&group);
    check_added(&transaction, &group, &BTreeSet::new())?;
    if devices.len() != 1 || !devices.contains(caller) {
        return Err(AppError::bad_request("bad_group", "A new group must hold only your device."));
    }
    transaction.execute(
        "INSERT INTO groups (group_id, epoch, created_at) VALUES (?1, ?2, ?3)",
        params![group_id, group.group_context().epoch().as_u64() as i64, now_ms()],
    )?;
    transaction.execute(
        "INSERT INTO group_members (group_id, device_id) VALUES (?1, ?2)",
        params![group_id, caller.device_id],
    )?;
    takes_part(&transaction, &group_id, &caller.user_id)?;
    transaction.commit()?;
    Ok(group_id)
}

/// Remember that somebody began a conversation, or sent something in it.
fn takes_part(connection: &Connection, group_id: &str, user_id: &str) -> AppResult<()> {
    connection
        .prepare_cached("INSERT OR IGNORE INTO taking_part (group_id, user_id) VALUES (?1, ?2)")?
        .execute(params![group_id, user_id])?;
    Ok(())
}

/// Whether `caller` may make the phones of `user_id` ring in a group: once
/// they've taken part in it, or in a conversation between just the two.
/// Otherwise anybody could make a stranger's phone ring all day.
fn may_ring(connection: &Connection, group_id: &str, caller: &DeviceRef, user_id: &str) -> AppResult<bool> {
    Ok(connection
        .prepare_cached(
            "SELECT 1 FROM taking_part t WHERE t.user_id = ?2 AND (t.group_id = ?1 OR (
                 EXISTS (SELECT 1 FROM group_members WHERE group_id = t.group_id AND device_id = ?3)
                 AND NOT EXISTS (
                     SELECT 1 FROM group_members m JOIN devices d ON d.device_id = m.device_id
                     WHERE m.group_id = t.group_id AND d.user_id NOT IN (?2, ?4))))",
        )?
        .exists(params![group_id, user_id, caller.device_id, caller.user_id])?)
}

/// MLS has ways for someone outside a group to put themselves into it. Here
/// only the people in it add anyone: the server can't tell whether such a
/// commit was made with the group's keys, and if it wasn't, nobody in the
/// group could follow it.
fn from_inside(message: &ProtocolMessage) -> AppResult<()> {
    if message.is_external() {
        return Err(AppError::forbidden("not_member", "You're not in this group."));
    }
    Ok(())
}

/// Check a commit, apply it, and queue it for everyone it concerns. Also the
/// devices it took out.
pub fn commit(
    connection: &mut Connection,
    crypto: &RustCrypto,
    caller: &DeviceRef,
    group_id_hex: &str,
    commit: &[u8],
    welcome: Option<&[u8]>,
) -> AppResult<(u64, Vec<Delivery>, Vec<DeviceRef>)> {
    let group_id = parse_group_id(group_id_hex)?;
    let message = MlsMessageIn::tls_deserialize_exact(commit)
        .map_err(|_| AppError::bad_request("bad_message", "Malformed commit."))?;
    let message =
        message.try_into_protocol_message().map_err(|_| AppError::bad_request("bad_message", "Expected a commit."))?;
    if message.group_id() != &group_id {
        return Err(AppError::bad_request("bad_message", "The commit is for another group."));
    }
    if !matches!(message, ProtocolMessage::PublicMessage(_)) || message.content_type() != ContentType::Commit {
        return Err(AppError::bad_request("bad_message", "Commits must be signed, unencrypted commits."));
    }
    from_inside(&message)?;

    let transaction = connection.transaction()?;
    let epoch = group_epoch(&transaction, group_id_hex)?;
    if message.epoch().as_u64() != epoch {
        return Err(AppError::stale_epoch(epoch));
    }
    let storage = MlsStorage::new(&transaction);
    let mut group =
        PublicGroup::load(&storage, &group_id)?.ok_or_else(|| AppError::internal("group state is missing"))?;
    let before = tree_members(&group);
    let known = leaves(&group);

    let processed = group
        .process_message(crypto, message)
        .map_err(|error| AppError::bad_request("bad_commit", format!("The commit isn't valid: {error}")))?;
    let sender = BasicCredential::try_from(processed.credential().clone())
        .ok()
        .and_then(|credential| parse_credential_identity(credential.identity()));
    if sender != Some((caller.user_id.clone(), caller.device_id.clone())) {
        return Err(AppError::forbidden("not_sender", "You can only send your own commits."));
    }
    let ProcessedMessageContent::StagedCommitMessage(staged) = processed.into_content() else {
        return Err(AppError::bad_request("bad_message", "Expected a commit."));
    };
    group
        .merge_commit(&storage, *staged)
        .map_err(|error| AppError::internal(format!("merging a checked commit failed: {error}")))?;
    let after = tree_members(&group);
    check_added(&transaction, &group, &known)?;
    let added: Vec<&DeviceRef> = after.difference(&before).collect();

    for device in &added {
        if blocked_between(&transaction, &device.user_id, &caller.user_id)? {
            return Err(AppError::forbidden("blocked", "Someone you're adding has blocked you."));
        }
    }
    if !added.is_empty() && welcome.is_none() {
        return Err(AppError::bad_request("missing_welcome", "Adding devices needs a Welcome."));
    }
    if let Some(welcome) = welcome {
        let parsed = MlsMessageIn::tls_deserialize_exact(welcome).map(MlsMessageIn::extract);
        if !matches!(parsed, Ok(MlsMessageBodyIn::Welcome(_))) {
            return Err(AppError::bad_request("bad_message", "Malformed Welcome."));
        }
    }

    let new_epoch = group.group_context().epoch().as_u64();
    transaction.execute("UPDATE groups SET epoch = ?2 WHERE group_id = ?1", params![group_id_hex, new_epoch as i64])?;
    transaction.execute("DELETE FROM group_members WHERE group_id = ?1", params![group_id_hex])?;
    for device in &after {
        // Deleted accounts' devices stay in the tree until someone removes them.
        transaction.execute(
            "INSERT INTO group_members (group_id, device_id) SELECT ?1, ?2 WHERE EXISTS (SELECT 1 FROM devices WHERE device_id = ?2 AND removed = 0)",
            params![group_id_hex, device.device_id],
        )?;
    }

    let mut deliveries = Vec::new();
    // Everyone who was in the group, including removed devices, learns of the commit.
    for device in before.iter().filter(|device| *device != caller) {
        deliveries.push(enqueue(
            &transaction,
            &device.device_id,
            InboxKind::Commit,
            group_id_hex,
            caller,
            commit,
            false,
        )?);
    }
    if let Some(welcome) = welcome {
        for device in &added {
            deliveries.push(enqueue(
                &transaction,
                &device.device_id,
                InboxKind::Welcome,
                group_id_hex,
                caller,
                welcome,
                false,
            )?);
        }
    }
    transaction.commit()?;
    Ok((new_epoch, deliveries, before.difference(&after).cloned().collect()))
}

/// Check a proposal (such as "remove me"), remember it so the commit that
/// covers it can be checked, and pass it to the group's other devices.
pub fn proposal(
    connection: &mut Connection,
    crypto: &RustCrypto,
    caller: &DeviceRef,
    group_id_hex: &str,
    proposal: &[u8],
) -> AppResult<Vec<Delivery>> {
    let group_id = parse_group_id(group_id_hex)?;
    let message = MlsMessageIn::tls_deserialize_exact(proposal)
        .map_err(|_| AppError::bad_request("bad_message", "Malformed proposal."))?
        .try_into_protocol_message()
        .map_err(|_| AppError::bad_request("bad_message", "Expected a proposal."))?;
    if message.group_id() != &group_id
        || !matches!(message, ProtocolMessage::PublicMessage(_))
        || message.content_type() != ContentType::Proposal
    {
        return Err(AppError::bad_request("bad_message", "Expected a signed, unencrypted proposal for this group."));
    }
    from_inside(&message)?;

    let transaction = connection.transaction()?;
    let epoch = group_epoch(&transaction, group_id_hex)?;
    if message.epoch().as_u64() != epoch {
        return Err(AppError::stale_epoch(epoch));
    }
    let storage = MlsStorage::new(&transaction);
    let mut group =
        PublicGroup::load(&storage, &group_id)?.ok_or_else(|| AppError::internal("group state is missing"))?;
    let processed = group
        .process_message(crypto, message)
        .map_err(|error| AppError::bad_request("bad_proposal", format!("The proposal isn't valid: {error}")))?;
    let sender = BasicCredential::try_from(processed.credential().clone())
        .ok()
        .and_then(|credential| parse_credential_identity(credential.identity()));
    if sender != Some((caller.user_id.clone(), caller.device_id.clone())) {
        return Err(AppError::forbidden("not_sender", "You can only send your own proposals."));
    }
    let ProcessedMessageContent::ProposalMessage(queued) = processed.into_content() else {
        return Err(AppError::bad_request("bad_message", "Expected a proposal."));
    };
    group
        .add_proposal(&storage, *queued)
        .map_err(|error| AppError::internal(format!("storing a proposal failed: {error}")))?;
    let recipients: Vec<String> = transaction
        .prepare("SELECT device_id FROM group_members WHERE group_id = ?1 AND device_id != ?2")?
        .query_map(params![group_id_hex, caller.device_id], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    let mut deliveries = Vec::new();
    for device_id in recipients {
        deliveries.push(enqueue(&transaction, &device_id, InboxKind::Commit, group_id_hex, caller, proposal, false)?);
    }
    transaction.commit()?;
    Ok(deliveries)
}

/// How far a group is, and who's in it, for its members.
pub fn status(connection: &Connection, caller: &DeviceRef, group_id_hex: &str) -> AppResult<GroupStatus> {
    let epoch = group_epoch(connection, group_id_hex)?;
    if !is_member(connection, group_id_hex, &caller.device_id)? {
        return Err(AppError::forbidden("not_member", "You're not in this group."));
    }
    let group = PublicGroup::load(&MlsStorage::new(connection), &parse_group_id(group_id_hex)?)?;
    let members = connection
        .prepare(
            "SELECT DISTINCT devices.user_id FROM group_members JOIN devices USING (device_id)
             WHERE group_id = ?1 ORDER BY devices.user_id",
        )?
        .query_map([group_id_hex], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(GroupStatus {
        epoch,
        changes: group.map(|group| hex::encode(group.group_context().confirmed_transcript_hash())),
        members: Some(members),
    })
}

/// Queue an encrypted application message for the group's other devices.
pub fn application_message(
    connection: &mut Connection,
    caller: &DeviceRef,
    group_id_hex: &str,
    request: &SendMessage,
    in_use: &[DeviceRef],
) -> AppResult<(Vec<Delivery>, i64)> {
    let message_bytes = request.message.as_slice();
    let group_id = parse_group_id(group_id_hex)?;
    let message = MlsMessageIn::tls_deserialize_exact(message_bytes)
        .map_err(|_| AppError::bad_request("bad_message", "Malformed message."))?
        .try_into_protocol_message()
        .map_err(|_| AppError::bad_request("bad_message", "Expected an encrypted message."))?;
    if message.group_id() != &group_id {
        return Err(AppError::bad_request("bad_message", "The message is for another group."));
    }
    if !matches!(message, ProtocolMessage::PrivateMessage(_)) {
        return Err(AppError::bad_request("bad_message", "Messages must be encrypted."));
    }

    let transaction = connection.transaction()?;
    let epoch = group_epoch(&transaction, group_id_hex)?;
    if message.epoch().as_u64() != epoch {
        return Err(AppError::stale_epoch(epoch));
    }
    if !is_member(&transaction, group_id_hex, &caller.device_id)? {
        return Err(AppError::forbidden("not_member", "You're not in this group."));
    }
    // Whoever blocked the sender gets it like everything else, as what comes
    // after may build on it, but their phone mustn't ring or buzz for it.
    let recipients: Vec<(String, Option<String>, bool)> = transaction
        .prepare(
            "SELECT m.device_id, d.user_id,
                    EXISTS (SELECT 1 FROM blocks WHERE user_id = d.user_id AND blocked_user_id = ?3)
             FROM group_members m LEFT JOIN devices d ON d.device_id = m.device_id
             WHERE m.group_id = ?1 AND m.device_id != ?2",
        )?
        .query_map(params![group_id_hex, caller.device_id, caller.user_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<Result<_, _>>()?;
    takes_part(&transaction, group_id_hex, &caller.user_id)?;
    let server_time = message_time();
    let mut deliveries = Vec::new();
    for (device_id, user_id, blocked) in recipients {
        let own = user_id.as_ref() == Some(&caller.user_id);
        let wanted = !own && user_id.as_ref().is_some_and(|user_id| request.ring_only.contains(user_id));
        let mut ring = (request.ring || wanted) && !blocked;
        if ring && !own && !may_ring(&transaction, group_id_hex, caller, user_id.as_deref().unwrap_or_default())? {
            tracing::info!(device = short(&device_id), "told of a call without ringing: they haven't taken part yet");
            ring = false;
        }
        let quiet = request.quiet || blocked;
        let used = |here: bool| {
            in_use
                .iter()
                .any(|device| Some(&device.user_id) == user_id.as_ref() && (device.device_id == device_id) == here)
        };
        let silent = used(false) && !used(true);
        let mut delivery = enqueue_at(
            &transaction,
            &device_id,
            InboxKind::Message,
            group_id_hex,
            caller,
            message_bytes,
            ring,
            server_time,
        )?;
        delivery.quiet = quiet && !ring;
        let worth_announcing = !quiet && (wanted || !request.background) && !own;
        delivery.announce = worth_announcing && !silent;
        if let Some(user_id) = user_id.as_ref().filter(|_| worth_announcing && silent) {
            delivery.held = Some(Held { user_id: user_id.clone(), group_id: group_id_hex.to_owned(), server_time });
        }
        if silent && worth_announcing {
            let busy: Vec<&str> = in_use
                .iter()
                .filter(|device| Some(&device.user_id) == user_id.as_ref())
                .map(|device| short(&device.device_id))
                .collect();
            tracing::info!(device = short(&device_id), in_use = ?busy, "message kept quiet: another of their devices is in use");
        }
        if silent || worth_announcing {
            transaction.execute(
                "UPDATE inbox SET silent = ?2, announce = ?3 WHERE seq = ?1",
                params![delivery.seq as i64, silent, worth_announcing],
            )?;
        }
        delivery.own = own;
        deliveries.push(delivery);
    }
    transaction.commit()?;
    Ok((deliveries, server_time))
}

/// The devices to pass a member's signal to: the group's other devices.
pub fn signal_recipients(connection: &Connection, caller: &DeviceRef, group_id_hex: &str) -> AppResult<Vec<String>> {
    parse_group_id(group_id_hex)?;
    if !is_member(connection, group_id_hex, &caller.device_id)? {
        return Err(AppError::forbidden("not_member", "You're not in this group."));
    }
    Ok(connection
        .prepare("SELECT device_id FROM group_members WHERE group_id = ?1 AND device_id != ?2")?
        .query_map(params![group_id_hex, caller.device_id], |row| row.get(0))?
        .collect::<Result<_, _>>()?)
}
