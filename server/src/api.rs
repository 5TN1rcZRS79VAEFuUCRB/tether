//! The HTTP API.

use std::{
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{
        ConnectInfo, DefaultBodyLimit, FromRequestParts, Path, Query, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use openmls::prelude::{tls_codec::Deserialize as _, *};
use openmls_rust_crypto::RustCrypto;
use rand::RngCore;
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};
use tether_proto::{
    self as proto, AckInbox, BlobUploaded, BlockRequest, CallToken, CallTokenRequest, ChallengeRequest,
    ChallengeResponse, ClaimKeyPackages, ClaimedKeyPackage, ClaimedKeyPackages, CommitAccepted, CreateGroup,
    DeviceInfo, GroupStatus, InboxItem, InboxKind, InboxPage, KeyPackageCount, LinkApproval, LinkComplete, LinkCreated,
    LinkInfo, LinkRequest, LoginRequest, MessageAccepted, NewDevice, RegisterPush, RegisterRequest, SendCommit,
    SendMessage, SendProposal, SendSignal, SessionResponse, SetPicture, StreamEvent, UploadKeyPackages, UserInfo,
    cert::DeviceCertificate,
};

use crate::{
    config::Config,
    db::{Db, now_ms, setting},
    ds::{self, Delivery, DeviceRef},
    error::{AppError, AppResult},
    limits::RateLimiter,
    livekit,
    notify::Notifier,
    push::Pusher,
};

/// Key packages one device may keep on the server.
const MAX_KEY_PACKAGES: i64 = 200;
/// Inbox items returned per request.
const INBOX_PAGE: i64 = 200;

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub config: Arc<Config>,
    pub notifier: Notifier,
    pub pusher: Pusher,
    pub signups: RateLimiter,
    pub links: RateLimiter,
    pub crypto: Arc<RustCrypto>,
    pub http: reqwest::Client,
    pub releases: crate::releases::Releases,
}

impl AppState {
    pub fn blob_dir(&self) -> PathBuf {
        self.config.data_dir.join("blobs")
    }

    /// Wake up devices: over the stream if connected, otherwise by push.
    pub async fn deliver(&self, deliveries: Vec<Delivery>) {
        for delivery in deliveries {
            let connected = self.notifier.notify(&delivery.device_id, delivery.seq);
            if (!connected && !delivery.quiet) || delivery.ring {
                self.pusher.wake(&self.db, &delivery.device_id, delivery.ring).await;
            }
        }
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/v1/health", get(|| async { "ok" }))
        .route("/v1/updates", get(updates))
        .route("/v1/register", post(register))
        .route("/v1/auth/challenge", post(challenge))
        .route("/v1/auth/login", post(login))
        .route("/v1/users/by-name/{username}", get(user_by_name))
        .route("/v1/users/{user_id}", get(user_by_id))
        .route("/v1/keypackages", post(upload_key_packages))
        .route("/v1/keypackages/count", get(key_package_count))
        .route("/v1/keypackages/claim", post(claim_key_packages))
        .route("/v1/groups", post(create_group))
        .route("/v1/groups/{group_id}", get(group_status))
        .route("/v1/groups/{group_id}/commit", post(send_commit))
        .route("/v1/groups/{group_id}/proposals", post(send_proposal))
        .route("/v1/groups/{group_id}/messages", post(send_message))
        .route("/v1/groups/{group_id}/signal", post(send_signal))
        .route("/v1/groups/{group_id}/picture", put(set_group_picture))
        .route("/v1/inbox", get(inbox))
        .route("/v1/inbox/ack", post(ack_inbox))
        .route("/v1/stream", get(stream))
        .route("/v1/blobs", post(upload_blob).layer(DefaultBodyLimit::max(proto::MAX_BLOB_SIZE)))
        .route("/v1/blobs/{blob_id}", get(download_blob))
        .route("/v1/account/picture", put(set_picture))
        .route("/v1/push", post(register_push))
        .route("/v1/calls/token", post(call_token))
        .route("/v1/link", post(start_link))
        .route("/v1/link/{link_id}", get(link_info))
        .route("/v1/link/{link_id}/approve", post(approve_link))
        .route("/v1/link/{link_id}/sealed", get(link_sealed))
        .route("/v1/link/{link_id}/complete", post(complete_link))
        .route("/v1/block", post(block))
        .route("/v1/unblock", post(unblock))
        .with_state(state)
}

/// The device behind a request's `Authorization: Bearer` token.
pub struct Auth(pub DeviceRef);

impl FromRequestParts<AppState> for Auth {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .ok_or_else(AppError::unauthorized)?;
        let hash = Sha256::digest(token.as_bytes()).to_vec();
        let device = state
            .db
            .call(move |connection| {
                let device = connection
                    .query_row(
                        "SELECT d.user_id, d.device_id FROM sessions s
                         JOIN devices d ON d.device_id = s.device_id
                         JOIN users u ON u.user_id = d.user_id
                         WHERE s.token_hash = ?1 AND d.removed = 0 AND u.banned = 0",
                        params![hash],
                        |row| Ok(DeviceRef { user_id: row.get(0)?, device_id: row.get(1)? }),
                    )
                    .optional()?;
                if let Some(device) = &device {
                    connection.execute(
                        "UPDATE devices SET last_seen = ?2 WHERE device_id = ?1",
                        params![device.device_id, now_ms()],
                    )?;
                }
                Ok(device)
            })
            .await?;
        device.map(Auth).ok_or_else(AppError::unauthorized)
    }
}

fn client_address(state: &AppState, headers: &HeaderMap, peer: SocketAddr) -> IpAddr {
    if state.config.trust_cloudflare_ip
        && let Some(address) = headers
            .get("cf-connecting-ip")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.trim().parse().ok())
    {
        return address;
    }
    peer.ip()
}

fn random_token(bytes: usize) -> String {
    let mut buffer = vec![0; bytes];
    rand::thread_rng().fill_bytes(&mut buffer);
    proto::b64::encode(&buffer)
}

fn new_session(connection: &Connection, device: &DeviceRef) -> AppResult<SessionResponse> {
    let token = random_token(32);
    connection.execute(
        "INSERT INTO sessions (token_hash, device_id, created_at) VALUES (?1, ?2, ?3)",
        params![Sha256::digest(token.as_bytes()).to_vec(), device.device_id, now_ms()],
    )?;
    Ok(SessionResponse { user_id: device.user_id.clone(), device_id: device.device_id.clone(), session_token: token })
}

fn check_new_device(device: &NewDevice) -> AppResult<()> {
    if device.signature_key.len() != 32 {
        return Err(AppError::bad_request("bad_key", "Device keys are 32-byte Ed25519 keys."));
    }
    if device.name.is_empty() || device.name.chars().count() > 64 {
        return Err(AppError::bad_request("bad_name", "Device names are 1 to 64 characters."));
    }
    if !matches!(device.platform.as_str(), "linux" | "windows" | "android" | "ios" | "cli") {
        return Err(AppError::bad_request("bad_platform", "Unknown platform."));
    }
    Ok(())
}

fn check_uuid(id: &str) -> AppResult<()> {
    uuid::Uuid::parse_str(id).map(|_| ()).map_err(|_| AppError::bad_request("bad_id", "Ids are UUIDs."))
}

/// The certificate must be signed by `identity_key` and describe exactly this device.
fn check_certificate(
    certificate: &[u8],
    identity_key: &[u8],
    user_id: &str,
    device_id: &str,
    signature_key: &[u8],
) -> AppResult<()> {
    let certificate = DeviceCertificate::verify(certificate, identity_key)
        .map_err(|error| AppError::bad_request("bad_certificate", error.to_string()))?;
    if certificate.user_id != user_id
        || certificate.device_id != device_id
        || certificate.signature_key != signature_key
    {
        return Err(AppError::bad_request("bad_certificate", "The certificate is for another device."));
    }
    Ok(())
}

fn insert_device(
    connection: &Connection,
    user_id: &str,
    device_id: &str,
    device: &NewDevice,
    certificate: &[u8],
) -> AppResult<()> {
    let now = now_ms();
    let inserted = connection.execute(
        "INSERT OR IGNORE INTO devices (device_id, user_id, name, platform, signature_key, certificate, created_at, last_seen)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
        params![device_id, user_id, device.name, device.platform, device.signature_key, certificate, now],
    )?;
    if inserted == 0 {
        return Err(AppError::conflict("device_exists", "That device id or key is already registered."));
    }
    Ok(())
}

/// The newest release of the apps, if the server knows one. Anyone may ask.
async fn updates(State(state): State<AppState>) -> Json<Option<tether_proto::Release>> {
    Json(state.releases.latest())
}

async fn register(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<RegisterRequest>,
) -> AppResult<Json<SessionResponse>> {
    if !proto::valid_username(&request.username) {
        return Err(AppError::bad_request(
            "bad_username",
            "Usernames are 3 to 32 lowercase letters, digits, _ or ., starting with a letter.",
        ));
    }
    if request.identity_key.len() != 32 {
        return Err(AppError::bad_request("bad_key", "Identity keys are 32-byte Ed25519 keys."));
    }
    check_uuid(&request.user_id)?;
    check_uuid(&request.device_id)?;
    check_new_device(&request.device)?;
    check_certificate(
        &request.certificate,
        &request.identity_key,
        &request.user_id,
        &request.device_id,
        &request.device.signature_key,
    )?;
    let address = client_address(&state, &headers, peer);
    if !state.signups.allow(address) {
        return Err(AppError::too_many("Too many new accounts from your network today."));
    }
    let invite_only_default = state.config.signup.invite_only;
    let result = state
        .db
        .call(move |connection| {
            let transaction = connection.transaction()?;
            let invite_only =
                setting(&transaction, "invite_only")?.map(|value| value == "true").unwrap_or(invite_only_default);
            if invite_only {
                let code = request.invite_code.as_deref().unwrap_or_default();
                let used = transaction.execute(
                    "UPDATE invites SET used_by = ?2 WHERE code = ?1 AND used_by IS NULL",
                    params![code, request.user_id],
                )?;
                if used == 0 {
                    return Err(AppError::forbidden("invite_needed", "Signing up needs an invite code right now."));
                }
            }
            let inserted = transaction.execute(
                "INSERT OR IGNORE INTO users (user_id, username, identity_key, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![request.user_id, request.username, request.identity_key, now_ms()],
            )?;
            if inserted == 0 {
                return Err(AppError::conflict("username_taken", "That username is taken."));
            }
            insert_device(&transaction, &request.user_id, &request.device_id, &request.device, &request.certificate)?;
            let device = DeviceRef { user_id: request.user_id, device_id: request.device_id };
            let session = new_session(&transaction, &device)?;
            transaction.commit()?;
            Ok(session)
        })
        .await;
    // A taken username or a missing invite doesn't count against the address.
    let session = result.inspect_err(|_| state.signups.refund(address))?;
    tracing::info!(user = %session.user_id, "account created");
    Ok(Json(session))
}

async fn challenge(
    State(state): State<AppState>,
    Json(request): Json<ChallengeRequest>,
) -> AppResult<Json<ChallengeResponse>> {
    let mut challenge = vec![0; 32];
    rand::thread_rng().fill_bytes(&mut challenge);
    let stored = challenge.clone();
    state
        .db
        .call(move |connection| {
            connection.execute("DELETE FROM challenges WHERE expires_at < ?1", params![now_ms()])?;
            connection.execute(
                "INSERT INTO challenges (challenge, device_id, expires_at) VALUES (?1, ?2, ?3)",
                params![stored, request.device_id, now_ms() + 120_000],
            )?;
            Ok(())
        })
        .await?;
    Ok(Json(ChallengeResponse { challenge }))
}

async fn login(State(state): State<AppState>, Json(request): Json<LoginRequest>) -> AppResult<Json<SessionResponse>> {
    let session = state
        .db
        .call(move |connection| {
            let transaction = connection.transaction()?;
            let found = transaction.execute(
                "DELETE FROM challenges WHERE challenge = ?1 AND device_id = ?2 AND expires_at >= ?3",
                params![request.challenge, request.device_id, now_ms()],
            )?;
            if found == 0 {
                return Err(AppError::unauthorized());
            }
            let device: Option<(String, Vec<u8>)> = transaction
                .query_row(
                    "SELECT d.user_id, d.signature_key FROM devices d JOIN users u ON u.user_id = d.user_id
                     WHERE d.device_id = ?1 AND d.removed = 0 AND u.banned = 0",
                    params![request.device_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let (user_id, key) = device.ok_or_else(AppError::unauthorized)?;
            let key: [u8; 32] = key.try_into().map_err(|_| AppError::unauthorized())?;
            let signature = Signature::from_slice(&request.signature).map_err(|_| AppError::unauthorized())?;
            VerifyingKey::from_bytes(&key)
                .and_then(|key| key.verify(&proto::login_message(&request.challenge), &signature))
                .map_err(|_| AppError::unauthorized())?;
            let session = new_session(&transaction, &DeviceRef { user_id, device_id: request.device_id })?;
            transaction.commit()?;
            Ok(session)
        })
        .await?;
    Ok(Json(session))
}

fn load_user(connection: &Connection, by: &str, value: &str) -> AppResult<UserInfo> {
    let query = format!("SELECT user_id, username, identity_key FROM users WHERE {by} = ?1 AND banned = 0");
    let user = connection
        .query_row(&query, params![value], |row| Ok((row.get::<_, String>(0)?, row.get(1)?, row.get(2)?)))
        .optional()?
        .ok_or_else(|| AppError::not_found("unknown_user", "No such user."))?;
    let devices = connection
        .prepare(
            "SELECT device_id, name, platform, signature_key, certificate FROM devices
             WHERE user_id = ?1 AND removed = 0 ORDER BY created_at",
        )?
        .query_map(params![user.0], |row| {
            Ok(DeviceInfo {
                device_id: row.get(0)?,
                name: row.get(1)?,
                platform: row.get(2)?,
                signature_key: row.get(3)?,
                certificate: row.get(4)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(UserInfo { user_id: user.0, username: user.1, identity_key: user.2, devices })
}

async fn user_by_name(
    State(state): State<AppState>,
    _auth: Auth,
    Path(username): Path<String>,
) -> AppResult<Json<UserInfo>> {
    let username = username.to_lowercase();
    Ok(Json(state.db.call(move |connection| load_user(connection, "username", &username)).await?))
}

async fn user_by_id(
    State(state): State<AppState>,
    _auth: Auth,
    Path(user_id): Path<String>,
) -> AppResult<Json<UserInfo>> {
    Ok(Json(state.db.call(move |connection| load_user(connection, "user_id", &user_id)).await?))
}

/// Parse and check a key package: valid, and made by the uploading device.
fn check_key_package(crypto: &RustCrypto, bytes: &[u8], caller: &DeviceRef, signature_key: &[u8]) -> AppResult<bool> {
    let key_package = KeyPackageIn::tls_deserialize_exact(bytes)
        .map_err(|_| AppError::bad_request("bad_key_package", "Malformed key package."))?
        .validate(crypto, ProtocolVersion::Mls10)
        .map_err(|error| AppError::bad_request("bad_key_package", format!("Invalid key package: {error}")))?;
    let leaf = key_package.leaf_node();
    let identity = BasicCredential::try_from(leaf.credential().clone())
        .ok()
        .and_then(|credential| proto::parse_credential_identity(credential.identity()));
    if identity != Some((caller.user_id.clone(), caller.device_id.clone()))
        || leaf.signature_key().as_slice() != signature_key
    {
        return Err(AppError::bad_request("bad_key_package", "That key package isn't for this device."));
    }
    Ok(key_package.last_resort())
}

async fn upload_key_packages(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Json(request): Json<UploadKeyPackages>,
) -> AppResult<StatusCode> {
    if request.key_packages.len() > MAX_KEY_PACKAGES as usize {
        return Err(AppError::bad_request("too_many", "Upload at most 200 key packages at once."));
    }
    let crypto = state.crypto.clone();
    let deliveries = state
        .db
        .call(move |connection| {
            let signature_key: Vec<u8> = connection.query_row(
                "SELECT signature_key FROM devices WHERE device_id = ?1",
                params![caller.device_id],
                |row| row.get(0),
            )?;
            for key_package in &request.key_packages {
                if check_key_package(&crypto, key_package, &caller, &signature_key)? {
                    return Err(AppError::bad_request("bad_key_package", "Send last-resort key packages separately."));
                }
            }
            if let Some(last_resort) = &request.last_resort
                && !check_key_package(&crypto, last_resort, &caller, &signature_key)?
            {
                return Err(AppError::bad_request(
                    "bad_key_package",
                    "The last-resort key package isn't marked as one.",
                ));
            }
            let transaction = connection.transaction()?;
            let stored: i64 = transaction.query_row(
                "SELECT COUNT(*) FROM key_packages WHERE device_id = ?1 AND last_resort = 0",
                params![caller.device_id],
                |row| row.get(0),
            )?;
            if stored + request.key_packages.len() as i64 > MAX_KEY_PACKAGES {
                return Err(AppError::bad_request("too_many", "This device already has enough key packages."));
            }
            for key_package in &request.key_packages {
                transaction.execute(
                    "INSERT INTO key_packages (device_id, data, last_resort) VALUES (?1, ?2, 0)",
                    params![caller.device_id, key_package],
                )?;
            }
            if let Some(last_resort) = &request.last_resort {
                transaction.execute(
                    "DELETE FROM key_packages WHERE device_id = ?1 AND last_resort = 1",
                    params![caller.device_id],
                )?;
                transaction.execute(
                    "INSERT INTO key_packages (device_id, data, last_resort) VALUES (?1, ?2, 1)",
                    params![caller.device_id, last_resort],
                )?;
            }
            // A newly linked device is ready to be added: tell the account's other devices.
            let mut deliveries = Vec::new();
            let announce = transaction.execute(
                "UPDATE devices SET announced = 1 WHERE device_id = ?1 AND announced = 0",
                params![caller.device_id],
            )? > 0;
            if announce {
                let others: Vec<String> = transaction
                    .prepare("SELECT device_id FROM devices WHERE user_id = ?1 AND device_id != ?2 AND removed = 0")?
                    .query_map(params![caller.user_id, caller.device_id], |row| row.get(0))?
                    .collect::<Result<_, _>>()?;
                for other in others {
                    deliveries.push(ds::enqueue(
                        &transaction,
                        &other,
                        InboxKind::DeviceAdded,
                        "",
                        &caller,
                        caller.device_id.as_bytes(),
                        false,
                    )?);
                }
            }
            transaction.commit()?;
            Ok(deliveries)
        })
        .await?;
    state.deliver(deliveries).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn key_package_count(State(state): State<AppState>, Auth(caller): Auth) -> AppResult<Json<KeyPackageCount>> {
    let (count, last_resort) = state
        .db
        .call(move |connection| {
            Ok(connection.query_row(
                "SELECT COALESCE(SUM(last_resort = 0), 0), COALESCE(SUM(last_resort = 1), 0)
                 FROM key_packages WHERE device_id = ?1",
                params![caller.device_id],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
            )?)
        })
        .await?;
    Ok(Json(KeyPackageCount { count: count as u32, has_last_resort: last_resort > 0 }))
}

async fn claim_key_packages(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Json(request): Json<ClaimKeyPackages>,
) -> AppResult<Json<ClaimedKeyPackages>> {
    if request.user_ids.len() > 100 {
        return Err(AppError::bad_request("too_many", "Claim for at most 100 users at once."));
    }
    let claimed = state
        .db
        .call(move |connection| {
            let transaction = connection.transaction()?;
            let mut claimed = Vec::new();
            for user_id in &request.user_ids {
                let blocked = transaction
                    .query_row(
                        "SELECT 1 FROM blocks WHERE user_id = ?1 AND blocked_user_id = ?2",
                        params![user_id, caller.user_id],
                        |_| Ok(()),
                    )
                    .optional()?
                    .is_some();
                if blocked {
                    continue;
                }
                let devices: Vec<String> = transaction
                    .prepare(
                        "SELECT d.device_id FROM devices d JOIN users u ON u.user_id = d.user_id
                         WHERE d.user_id = ?1 AND d.removed = 0 AND u.banned = 0 AND d.device_id != ?2",
                    )?
                    .query_map(params![user_id, caller.device_id], |row| row.get(0))?
                    .collect::<Result<_, _>>()?;
                for device_id in devices {
                    if !request.device_ids.is_empty() && !request.device_ids.contains(&device_id) {
                        continue;
                    }
                    let key_package: Option<(i64, Vec<u8>, bool)> = transaction
                        .query_row(
                            "SELECT id, data, last_resort FROM key_packages WHERE device_id = ?1
                             ORDER BY last_resort ASC, id ASC LIMIT 1",
                            params![device_id],
                            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                        )
                        .optional()?;
                    let Some((id, data, last_resort)) = key_package else {
                        continue;
                    };
                    if !last_resort {
                        transaction.execute("DELETE FROM key_packages WHERE id = ?1", params![id])?;
                    }
                    claimed.push(ClaimedKeyPackage { user_id: user_id.clone(), device_id, key_package: data });
                }
            }
            transaction.commit()?;
            Ok(claimed)
        })
        .await?;
    Ok(Json(ClaimedKeyPackages { key_packages: claimed }))
}

async fn create_group(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Json(request): Json<CreateGroup>,
) -> AppResult<StatusCode> {
    let crypto = state.crypto.clone();
    state.db.call(move |connection| ds::create_group(connection, &crypto, &caller, &request.group_info)).await?;
    Ok(StatusCode::CREATED)
}

async fn send_commit(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Path(group_id): Path<String>,
    Json(request): Json<SendCommit>,
) -> AppResult<Json<CommitAccepted>> {
    let crypto = state.crypto.clone();
    let (epoch, deliveries) = state
        .db
        .call(move |connection| {
            ds::commit(connection, &crypto, &caller, &group_id, &request.commit, request.welcome.as_deref())
        })
        .await?;
    state.deliver(deliveries).await;
    Ok(Json(CommitAccepted { epoch }))
}

async fn group_status(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Path(group_id): Path<String>,
) -> AppResult<Json<GroupStatus>> {
    let epoch = state.db.call(move |connection| ds::status(connection, &caller, &group_id)).await?;
    Ok(Json(GroupStatus { epoch }))
}

async fn send_proposal(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Path(group_id): Path<String>,
    Json(request): Json<SendProposal>,
) -> AppResult<StatusCode> {
    let crypto = state.crypto.clone();
    let deliveries = state
        .db
        .call(move |connection| ds::proposal(connection, &crypto, &caller, &group_id, &request.proposal))
        .await?;
    state.deliver(deliveries).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn send_message(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Path(group_id): Path<String>,
    Json(request): Json<SendMessage>,
) -> AppResult<Json<MessageAccepted>> {
    let inbox_limit = state.config.quota.inbox_items as i64;
    let (deliveries, server_time) = state
        .db
        .call(move |connection| {
            let (deliveries, server_time) =
                ds::application_message(connection, &caller, &group_id, &request.message, request.ring, request.quiet)?;
            // Don't let anyone fill a device's inbox without bound.
            for delivery in &deliveries {
                let waiting: i64 = connection.query_row(
                    "SELECT COUNT(*) FROM inbox WHERE device_id = ?1",
                    params![delivery.device_id],
                    |row| row.get(0),
                )?;
                if waiting > inbox_limit {
                    connection.execute(
                        "DELETE FROM inbox WHERE device_id = ?1 AND kind = 'message' AND seq IN
                         (SELECT seq FROM inbox WHERE device_id = ?1 AND kind = 'message' ORDER BY seq LIMIT ?2)",
                        params![delivery.device_id, waiting - inbox_limit],
                    )?;
                }
            }
            Ok((deliveries, server_time))
        })
        .await?;
    state.deliver(deliveries).await;
    Ok(Json(MessageAccepted { server_time }))
}

/// Pass a short-lived signal to the group's connected devices. Nothing is
/// stored and nobody is woken.
async fn send_signal(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Path(group_id): Path<String>,
    Json(request): Json<SendSignal>,
) -> AppResult<StatusCode> {
    if request.payload.is_empty() || request.payload.len() > proto::MAX_SIGNAL_SIZE {
        return Err(AppError::bad_request("bad_signal", "Signals are 1 to 1024 bytes."));
    }
    let sender = caller.clone();
    let group = group_id.clone();
    let recipients = state.db.call(move |connection| ds::signal_recipients(connection, &sender, &group)).await?;
    for device_id in recipients {
        state.notifier.signal(
            &device_id,
            StreamEvent::Signal {
                group_id: group_id.clone(),
                sender_user_id: caller.user_id.clone(),
                sender_device_id: caller.device_id.clone(),
                payload: request.payload.clone(),
            },
        );
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(serde::Deserialize)]
struct InboxQuery {
    #[serde(default)]
    after: u64,
}

fn inbox_kind(text: &str) -> InboxKind {
    serde_json::from_value(serde_json::Value::String(text.to_owned())).unwrap_or(InboxKind::Message)
}

async fn inbox(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Query(query): Query<InboxQuery>,
) -> AppResult<Json<InboxPage>> {
    let page = state
        .db
        .call(move |connection| {
            let mut items: Vec<InboxItem> = connection
                .prepare(
                    "SELECT seq, kind, group_id, sender_user_id, sender_device_id, payload, server_time
                     FROM inbox WHERE device_id = ?1 AND seq > ?2 ORDER BY seq LIMIT ?3",
                )?
                .query_map(params![caller.device_id, query.after as i64, INBOX_PAGE + 1], |row| {
                    Ok(InboxItem {
                        seq: row.get::<_, i64>(0)? as u64,
                        kind: inbox_kind(&row.get::<_, String>(1)?),
                        group_id: row.get(2)?,
                        sender_user_id: row.get(3)?,
                        sender_device_id: row.get(4)?,
                        payload: row.get(5)?,
                        server_time: row.get(6)?,
                    })
                })?
                .collect::<Result<_, _>>()?;
            let more = items.len() as i64 > INBOX_PAGE;
            items.truncate(INBOX_PAGE as usize);
            Ok(InboxPage { items, more })
        })
        .await?;
    Ok(Json(page))
}

async fn ack_inbox(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Json(request): Json<AckInbox>,
) -> AppResult<StatusCode> {
    state
        .db
        .call(move |connection| {
            connection.execute(
                "DELETE FROM inbox WHERE device_id = ?1 AND seq <= ?2",
                params![caller.device_id, request.seq as i64],
            )?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn stream(State(state): State<AppState>, Auth(caller): Auth, upgrade: WebSocketUpgrade) -> Response {
    let subscription = state.notifier.subscribe(&caller.device_id);
    upgrade.on_upgrade(move |socket| run_stream(socket, subscription))
}

async fn run_stream(mut socket: WebSocket, subscription: crate::notify::Subscription) {
    let crate::notify::Subscription { seq: mut receiver, mut signals } = subscription;
    let mut ping = tokio::time::interval(Duration::from_secs(25));
    // Tell the device to check its inbox once when it connects.
    let hello = serde_json::to_string(&StreamEvent::Inbox { seq: *receiver.borrow() }).unwrap_or_default();
    if socket.send(Message::Text(hello.into())).await.is_err() {
        return;
    }
    loop {
        tokio::select! {
            changed = receiver.changed() => {
                if changed.is_err() {
                    break;
                }
                let seq = *receiver.borrow_and_update();
                let event = serde_json::to_string(&StreamEvent::Inbox { seq }).unwrap_or_default();
                if socket.send(Message::Text(event.into())).await.is_err() {
                    break;
                }
            }
            signal = signals.recv() => {
                match signal {
                    Ok(event) => {
                        let event = serde_json::to_string(&event).unwrap_or_default();
                        if socket.send(Message::Text(event.into())).await.is_err() {
                            break;
                        }
                    }
                    // Fell behind: those signals are stale anyway.
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
            _ = ping.tick() => {
                if socket.send(Message::Ping(Bytes::new())).await.is_err() {
                    break;
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    Some(Ok(_)) => {}
                }
            }
        }
    }
}

async fn upload_blob(State(state): State<AppState>, Auth(caller): Auth, body: Bytes) -> AppResult<Json<BlobUploaded>> {
    if body.is_empty() {
        return Err(AppError::bad_request("empty", "The attachment is empty."));
    }
    let size = body.len() as i64;
    let quota = state.config.quota.storage_bytes as i64;
    let blob_id = random_token(16);
    let id = blob_id.clone();
    let user_id = caller.user_id.clone();
    state
        .db
        .call(move |connection| {
            let updated = connection.execute(
                "UPDATE users SET storage_used = storage_used + ?2 WHERE user_id = ?1 AND storage_used + ?2 <= ?3",
                params![user_id, size, quota],
            )?;
            if updated == 0 {
                return Err(AppError::forbidden(
                    "quota",
                    "Your attachment space is full. Old attachments expire after a while.",
                ));
            }
            connection.execute(
                "INSERT INTO blobs (blob_id, owner_user_id, size, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![id, user_id, size, now_ms()],
            )?;
            Ok(())
        })
        .await?;
    let directory = state.blob_dir();
    tokio::fs::create_dir_all(&directory).await.map_err(AppError::internal)?;
    tokio::fs::write(directory.join(&blob_id), &body).await.map_err(AppError::internal)?;
    Ok(Json(BlobUploaded { blob_id }))
}

/// Whether `blob_id` (if any) is one of this user's uploads.
fn check_own_blob(connection: &Connection, blob_id: Option<&str>, user_id: &str) -> AppResult<()> {
    let Some(blob_id) = blob_id else { return Ok(()) };
    let theirs: bool = connection.query_row(
        "SELECT count(*) > 0 FROM blobs WHERE blob_id = ?1 AND owner_user_id = ?2",
        params![blob_id, user_id],
        |row| row.get(0),
    )?;
    if theirs { Ok(()) } else { Err(AppError::not_found("unknown_blob", "No such upload.")) }
}

/// Keep one of the caller's uploads as their profile picture (or none).
async fn set_picture(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Json(request): Json<SetPicture>,
) -> AppResult<StatusCode> {
    state
        .db
        .call(move |connection| {
            check_own_blob(connection, request.blob_id.as_deref(), &caller.user_id)?;
            connection.execute(
                "UPDATE users SET picture_blob_id = ?2 WHERE user_id = ?1",
                params![caller.user_id, request.blob_id],
            )?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Keep one of the caller's uploads as a group's picture (or none). Any
/// member may change it; the picture itself is encrypted for the group.
async fn set_group_picture(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Path(group_id): Path<String>,
    Json(request): Json<SetPicture>,
) -> AppResult<StatusCode> {
    ds::parse_group_id(&group_id)?;
    state
        .db
        .call(move |connection| {
            if !ds::is_member(connection, &group_id, &caller.device_id)? {
                return Err(AppError::forbidden("not_member", "You're not in this conversation."));
            }
            check_own_blob(connection, request.blob_id.as_deref(), &caller.user_id)?;
            connection.execute(
                "UPDATE groups SET picture_blob_id = ?2 WHERE group_id = ?1",
                params![group_id, request.blob_id],
            )?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn download_blob(State(state): State<AppState>, _auth: Auth, Path(blob_id): Path<String>) -> AppResult<Response> {
    if blob_id.len() != 22 || !blob_id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return Err(AppError::not_found("unknown_blob", "No such attachment."));
    }
    let bytes = tokio::fs::read(state.blob_dir().join(&blob_id))
        .await
        .map_err(|_| AppError::not_found("unknown_blob", "No such attachment, or it expired."))?;
    Ok(([(header::CONTENT_TYPE, "application/octet-stream")], Body::from(bytes)).into_response())
}

async fn register_push(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Json(request): Json<RegisterPush>,
) -> AppResult<StatusCode> {
    if !matches!(request.service.as_str(), "fcm" | "apns" | "none") {
        return Err(AppError::bad_request("bad_service", "Push service must be fcm, apns or none."));
    }
    state
        .db
        .call(move |connection| {
            connection.execute(
                "UPDATE devices SET push_service = ?2, push_token = ?3, voip_token = ?4 WHERE device_id = ?1",
                params![caller.device_id, request.service, request.token, request.voip_token],
            )?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn call_token(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Json(request): Json<CallTokenRequest>,
) -> AppResult<Json<CallToken>> {
    let Some(livekit) = state.config.livekit.clone() else {
        return Err(AppError::new(StatusCode::SERVICE_UNAVAILABLE, "calls_off", "Calls aren't set up on this server."));
    };
    if request.call_id.len() != 32 || !request.call_id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(AppError::bad_request("bad_call_id", "Call ids are 32 hex digits."));
    }
    ds::parse_group_id(&request.group_id)?;
    let (group_id, device_id) = (request.group_id.clone(), caller.device_id.clone());
    let (member, username) = state
        .db
        .call(move |connection| {
            let member = ds::is_member(connection, &group_id, &device_id)?;
            let username: String = connection.query_row(
                "SELECT u.username FROM users u JOIN devices d ON d.user_id = u.user_id WHERE d.device_id = ?1",
                params![device_id],
                |row| row.get(0),
            )?;
            Ok((member, username))
        })
        .await?;
    if !member {
        return Err(AppError::forbidden("not_member", "You're not in this conversation."));
    }
    let room = format!("tether-{}-{}", request.group_id, request.call_id.to_lowercase());
    let identity = proto::credential_identity(&caller.user_id, &caller.device_id);
    livekit::ensure_room(&state.http, &livekit, &room).await?;
    let token = livekit::join_token(&livekit, &room, &identity, &username)?;
    Ok(Json(CallToken { url: livekit.ws_url, token, room, identity }))
}

async fn start_link(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<LinkRequest>,
) -> AppResult<Json<LinkCreated>> {
    if request.ephemeral_key.len() != 32 {
        return Err(AppError::bad_request("bad_key", "Link keys are 32-byte X25519 keys."));
    }
    if !state.links.allow(client_address(&state, &headers, peer)) {
        return Err(AppError::too_many("Too many device links from your network. Wait a bit."));
    }
    let link_id = random_token(16);
    let id = link_id.clone();
    state
        .db
        .call(move |connection| {
            connection.execute("DELETE FROM links WHERE expires_at < ?1", params![now_ms()])?;
            connection.execute(
                "INSERT INTO links (link_id, ephemeral_key, expires_at) VALUES (?1, ?2, ?3)",
                params![id, request.ephemeral_key, now_ms() + 10 * 60_000],
            )?;
            Ok(())
        })
        .await?;
    Ok(Json(LinkCreated { link_id }))
}

/// A link that hasn't expired: `(ephemeral_key, sealed, approver_user_id)`.
type LiveLink = (Vec<u8>, Option<Vec<u8>>, Option<String>);

fn live_link(connection: &Connection, link_id: &str) -> AppResult<LiveLink> {
    connection
        .query_row(
            "SELECT ephemeral_key, sealed, approver_user_id FROM links WHERE link_id = ?1 AND expires_at >= ?2",
            params![link_id, now_ms()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?
        .ok_or_else(|| AppError::not_found("unknown_link", "That link code expired. Start again on the new device."))
}

async fn link_info(
    State(state): State<AppState>,
    _auth: Auth,
    Path(link_id): Path<String>,
) -> AppResult<Json<LinkInfo>> {
    let (ephemeral_key, sealed, _) = state.db.call(move |connection| live_link(connection, &link_id)).await?;
    if sealed.is_some() {
        return Err(AppError::conflict("link_used", "That link code was already used."));
    }
    Ok(Json(LinkInfo { ephemeral_key }))
}

async fn approve_link(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Path(link_id): Path<String>,
    Json(request): Json<LinkApproval>,
) -> AppResult<StatusCode> {
    if request.sealed.len() > 4096 {
        return Err(AppError::bad_request("too_big", "The sealed link answer is too big."));
    }
    state
        .db
        .call(move |connection| {
            let updated = connection.execute(
                "UPDATE links SET sealed = ?2, approver_user_id = ?3
                 WHERE link_id = ?1 AND sealed IS NULL AND expires_at >= ?4",
                params![link_id, request.sealed, caller.user_id, now_ms()],
            )?;
            if updated == 0 {
                return Err(AppError::not_found("unknown_link", "That link code expired or was used."));
            }
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn link_sealed(State(state): State<AppState>, Path(link_id): Path<String>) -> AppResult<Json<LinkApproval>> {
    let (_, sealed, _) = state.db.call(move |connection| live_link(connection, &link_id)).await?;
    let sealed = sealed.ok_or_else(|| AppError::new(StatusCode::ACCEPTED, "pending", "Not approved yet."))?;
    Ok(Json(LinkApproval { sealed }))
}

async fn complete_link(
    State(state): State<AppState>,
    Path(link_id): Path<String>,
    Json(request): Json<LinkComplete>,
) -> AppResult<Json<SessionResponse>> {
    check_uuid(&request.device_id)?;
    check_new_device(&request.device)?;
    let session = state
        .db
        .call(move |connection| {
            let transaction = connection.transaction()?;
            let (_, sealed, approver) = live_link(&transaction, &link_id)?;
            if sealed.is_none() || approver.as_deref() != Some(request.user_id.as_str()) {
                return Err(AppError::forbidden("link_not_approved", "This link wasn't approved for that account."));
            }
            let identity_key: Vec<u8> = transaction.query_row(
                "SELECT identity_key FROM users WHERE user_id = ?1 AND banned = 0",
                params![request.user_id],
                |row| row.get(0),
            )?;
            check_certificate(
                &request.certificate,
                &identity_key,
                &request.user_id,
                &request.device_id,
                &request.device.signature_key,
            )?;
            insert_device(&transaction, &request.user_id, &request.device_id, &request.device, &request.certificate)?;
            transaction.execute("DELETE FROM links WHERE link_id = ?1", params![link_id])?;
            // The other devices hear about it once it has key packages (see upload_key_packages).
            transaction.execute("UPDATE devices SET announced = 0 WHERE device_id = ?1", params![request.device_id])?;
            let device = DeviceRef { user_id: request.user_id.clone(), device_id: request.device_id.clone() };
            let session = new_session(&transaction, &device)?;
            transaction.commit()?;
            Ok(session)
        })
        .await?;
    Ok(Json(session))
}

async fn block(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Json(request): Json<BlockRequest>,
) -> AppResult<StatusCode> {
    state
        .db
        .call(move |connection| {
            connection.execute(
                "INSERT OR IGNORE INTO blocks (user_id, blocked_user_id) VALUES (?1, ?2)",
                params![caller.user_id, request.user_id],
            )?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn unblock(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Json(request): Json<BlockRequest>,
) -> AppResult<StatusCode> {
    state
        .db
        .call(move |connection| {
            connection.execute(
                "DELETE FROM blocks WHERE user_id = ?1 AND blocked_user_id = ?2",
                params![caller.user_id, request.user_id],
            )?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
