//! Types shared by the Tether server and clients.
//!
//! The HTTP API speaks JSON. Binary values (keys, MLS messages, signatures) are
//! sent as unpadded URL-safe base64 strings.

use serde::{Deserialize, Serialize};

pub mod b64;
pub mod cert;

/// Version of the HTTP API, sent in the path (`/v1/...`).
pub const API_VERSION: u32 = 1;

/// Largest attachment the server accepts, in bytes.
pub const MAX_BLOB_SIZE: usize = 100 * 1024 * 1024;

/// Usernames are 3 to 32 characters: lowercase letters, digits, `_` and `.`,
/// starting with a letter.
pub fn valid_username(name: &str) -> bool {
    let bytes = name.as_bytes();
    (3..=32).contains(&bytes.len())
        && bytes[0].is_ascii_lowercase()
        && bytes.iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_' || *b == b'.')
}

/// The MLS credential identity of a device: `<user_id>:<device_id>`.
pub fn credential_identity(user_id: &str, device_id: &str) -> String {
    format!("{user_id}:{device_id}")
}

/// Split an MLS credential identity into user id and device id.
pub fn parse_credential_identity(identity: &[u8]) -> Option<(String, String)> {
    let text = std::str::from_utf8(identity).ok()?;
    let (user, device) = text.split_once(':')?;
    (!user.is_empty() && !device.is_empty()).then(|| (user.to_owned(), device.to_owned()))
}

/// The newest release of the apps, as the server last saw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    /// Like "0.2.0".
    pub version: String,
    /// The release page, with what changed and every download.
    pub page_url: String,
    /// The Windows installer.
    pub windows_url: Option<String>,
    /// The Android APK.
    pub android_url: Option<String>,
    /// The archive for Linux on x86-64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linux_url: Option<String>,
}

/// Whether version `candidate` (like "0.10.1", maybe with a leading "v")
/// comes after `current`. Numbers compare as numbers; anything after a "-"
/// or "+" is ignored.
pub fn is_newer_version(candidate: &str, current: &str) -> bool {
    fn parts(version: &str) -> Vec<u64> {
        let version = version.trim().trim_start_matches('v');
        let core = version.split(['-', '+']).next().unwrap_or_default();
        let mut numbers: Vec<u64> = core.split('.').map(|part| part.parse().unwrap_or(0)).collect();
        while numbers.last() == Some(&0) {
            numbers.pop();
        }
        numbers
    }
    parts(candidate) > parts(current)
}

/// An error answer from the server.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorBody {
    /// A stable machine-readable code, such as `username_taken`.
    pub code: String,
    /// Words for people.
    pub message: String,
    /// For `stale_epoch`: the group's current epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_epoch: Option<u64>,
}

/// A device that is being registered.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewDevice {
    /// The device's name, shown in the account's device list.
    pub name: String,
    /// `linux`, `windows`, `android`, `ios` or `cli`.
    pub platform: String,
    /// The device's Ed25519 public key. It signs MLS messages and logs in.
    #[serde(with = "b64")]
    pub signature_key: Vec<u8>,
}

/// `POST /v1/register`: create an account with its first device.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterRequest {
    pub username: String,
    /// The account's Ed25519 identity public key.
    #[serde(with = "b64")]
    pub identity_key: Vec<u8>,
    pub device: NewDevice,
    /// The device id the client chose (a random UUID), so it can sign the
    /// certificate before asking.
    pub device_id: String,
    /// The user id the client chose (a random UUID).
    pub user_id: String,
    /// [`cert::DeviceCertificate`] signed by the identity key.
    #[serde(with = "b64")]
    pub certificate: Vec<u8>,
    /// Needed only while the server is invite-only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invite_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionResponse {
    pub user_id: String,
    pub device_id: String,
    /// Sent as `Authorization: Bearer <token>`.
    pub session_token: String,
}

/// `POST /v1/auth/challenge`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChallengeRequest {
    pub device_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChallengeResponse {
    #[serde(with = "b64")]
    pub challenge: Vec<u8>,
}

/// `POST /v1/auth/login`: the device signs `login_message(challenge)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginRequest {
    pub device_id: String,
    #[serde(with = "b64")]
    pub challenge: Vec<u8>,
    #[serde(with = "b64")]
    pub signature: Vec<u8>,
}

/// The bytes a device signs to log in.
pub fn login_message(challenge: &[u8]) -> Vec<u8> {
    let mut message = b"tether login v1\0".to_vec();
    message.extend_from_slice(challenge);
    message
}

/// A device as other people see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub device_id: String,
    pub name: String,
    pub platform: String,
    #[serde(with = "b64")]
    pub signature_key: Vec<u8>,
    /// [`cert::DeviceCertificate`] signed by the account's identity key.
    #[serde(with = "b64")]
    pub certificate: Vec<u8>,
}

/// One of the caller's own devices, in `GET /v1/devices`. `DELETE
/// /v1/devices/{device_id}` signs it out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnDevice {
    pub device_id: String,
    pub name: String,
    pub platform: String,
    pub created_at: i64,
    /// When it last asked the server for anything.
    pub last_seen: i64,
}

/// `GET /v1/users/by-name/{username}` and `GET /v1/users/{user_id}`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserInfo {
    pub user_id: String,
    pub username: String,
    #[serde(with = "b64")]
    pub identity_key: Vec<u8>,
    pub devices: Vec<DeviceInfo>,
}

/// `POST /v1/keypackages`: upload fresh key packages for this device.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UploadKeyPackages {
    #[serde(with = "b64::vec")]
    pub key_packages: Vec<Vec<u8>>,
    /// Handed out when the one-time key packages run out. Replaces the old one.
    #[serde(default, with = "b64::option", skip_serializing_if = "Option::is_none")]
    pub last_resort: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyPackageCount {
    /// One-time key packages left on the server for this device.
    pub count: u32,
    pub has_last_resort: bool,
}

/// `POST /v1/keypackages/claim`: one key package for each device of each user.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClaimKeyPackages {
    pub user_ids: Vec<String>,
    /// Only these devices of those users (all devices when empty).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub device_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClaimedKeyPackage {
    pub user_id: String,
    pub device_id: String,
    #[serde(with = "b64")]
    pub key_package: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClaimedKeyPackages {
    pub key_packages: Vec<ClaimedKeyPackage>,
}

/// `POST /v1/groups`: start tracking a new group with only its creator in it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateGroup {
    /// The group's MLS GroupInfo, with the ratchet tree extension.
    #[serde(with = "b64")]
    pub group_info: Vec<u8>,
}

/// `POST /v1/groups/{group_id}/commit`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendCommit {
    /// The commit as an MLS message (a signed, unencrypted handshake message).
    #[serde(with = "b64")]
    pub commit: Vec<u8>,
    /// The Welcome for newly added devices, if the commit adds any.
    #[serde(default, with = "b64::option", skip_serializing_if = "Option::is_none")]
    pub welcome: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommitAccepted {
    /// The group's epoch after the commit.
    pub epoch: u64,
}

/// `GET /v1/groups/{group_id}`: where the group is now.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupStatus {
    pub epoch: u64,
    /// The hash over every change there was (MLS's confirmed transcript
    /// hash), hex: a device with another one has lost track of the group.
    /// Older servers don't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<String>,
    /// Whose devices are in it (user ids), for a device that doesn't know any
    /// more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub members: Option<Vec<String>>,
}

/// `POST /v1/groups/{group_id}/proposals`: a signed, unencrypted proposal,
/// such as a member asking to leave. Another member commits it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendProposal {
    #[serde(with = "b64")]
    pub proposal: Vec<u8>,
}

/// `POST /v1/groups/{group_id}/messages`: an encrypted application message.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendMessage {
    #[serde(with = "b64")]
    pub message: Vec<u8>,
    /// Ring the other members' devices: this message starts a call.
    #[serde(default)]
    pub ring: bool,
    /// Don't wake sleeping devices for it: there's nothing to show (a read
    /// receipt). They get it the next time they check.
    #[serde(default)]
    pub quiet: bool,
    /// Wake them, but there's nothing new to announce (a reaction, a call's
    /// end). An iPhone's "New message" notification comes from the push
    /// itself, so the server has to know not to send one.
    #[serde(default)]
    pub background: bool,
    /// Something random that's the same when a device sends the same thing
    /// again, not having heard that it got through. The server passes it on
    /// once. Older servers don't look, and pass it on again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub once: Option<String>,
    /// Ring only these people's devices (user ids): somebody in the call wants
    /// them there. Older servers pass the message on and ring nobody.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ring_only: Vec<String>,
}

/// The longest `SendMessage::once`.
pub const MAX_ONCE: usize = 64;

/// `POST /v1/groups/{group_id}/signal`: something short-lived, like "typing",
/// passed to the members' devices that are connected right now and then
/// forgotten. Encrypted by the sender with a key from the group's secrets.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendSignal {
    #[serde(with = "b64")]
    pub payload: Vec<u8>,
}

/// The largest signal the server passes on.
pub const MAX_SIGNAL_SIZE: usize = 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageAccepted {
    /// Server time in milliseconds since the Unix epoch.
    pub server_time: i64,
}

/// What kind of thing waits in a device's inbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InboxKind {
    /// An MLS Welcome: this device was added to a group.
    Welcome,
    /// An MLS commit for a group this device is in.
    Commit,
    /// An encrypted MLS application message.
    Message,
    /// The account got a new device; the payload is the device id. The
    /// account's other devices add it to their groups.
    DeviceAdded,
    /// A device of a contact went away; the payload is `<user_id>:<device_id>`.
    DeviceRemoved,
}

/// One item in a device's inbox.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InboxItem {
    /// Increases with every item for this device.
    pub seq: u64,
    pub kind: InboxKind,
    /// Hex MLS group id (empty for account events).
    pub group_id: String,
    /// The user who sent it, as the server saw it.
    pub sender_user_id: String,
    pub sender_device_id: String,
    #[serde(with = "b64")]
    pub payload: Vec<u8>,
    /// Server time in milliseconds since the Unix epoch.
    pub server_time: i64,
    /// It came while another of the account's devices was in use: no need
    /// for a notification here too.
    #[serde(default)]
    pub silent: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InboxPage {
    pub items: Vec<InboxItem>,
    /// More items are waiting after these.
    pub more: bool,
}

/// `POST /v1/inbox/ack`: drop every item up to and including `seq`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AckInbox {
    pub seq: u64,
}

/// Sent by the server over the WebSocket at `/v1/stream`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamEvent {
    /// New inbox items are waiting; fetch them with `GET /v1/inbox`.
    Inbox { seq: u64 },
    /// A member's device sent a signal to the group.
    Signal {
        group_id: String,
        sender_user_id: String,
        sender_device_id: String,
        #[serde(with = "b64")]
        payload: Vec<u8>,
    },
}

/// Sent by a device over the same WebSocket.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DeviceEvent {
    /// Whether someone is using Tether on this device right now.
    InUse { in_use: bool },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlobUploaded {
    pub blob_id: String,
}

/// `GET /v1/server`: that there's a Tether server here, and what to know
/// before signing up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerInfo {
    /// Its version.
    pub tether: String,
    /// Signing up needs an invite code.
    #[serde(default)]
    pub invite_only: bool,
}

/// `POST /v1/push`: where to wake this device. Answers 204, or a
/// [`PushThrough`] if this server needs another's help for it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterPush {
    /// `fcm`, `apns`, `apns-nse` (an iPhone app with a notification extension) or `none`.
    pub service: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// iOS only: the PushKit token for incoming calls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voip_token: Option<String>,
    /// Which app the tokens are for: an Android app's Firebase project, an
    /// iPhone app's bundle id. Only whoever made it has the keys to wake it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// These aren't the tokens but tickets for them ([`PushTickets`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tickets: bool,
}

/// This server doesn't have the keys to wake the app; the Tether server at
/// `through` does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushThrough {
    pub through: String,
}

/// `POST /v1/push/tickets`, to the server that has an app's keys: a phone
/// that's on another server asks for something to have itself woken with.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PushTicketsRequest {
    pub service: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voip_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// Another for each of the phone's servers, so that they can't tell by
    /// their tickets that it's the same phone.
    pub apart: String,
}

/// A ticket for each of the tokens. They hold them, sealed: nothing but the
/// server that gave them out can read them, and it keeps none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushTickets {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voip_token: Option<String>,
}

/// `POST /v1/push/pass`, from another server: wake the phone that this ticket
/// is for. 410 means that it can't be any more.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PassPush {
    pub ticket: String,
    pub wake: Wake,
    /// Also while the phone sleeps.
    #[serde(default)]
    pub at_once: bool,
}

/// What a push is for. It says no more than that to anyone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Wake {
    /// A call.
    Ring,
    /// A new message to announce.
    Announce,
    /// Something to fetch, with nothing to announce.
    Fetch,
    /// Like Fetch, to take back notifications; counted apart so it isn't
    /// skipped for coming right after the push it tidies up.
    Tidy,
}

/// `POST /v1/calls/token`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallTokenRequest {
    /// Hex MLS group id of the conversation.
    pub group_id: String,
    /// Random id of the call, chosen by whoever starts it.
    pub call_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CallToken {
    /// The LiveKit WebSocket URL.
    pub url: String,
    pub token: String,
    /// The LiveKit room this call uses.
    pub room: String,
    /// This device's identity in the room.
    pub identity: String,
}

/// `POST /v1/calls/ongoing`: is a call already going in a conversation?
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OngoingCallRequest {
    /// Hex MLS group id of the conversation.
    pub group_id: String,
    /// Say who's in them, too (`OngoingCall::calls`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub people: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OngoingCall {
    /// Calls people are in (or just started), oldest first. Join one rather
    /// than starting another.
    #[serde(default)]
    pub call_ids: Vec<String>,
    /// The same calls with who's in them, if that was asked for. Older servers
    /// don't say it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calls: Vec<CallGoingOn>,
}

/// A call that people are in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallGoingOn {
    pub call_id: String,
    /// User ids, whoever came first at the front.
    pub people: Vec<String>,
}

/// `PUT /v1/account/username`: change this account's username.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangeUsername {
    pub username: String,
}

/// `POST /v1/link`: a new device asks to join an account.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkRequest {
    /// The new device's ephemeral X25519 public key.
    #[serde(with = "b64")]
    pub ephemeral_key: Vec<u8>,
    /// The new device's SPAKE2 message, for a short code typed on the
    /// existing device. Without it the link id is long and the code carries
    /// the key itself.
    #[serde(default, with = "b64::option", skip_serializing_if = "Option::is_none")]
    pub pake: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkCreated {
    pub link_id: String,
}

/// `GET /v1/link/{link_id}` (from the existing device).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkInfo {
    #[serde(with = "b64")]
    pub ephemeral_key: Vec<u8>,
    #[serde(default, with = "b64::option", skip_serializing_if = "Option::is_none")]
    pub pake: Option<Vec<u8>>,
}

/// `POST /v1/link/{link_id}/approve`: the existing device's sealed answer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkApproval {
    /// The account secrets, sealed to the new device's ephemeral key.
    #[serde(with = "b64")]
    pub sealed: Vec<u8>,
    /// The existing device's SPAKE2 answer, when the code was a short one.
    #[serde(default, with = "b64::option", skip_serializing_if = "Option::is_none")]
    pub pake: Option<Vec<u8>>,
}

/// `POST /v1/link/{link_id}/complete`: the new device registers itself.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkComplete {
    pub user_id: String,
    pub device_id: String,
    pub device: NewDevice,
    #[serde(with = "b64")]
    pub certificate: Vec<u8>,
}

/// `PUT /v1/account/recovery`: turn on recovery with a recovery key (or
/// replace the key). The server can't open either part.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetRecovery {
    /// SHA-256 of the secret the recovery key derives for asking the server.
    #[serde(with = "b64")]
    pub auth_hash: Vec<u8>,
    /// The account's identity secret, encrypted with a key the recovery key
    /// derives.
    #[serde(with = "b64")]
    pub wrapped_identity: Vec<u8>,
}

/// `GET /v1/account/backup`: the account's newest history backup, made by
/// one of its devices and encrypted with a key only its devices have. They
/// fill in what they're missing from it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupStatus {
    /// A recovery key is set up.
    pub enabled: bool,
    /// When the newest backup was stored (ms), if any.
    pub backup_at: Option<i64>,
    /// The upload holding it.
    #[serde(default)]
    pub blob_id: Option<String>,
    /// A second, small one: what came since. Servers from before that keep
    /// none, and don't say anything about it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<BackupSince>,
}

/// What came since an account's whole backup was made. It's small, so it's
/// brought up to date much more often.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BackupSince {
    /// When the newest was stored (ms), if any.
    pub at: Option<i64>,
    /// The upload holding it.
    pub blob_id: Option<String>,
}

/// `PUT /v1/account/backup`: one of the caller's uploads is now the
/// account's backup (the previous one is deleted). The same at
/// `/v1/account/backup/since` for what came since.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetBackup {
    pub blob_id: String,
}

/// `POST /v1/recover/start` and `/v1/recover/backup`: prove the recovery key.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoverStart {
    pub username: String,
    /// The secret the recovery key derives for asking the server.
    #[serde(with = "b64")]
    pub auth: Vec<u8>,
}

/// The answer to `POST /v1/recover/start`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoverInfo {
    pub user_id: String,
    #[serde(with = "b64")]
    pub wrapped_identity: Vec<u8>,
    pub has_backup: bool,
}

/// `POST /v1/recover`: add a device with the recovered identity key. Every
/// other device of the account is signed out and removed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoverRequest {
    pub username: String,
    #[serde(with = "b64")]
    pub auth: Vec<u8>,
    pub device_id: String,
    pub device: NewDevice,
    #[serde(with = "b64")]
    pub certificate: Vec<u8>,
}

/// `PUT /v1/account/picture`: which of the caller's uploads is their
/// (encrypted) profile picture, so the server keeps it instead of letting it
/// expire like attachments. `None` when they've removed theirs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetPicture {
    pub blob_id: Option<String>,
}

/// `POST /v1/block` and `POST /v1/unblock`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlockRequest {
    pub user_id: String,
}

/// `POST /v1/account/delete`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeleteAccount {
    /// The account's own username, typed by the person.
    pub username: String,
}

/// `POST /v1/report`: tell whoever runs the server about someone.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportRequest {
    pub user_id: String,
    pub reason: String,
    /// Messages the person chose to show. The server can't read any others.
    #[serde(default)]
    pub messages: Vec<String>,
}

/// The most text a report may hold, in bytes.
pub const MAX_REPORT_SIZE: usize = 32 * 1024;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usernames() {
        assert!(valid_username("alice"));
        assert!(valid_username("a.b_c9"));
        assert!(!valid_username("ab"));
        assert!(!valid_username("9lives"));
        assert!(!valid_username("Gavin"));
        assert!(!valid_username("bad-name"));
        assert!(!valid_username(&"a".repeat(33)));
    }

    #[test]
    fn credential_identities() {
        let identity = credential_identity("u1", "d1");
        assert_eq!(parse_credential_identity(identity.as_bytes()), Some(("u1".to_owned(), "d1".to_owned())));
        assert_eq!(parse_credential_identity(b"nocolon"), None);
        assert_eq!(parse_credential_identity(b":d"), None);
    }
}

#[cfg(test)]
mod version_tests {
    use super::is_newer_version;

    #[test]
    fn versions_compare_as_numbers() {
        assert!(is_newer_version("0.10.0", "0.9.3"));
        assert!(is_newer_version("v0.2.0", "0.1.0"));
        assert!(is_newer_version("1.0", "0.99.99"));
        assert!(!is_newer_version("0.1.0", "0.1.0"));
        assert!(!is_newer_version("0.1", "0.1.0"));
        assert!(!is_newer_version("0.1.0", "0.2.0"));
        assert!(!is_newer_version("0.2.0-beta", "0.2.0"));
    }
}
