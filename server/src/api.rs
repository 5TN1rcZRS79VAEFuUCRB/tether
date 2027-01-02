//! The HTTP API.

use std::{
    net::{IpAddr, SocketAddr},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{
        ConnectInfo, FromRequestParts, Path, Query, Request, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, HeaderValue, StatusCode, header, request::Parts},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use futures_util::StreamExt;
use hmac::{Hmac, Mac};
use openmls::prelude::{tls_codec::Deserialize as _, *};
use openmls_rust_crypto::RustCrypto;
use rand::RngCore;
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};
use tether_proto::{
    self as proto, AckInbox, BackupSince, BackupStatus, BlobUploaded, BlockRequest, CallGoingOn, CallToken,
    CallTokenRequest, ChallengeRequest, ChallengeResponse, ChangeUsername, ClaimKeyPackages, ClaimedKeyPackage,
    ClaimedKeyPackages, CommitAccepted, CreateGroup, DeleteAccount, DeviceEvent, DeviceInfo, GroupStatus, InboxItem,
    InboxKind, InboxPage, KeyPackageCount, LinkApproval, LinkComplete, LinkCreated, LinkInfo, LinkRequest,
    LoginRequest, MessageAccepted, NewDevice, OngoingCall, OngoingCallRequest, OwnDevice, PassPush, PushThrough,
    PushTickets, PushTicketsRequest, RecoverInfo, RecoverRequest, RecoverStart, RegisterPush, RegisterRequest,
    ReportRequest, SendCommit, SendMessage, SendProposal, SendSignal, ServerInfo, SessionResponse, SetBackup,
    SetPicture, SetRecovery, StreamEvent, UploadKeyPackages, UserInfo, Wake, cert::DeviceCertificate,
};
use tokio::io::AsyncWriteExt;
use tower_http::services::ServeFile;

use crate::{
    admin,
    config::Config,
    db::{Db, now_ms, setting},
    ds::{self, Delivery, DeviceRef},
    error::{AppError, AppResult},
    limits::{Allowance, Going, RateLimiter, Underway},
    livekit,
    notify::{InUse, Notifier, Usage},
    push::{Pusher, Sent},
    tickets::Tickets,
};

/// Key packages one device may keep on the server.
const MAX_KEY_PACKAGES: i64 = 200;
/// How long a key package has to be good for yet to count, in seconds.
/// Everyone in a group checks it when they hear that somebody was added,
/// which may be weeks later.
const KEY_PACKAGE_MARGIN: u64 = 28 * 24 * 60 * 60;
/// Inbox items returned per request.
const INBOX_PAGE: usize = 200;
/// Fewer when they're big: from here on (bytes) the rest comes next time. On
/// a slow connection a device would never get all of it before it gives up.
const INBOX_PAGE_BYTES: usize = 1_000_000;
/// What may wait for one device, in bytes.
const INBOX_BYTES: i64 = 512 * 1024 * 1024;
/// Devices one account may have.
const MAX_DEVICES: i64 = 50;
/// Connections one device may have. A phone that keeps losing its connection
/// leaves some behind that take a minute to be noticed.
const STREAMS_AT_ONCE: usize = 100;
/// Files one account may be uploading at the same time, with those that broke
/// off and weren't noticed yet.
const UPLOADS_AT_ONCE: usize = 30;

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub config: Arc<Config>,
    pub notifier: Notifier,
    pub in_use: InUse,
    pub pusher: Pusher,
    pub signups: RateLimiter,
    /// Sign-ups from everywhere together.
    pub all_signups: RateLimiter,
    pub links: RateLimiter,
    /// Attempts at the recovery endpoints, per address.
    pub recoveries: RateLimiter,
    /// Everything an account asks for.
    pub requests: Allowance,
    /// The link codes an account tries.
    pub codes: Allowance,
    /// The calls an account joins.
    pub call_tokens: Allowance,
    /// For waking phones for other servers, if this one does that.
    pub passing: Option<Arc<Passing>>,
    pub uploads: Underway,
    pub streams: Underway,
    pub challenges: Challenges,
    pub crypto: Arc<RustCrypto>,
    pub http: reqwest::Client,
    pub releases: crate::releases::Releases,
    /// When each person last sent anything (a read receipt counts) to each
    /// conversation: whether they looked at a held message. In memory only.
    pub activity: Activity,
    /// What devices sent lately, in case one sends it again.
    pub accepted: Accepted,
    /// Which conversations each phone was woken to notify about, so that
    /// reading one elsewhere can take those notifications back.
    pub shown: Shown,
    /// Who's in which call.
    pub calls: livekit::Calls,
}

/// Waking phones for other servers, and how much of it there may be.
pub struct Passing {
    pub tickets: Tickets,
    /// The tickets given out, per address.
    pub given: RateLimiter,
    /// The pushes, per address they come from...
    pub from: Allowance,
    /// ...and per phone they go to: as many as a server sends by itself,
    /// and calls.
    pub to: Allowance,
    pub rings: Allowance,
}

impl Passing {
    pub fn new(tickets: Tickets) -> Self {
        Self {
            tickets,
            given: RateLimiter::new(200, Duration::from_secs(3600)),
            from: Allowance::new(1000, 50.0),
            to: Allowance::new(60, 1.0),
            rings: Allowance::new(20, 1.0 / 30.0),
        }
    }
}

#[derive(Clone, Default)]
pub struct Shown(Arc<std::sync::Mutex<std::collections::HashMap<(String, String), Instant>>>);

impl Shown {
    /// Long enough for any notification anyone would still have up.
    const KEPT: Duration = Duration::from_secs(3 * 24 * 3600);

    fn lock(&self) -> std::sync::MutexGuard<'_, std::collections::HashMap<(String, String), Instant>> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn add(&self, device_id: &str, group_id: &str) {
        let mut shown = self.lock();
        if shown.len() > 10_000 {
            shown.retain(|_, at| at.elapsed() < Self::KEPT);
        }
        shown.insert((device_id.to_owned(), group_id.to_owned()), Instant::now());
    }

    /// Whether the device may show a notification for the conversation,
    /// forgetting it: it's dealt with either way.
    fn take(&self, device_id: &str, group_id: &str) -> bool {
        self.lock().remove(&(device_id.to_owned(), group_id.to_owned())).is_some_and(|at| at.elapsed() < Self::KEPT)
    }
}

/// When what a device sent was accepted, by `SendMessage::once`. In memory
/// only: after a restart, something may get passed on a second time, which
/// the apps notice themselves.
#[derive(Clone, Default)]
pub struct Accepted(Arc<std::sync::Mutex<std::collections::HashMap<(String, String), i64>>>);

impl Accepted {
    /// Longer than the apps keep trying.
    const KEPT_MS: i64 = 25 * 3600 * 1000;

    fn find(&self, device_id: &str, once: &str) -> Option<i64> {
        let accepted = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        accepted.get(&(device_id.to_owned(), once.to_owned())).copied()
    }

    fn add(&self, device_id: &str, once: &str, at: i64) {
        let mut accepted = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        // Not all of them each time, however many there are.
        if accepted.len() >= 10_000 && accepted.len() == accepted.capacity() {
            accepted.retain(|_, when| at - *when < Self::KEPT_MS);
        }
        accepted.insert((device_id.to_owned(), once.to_owned()), at);
    }
}

/// What devices sign to log in. Anyone may ask for one, so nothing is kept
/// for those: each says itself until when it's good, sealed for one device
/// with a key only this server has, and only until it's started again.
#[derive(Clone)]
pub struct Challenges {
    key: [u8; 32],
    /// The ones that were used, and until when they'd be good.
    used: Arc<std::sync::Mutex<std::collections::HashMap<Vec<u8>, i64>>>,
}

impl Default for Challenges {
    fn default() -> Self {
        Self { key: rand::random(), used: Default::default() }
    }
}

impl Challenges {
    const GOOD_FOR_MS: i64 = 120_000;
    /// Something random, then the time.
    const START: usize = 24;

    fn seal(&self, device_id: &str, start: &[u8]) -> Hmac<Sha256> {
        let mut seal = <Hmac<Sha256> as Mac>::new_from_slice(&self.key).expect("any length will do");
        seal.update(start);
        seal.update(device_id.as_bytes());
        seal
    }

    fn give(&self, device_id: &str) -> Vec<u8> {
        let mut challenge = vec![0; 16];
        rand::thread_rng().fill_bytes(&mut challenge);
        challenge.extend_from_slice(&(now_ms() + Self::GOOD_FOR_MS).to_be_bytes());
        let seal = self.seal(device_id, &challenge).finalize().into_bytes();
        challenge.extend_from_slice(&seal);
        challenge
    }

    /// Until when it's good, if it was given to this device.
    fn good(&self, device_id: &str, challenge: &[u8]) -> Option<i64> {
        let (start, seal) = challenge.split_at_checked(Self::START)?;
        self.seal(device_id, start).verify_slice(seal).ok()?;
        let until = i64::from_be_bytes(start[16..].try_into().ok()?);
        (until >= now_ms()).then_some(until)
    }

    /// `false` if it was used before.
    fn use_up(&self, challenge: &[u8], until: i64) -> bool {
        let mut used = self.used.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let now = now_ms();
        used.retain(|_, until| *until >= now);
        used.insert(challenge.to_vec(), until).is_none()
    }
}

#[derive(Clone, Default)]
pub struct Activity(Arc<std::sync::Mutex<std::collections::HashMap<(String, String), i64>>>);

impl Activity {
    fn record(&self, user_id: &str, group_id: &str, at: i64) {
        let mut seen = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        // Old entries can't matter to a hold any more.
        if seen.len() > 10_000 {
            seen.retain(|_, when| at - *when < 3_600_000);
        }
        seen.insert((user_id.to_owned(), group_id.to_owned()), at);
    }

    fn since(&self, user_id: &str, group_id: &str, at: i64) -> bool {
        let seen = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        seen.get(&(user_id.to_owned(), group_id.to_owned())).is_some_and(|when| *when > at)
    }
}

impl AppState {
    pub fn blob_dir(&self) -> PathBuf {
        self.config.data_dir.join("blobs")
    }

    /// A message held back from a phone: if its owner hasn't been to the
    /// conversation since and the phone hasn't fetched it, announce it now.
    async fn announce_later(self, mut delivery: Delivery) {
        let Some(held) = delivery.held.take() else { return };
        tokio::time::sleep(Duration::from_secs(self.config.push.hold_seconds)).await;
        let device = crate::ds::short(&delivery.device_id).to_owned();
        if self.activity.since(&held.user_id, &held.group_id, held.server_time) {
            tracing::info!(device, "held message was seen elsewhere");
            // So it isn't announced either when the server is started again.
            let seen = "UPDATE inbox SET announce = 0 WHERE seq = ?1";
            let _ = self.db.call(move |connection| Ok(connection.execute(seen, params![delivery.seq as i64])?)).await;
            return;
        }
        let (device_id, seq) = (delivery.device_id.clone(), delivery.seq as i64);
        let waiting = self
            .db
            .call(move |connection| {
                Ok(connection.execute(
                    "UPDATE inbox SET silent = 0 WHERE seq = ?1 AND device_id = ?2
                     AND EXISTS (SELECT 1 FROM devices WHERE device_id = ?2 AND push_service IS NOT NULL)",
                    params![seq, device_id],
                )? > 0)
            })
            .await
            .unwrap_or(false);
        if !waiting {
            return;
        }
        tracing::info!(device, "held message not seen: announcing it");
        delivery.announce = true;
        self.shown.add(&delivery.device_id, &delivery.group_id);
        self.pusher.wake(&self.db, &delivery).await;
    }

    /// What a phone was still to be told of when the server was stopped: held
    /// back, put off, or the push service couldn't take it just then.
    /// `last` is the newest item from before that.
    pub async fn announce_waiting(self, last: i64) {
        // The ones with the app open come back and fetch it by themselves.
        tokio::time::sleep(Duration::from_secs(self.config.push.taken_seconds)).await;
        let since = now_ms() - 24 * 3600 * 1000;
        let waiting = self
            .db
            .call(move |connection| {
                let transaction = connection.transaction()?;
                let waiting: Vec<(String, i64, String)> = transaction
                    .prepare(
                        "SELECT d.device_id, MAX(i.seq), i.group_id FROM devices d
                         JOIN inbox i ON i.device_id = d.device_id AND i.announce = 1
                         WHERE d.push_service IS NOT NULL AND i.server_time > ?1 AND i.seq <= ?2 GROUP BY d.device_id",
                    )?
                    .query_map(params![since, last], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                    .collect::<Result<_, _>>()?;
                for (device_id, seq, _) in &waiting {
                    // Nobody knows any more whether it was seen elsewhere.
                    transaction.execute(
                        "UPDATE inbox SET silent = 0 WHERE device_id = ?1 AND seq <= ?2 AND announce = 1",
                        params![device_id, seq],
                    )?;
                }
                transaction.commit()?;
                Ok(waiting)
            })
            .await;
        for (device_id, seq, group_id) in waiting.unwrap_or_default() {
            tracing::info!(
                device = crate::ds::short(&device_id),
                "announcing what waited while the server was stopped"
            );
            self.shown.add(&device_id, &group_id);
            let delivery = Delivery { announce: true, ..Delivery::new(&device_id, seq as u64, &group_id) };
            self.pusher.wake(&self.db, &delivery).await;
        }
    }

    /// Devices aren't in these conversations any more, so neither in their
    /// calls. Not at once: one that lost track of a group is taken out and put
    /// back in, which mustn't end its call. Whoever is really gone hears
    /// nothing in the meantime, as the others have new keys.
    fn put_out_of_calls(&self, gone: Vec<(String, DeviceRef)>) {
        let Some(livekit) = self.config.livekit.clone().filter(|_| !gone.is_empty()) else { return };
        let (http, db) = (self.http.clone(), self.db.clone());
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(livekit.back_seconds)).await;
            let out = async {
                let gone = db.call(move |connection| ds::still_gone(connection, gone)).await?;
                livekit::put_out(&http, &livekit, &gone).await
            };
            if let Err(error) = out.await {
                tracing::warn!("couldn't put them out of calls: {}", error.body.message);
            }
        });
    }

    /// A message went over the live connection, which a phone may have left
    /// a moment ago without either end knowing: if it's still here after a
    /// while, push after all.
    async fn check_taken(self, delivery: Delivery) {
        tokio::time::sleep(Duration::from_secs(self.config.push.taken_seconds)).await;
        if crate::push::waiting(&self.db, &delivery.device_id, delivery.seq).await {
            tracing::info!(
                device = crate::ds::short(&delivery.device_id),
                "message not taken over the live connection"
            );
            self.shown.add(&delivery.device_id, &delivery.group_id);
            self.pusher.wake(&self.db, &delivery).await;
        }
    }

    /// Wake up devices: over the stream if connected, otherwise by push.
    pub async fn deliver(&self, deliveries: Vec<Delivery>) {
        for delivery in deliveries {
            let connected = self.notifier.notify(&delivery.device_id, delivery.seq);
            if connected && delivery.announce {
                tracing::info!(device = crate::ds::short(&delivery.device_id), "message told over the live connection");
                // An app in the background shows it, and may be gone by the
                // time it's read elsewhere.
                self.shown.add(&delivery.device_id, &delivery.group_id);
                tokio::spawn(self.clone().check_taken(delivery.clone()));
            }
            if !connected && delivery.held.is_some() && !delivery.ring {
                tokio::spawn(self.clone().announce_later(delivery));
            } else if (!connected && !delivery.quiet) || delivery.ring {
                if !delivery.own && !delivery.ring {
                    self.shown.add(&delivery.device_id, &delivery.group_id);
                }
                self.pusher.wake(&self.db, &delivery).await;
            } else if !connected && delivery.own && self.shown.take(&delivery.device_id, &delivery.group_id) {
                // Read on another device (a read receipt is quiet): wake
                // this one just to take its notifications back.
                tracing::info!(device = crate::ds::short(&delivery.device_id), "read elsewhere: tidying notifications");
                let tidy = Delivery { tidy: true, announce: false, ..delivery };
                self.pusher.wake(&self.db, &tidy).await;
            }
        }
    }
}

/// Requests the server turned down, with what was asked: a phone that
/// can't send says only "Not sent", so the reason has to be found here.
async fn note_refusals(request: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let (method, path) = (request.method().clone(), request.uri().path().to_owned());
    let response = next.run(request).await;
    if response.status().is_client_error() || response.status().is_server_error() {
        tracing::info!(%method, %path, status = response.status().as_u16(), "request refused");
    }
    response
}

/// See each request through, also when whoever asked is gone by then: a
/// message that's stored has to be told to the people it's for.
async fn to_the_end(request: axum::extract::Request, next: axum::middleware::Next) -> Response {
    match tokio::spawn(next.run(request)).await {
        Ok(response) => response,
        Err(error) => AppError::internal(error).into_response(),
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/v1/health", get(|| async { "ok" }))
        .route("/v1/server", get(server_info))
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
        .route("/v1/blobs", post(upload_blob))
        .route("/v1/blobs/{blob_id}", get(download_blob))
        .route("/v1/account/picture", put(set_picture))
        .route("/v1/account/username", put(change_username))
        .route("/v1/account/recovery", put(set_recovery).delete(clear_recovery))
        .route("/v1/account/backup", get(backup_status).put(set_backup))
        .route("/v1/account/backup/since", put(set_backup_since))
        .route("/v1/recover/start", post(recover_start))
        .route("/v1/recover/backup", post(recover_backup))
        .route("/v1/recover", post(recover))
        .route("/v1/push", post(register_push))
        .route("/v1/push/tickets", post(push_tickets))
        .route("/v1/push/pass", post(pass_push))
        .route("/v1/calls/token", post(call_token))
        .route("/v1/calls/ongoing", post(ongoing_call))
        .route("/v1/link", post(start_link))
        .route("/v1/link/{link_id}", get(link_info))
        .route("/v1/link/{link_id}/approve", post(approve_link))
        .route("/v1/link/{link_id}/sealed", get(link_sealed))
        .route("/v1/link/{link_id}/complete", post(complete_link))
        .route("/v1/block", post(block))
        .route("/v1/unblock", post(unblock))
        .route("/v1/report", post(report))
        .route("/v1/account/delete", post(delete_account))
        .route("/v1/devices", get(own_devices))
        .route("/v1/devices/{device_id}", delete(remove_device))
        .with_state(state)
        .layer(axum::middleware::from_fn(to_the_end))
        .layer(axum::middleware::from_fn(note_refusals))
}

/// How exactly it's known when a device was last here. Not to the moment, as
/// that would mean writing something down for every request.
const SEEN_EVERY_MS: i64 = 60_000;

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
                        "SELECT d.user_id, d.device_id, d.last_seen FROM sessions s
                         JOIN devices d ON d.device_id = s.device_id
                         JOIN users u ON u.user_id = d.user_id
                         WHERE s.token_hash = ?1 AND d.removed = 0 AND u.banned = 0",
                        params![hash],
                        |row| Ok((DeviceRef { user_id: row.get(0)?, device_id: row.get(1)? }, row.get::<_, i64>(2)?)),
                    )
                    .optional()?;
                let Some((device, seen)) = device else { return Ok(None) };
                let now = now_ms();
                if (now - seen).abs() >= SEEN_EVERY_MS {
                    let seen = connection.execute(
                        "UPDATE devices SET last_seen = ?2 WHERE device_id = ?1",
                        params![device.device_id, now],
                    );
                    // With the disk full, they can still fetch what's here.
                    if let Err(error) = seen {
                        tracing::warn!("couldn't write down when a device was here: {error}");
                    }
                }
                Ok(Some(device))
            })
            .await?
            .ok_or_else(AppError::unauthorized)?;
        if !state.requests.take(&device.user_id) {
            return Err(AppError::busy("That's a lot at once. Wait a moment."));
        }
        Ok(Auth(device))
    }
}

fn client_address(state: &AppState, headers: &HeaderMap, peer: SocketAddr) -> IpAddr {
    let said = if state.config.trust_cloudflare_ip {
        headers.get("cf-connecting-ip").and_then(address)
    } else if state.config.trust_proxy {
        forwarded(headers)
    } else {
        None
    };
    said.unwrap_or_else(|| peer.ip())
}

fn address(value: &HeaderValue) -> Option<IpAddr> {
    value.to_str().ok()?.trim().parse().ok()
}

/// Whom the proxy in front of this server got it from. It adds that to
/// whatever somebody wrote there already.
fn forwarded(headers: &HeaderMap) -> Option<IpAddr> {
    let last = headers.get_all("x-forwarded-for").iter().next_back()?.to_str().ok()?;
    last.rsplit(',').next()?.trim().parse().ok()
}

fn random_token(bytes: usize) -> String {
    let mut buffer = vec![0; bytes];
    rand::thread_rng().fill_bytes(&mut buffer);
    proto::b64::encode(&buffer)
}

/// Sessions kept for one device. It uses only the newest; an older one may
/// still be with a request that's on its way.
const SESSIONS_KEPT: i64 = 10;

fn new_session(connection: &Connection, device: &DeviceRef) -> AppResult<SessionResponse> {
    let token = random_token(32);
    connection.execute(
        "INSERT INTO sessions (token_hash, device_id, created_at) VALUES (?1, ?2, ?3)",
        params![Sha256::digest(token.as_bytes()).to_vec(), device.device_id, now_ms()],
    )?;
    connection.execute(
        "DELETE FROM sessions WHERE device_id = ?1 AND rowid NOT IN
         (SELECT rowid FROM sessions WHERE device_id = ?1 ORDER BY rowid DESC LIMIT ?2)",
        params![device.device_id, SESSIONS_KEPT],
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

/// Only as they're usually written: there are more ways, and one with colons
/// would make a mess of the names devices have in conversations.
fn check_uuid(id: &str) -> AppResult<()> {
    let good = uuid::Uuid::parse_str(id).is_ok_and(|uuid| uuid.hyphenated().to_string() == id);
    if good { Ok(()) } else { Err(AppError::bad_request("bad_id", "Ids are UUIDs.")) }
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
    let there: i64 = connection.query_row(
        "SELECT COUNT(*) FROM devices WHERE user_id = ?1 AND removed = 0",
        params![user_id],
        |row| row.get(0),
    )?;
    if there >= MAX_DEVICES {
        return Err(AppError::conflict("too_many_devices", "This account has too many devices. Remove one first."));
    }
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

/// Anyone may ask, to see whether this is a Tether server.
async fn server_info(State(state): State<AppState>) -> AppResult<Json<ServerInfo>> {
    let default = state.config.signup.invite_only;
    let invite_only = state.db.call(move |connection| Ok(invite_only(connection, default)?)).await?;
    Ok(Json(ServerInfo { tether: env!("CARGO_PKG_VERSION").into(), invite_only }))
}

/// Whether signing up needs an invite code: what the settings say, unless
/// `admin signups` said something else since.
fn invite_only(connection: &Connection, default: bool) -> rusqlite::Result<bool> {
    Ok(setting(connection, "invite_only")?.map_or(default, |value| value == "true"))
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
    const EVERYONE: IpAddr = IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED);
    if !state.all_signups.allow(EVERYONE) {
        state.signups.refund(address);
        tracing::warn!("sign-ups paused: the hourly limit for everyone was reached");
        return Err(AppError::too_many("Lots of people are signing up right now. Try again in an hour."));
    }
    let invite_only_default = state.config.signup.invite_only;
    let result = state
        .db
        .call(move |connection| {
            let transaction = connection.transaction()?;
            if invite_only(&transaction, invite_only_default)? {
                let code = request.invite_code.as_deref().unwrap_or_default();
                let used = transaction.execute(
                    "UPDATE invites SET used_by = ?3 WHERE code IN (?1, ?2) AND used_by IS NULL",
                    params![code, admin::as_written(code), request.user_id],
                )?;
                if used == 0 {
                    let why = match code {
                        "" => "Signing up needs an invite code.",
                        _ => "That invite code isn't right, or it was used already.",
                    };
                    return Err(AppError::forbidden("invite_needed", why));
                }
            }
            let inserted = transaction.execute(
                "INSERT OR IGNORE INTO users (user_id, username, identity_key, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![request.user_id, request.username, request.identity_key, now_ms()],
            )?;
            if inserted == 0 || held(&transaction, &request.username, &request.user_id)? {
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
    let session = result.inspect_err(|_| {
        state.signups.refund(address);
        state.all_signups.refund(EVERYONE);
    })?;
    tracing::info!(user = %session.user_id, "account created");
    Ok(Json(session))
}

async fn challenge(
    State(state): State<AppState>,
    Json(request): Json<ChallengeRequest>,
) -> AppResult<Json<ChallengeResponse>> {
    check_uuid(&request.device_id)?;
    let challenge = state.challenges.give(&request.device_id);
    Ok(Json(ChallengeResponse { challenge }))
}

async fn login(State(state): State<AppState>, Json(request): Json<LoginRequest>) -> AppResult<Json<SessionResponse>> {
    let challenges = state.challenges.clone();
    let until = challenges.good(&request.device_id, &request.challenge).ok_or_else(AppError::unauthorized)?;
    let session = state
        .db
        .call(move |connection| {
            let transaction = connection.transaction()?;
            let device: Option<(String, Vec<u8>, bool, bool)> = transaction
                .query_row(
                    "SELECT d.user_id, d.signature_key, d.removed, u.banned FROM devices d
                     JOIN users u ON u.user_id = d.user_id WHERE d.device_id = ?1",
                    params![request.device_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )
                .optional()?;
            let (user_id, key, removed, banned) = device.ok_or_else(AppError::signed_out)?;
            let key: [u8; 32] = key.try_into().map_err(|_| AppError::unauthorized())?;
            let signature = Signature::from_slice(&request.signature).map_err(|_| AppError::unauthorized())?;
            VerifyingKey::from_bytes(&key)
                .and_then(|key| key.verify(&proto::login_message(&request.challenge), &signature))
                .map_err(|_| AppError::unauthorized())?;
            if removed {
                return Err(AppError::signed_out());
            }
            if banned || !challenges.use_up(&request.challenge, until) {
                return Err(AppError::unauthorized());
            }
            let session = new_session(&transaction, &DeviceRef { user_id, device_id: request.device_id })?;
            transaction.commit()?;
            Ok(session)
        })
        .await?;
    Ok(Json(session))
}

/// Someone's account as `caller` may see it: what others called their devices
/// is their own business.
fn load_user(connection: &Connection, by: &str, value: &str, caller: &DeviceRef) -> AppResult<UserInfo> {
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
                name: if user.0 == caller.user_id { row.get(1)? } else { String::new() },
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
    Auth(caller): Auth,
    Path(username): Path<String>,
) -> AppResult<Json<UserInfo>> {
    let username = username.to_lowercase();
    Ok(Json(state.db.call(move |connection| load_user(connection, "username", &username, &caller)).await?))
}

/// Whether someone else gave up `username` recently: it stays theirs for a
/// while, so nobody can pose as them to the people who knew the old name.
fn held(connection: &Connection, username: &str, user_id: &str) -> AppResult<bool> {
    Ok(connection
        .query_row(
            "SELECT 1 FROM username_holds WHERE username = ?1 AND user_id != ?2 AND until > ?3",
            params![username, user_id, now_ms()],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// How long a username stays held after it's given up, and how often one
/// account may change its own.
const NAME_HOLD_MS: i64 = 30 * 24 * 3600 * 1000;
const RENAME_EVERY_MS: i64 = 7 * 24 * 3600 * 1000;

async fn change_username(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Json(request): Json<ChangeUsername>,
) -> AppResult<StatusCode> {
    let username = request.username.trim().to_lowercase();
    if !proto::valid_username(&username) {
        return Err(AppError::bad_request(
            "bad_username",
            "Usernames are 3 to 32 lowercase letters, digits, _ or ., starting with a letter.",
        ));
    }
    let user_id = caller.user_id.clone();
    let changed = state
        .db
        .call(move |connection| {
            let transaction = connection.transaction()?;
            let (old, renamed_at): (String, Option<i64>) = transaction.query_row(
                "SELECT username, renamed_at FROM users WHERE user_id = ?1",
                params![user_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            if old == username {
                return Ok(None);
            }
            let now = now_ms();
            if let Some(at) = renamed_at
                && now - at < RENAME_EVERY_MS
            {
                let day = 24 * 3600 * 1000;
                let days = (RENAME_EVERY_MS - (now - at) + day - 1) / day;
                return Err(AppError::too_many(format!(
                    "You can change your username once a week. Try again in {days} day{}.",
                    if days == 1 { "" } else { "s" }
                )));
            }
            let taken = transaction
                .query_row("SELECT 1 FROM users WHERE username = ?1", params![username], |_| Ok(()))
                .optional()?
                .is_some();
            if taken || held(&transaction, &username, &user_id)? {
                return Err(AppError::conflict("username_taken", "That username is taken."));
            }
            transaction.execute(
                "UPDATE users SET username = ?2, renamed_at = ?3 WHERE user_id = ?1",
                params![user_id, username, now],
            )?;
            transaction
                .execute("DELETE FROM username_holds WHERE username = ?1 OR until <= ?2", params![username, now])?;
            transaction.execute(
                "INSERT OR REPLACE INTO username_holds (username, user_id, until) VALUES (?1, ?2, ?3)",
                params![old, user_id, now + NAME_HOLD_MS],
            )?;
            transaction.commit()?;
            Ok(Some(old))
        })
        .await?;
    if let Some(old) = changed {
        tracing::info!(user = %caller.user_id, %old, new = %request.username.trim().to_lowercase(), "username changed");
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn user_by_id(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Path(user_id): Path<String>,
) -> AppResult<Json<UserInfo>> {
    Ok(Json(state.db.call(move |connection| load_user(connection, "user_id", &user_id, &caller)).await?))
}

/// Whether a stored key package is still good, and for a while.
fn is_good(crypto: &RustCrypto, bytes: &[u8]) -> (bool, bool) {
    let key_package = KeyPackageIn::tls_deserialize_exact(bytes)
        .ok()
        .and_then(|key_package| key_package.validate(crypto, ProtocolVersion::Mls10).ok());
    let until = key_package.map(|key_package| key_package.life_time().not_after());
    (until.is_some(), until.is_some_and(|until| until > now_ms() as u64 / 1000 + KEY_PACKAGE_MARGIN))
}

/// What to add a device to a group with: one that's good for a while, if need
/// be the last resort, or else one that's still good at all. The newest first,
/// as they're good for the longest.
fn best_key_package(
    connection: &Connection,
    crypto: &RustCrypto,
    device_id: &str,
) -> rusqlite::Result<Option<(i64, Vec<u8>, bool)>> {
    let mut statement = connection.prepare(
        "SELECT id, data, last_resort FROM key_packages WHERE device_id = ?1 ORDER BY last_resort ASC, id DESC",
    )?;
    let mut rows = statement.query(params![device_id])?;
    let mut best = None;
    while let Some(row) = rows.next()? {
        let found: (i64, Vec<u8>, bool) = (row.get(0)?, row.get(1)?, row.get(2)?);
        match is_good(crypto, &found.1) {
            (_, true) => return Ok(Some(found)),
            (true, false) => best = best.or(Some(found)),
            (false, _) => {}
        }
    }
    Ok(best)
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
            for key_package in &request.key_packages {
                transaction.execute(
                    "INSERT INTO key_packages (device_id, data, last_resort) VALUES (?1, ?2, 0)",
                    params![caller.device_id, key_package],
                )?;
            }
            // The oldest make room: they may not be good any more.
            transaction.execute(
                "DELETE FROM key_packages WHERE device_id = ?1 AND last_resort = 0 AND id NOT IN (
                     SELECT id FROM key_packages WHERE device_id = ?1 AND last_resort = 0 ORDER BY id DESC LIMIT ?2)",
                params![caller.device_id, MAX_KEY_PACKAGES],
            )?;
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
            // A newly linked device is ready to be added: tell the account's
            // other devices. A recovered one: tell the people in its
            // conversations, who add it back.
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
                let rejoins: Vec<String> = transaction
                    .prepare("SELECT group_id FROM rejoins WHERE device_id = ?1")?
                    .query_map(params![caller.device_id], |row| row.get(0))?
                    .collect::<Result<_, _>>()?;
                for group_id in rejoins {
                    let members: Vec<String> = transaction
                        .prepare(
                            "SELECT m.device_id FROM group_members m JOIN devices d ON d.device_id = m.device_id
                             WHERE m.group_id = ?1 AND d.user_id != ?2 AND d.removed = 0",
                        )?
                        .query_map(params![group_id, caller.user_id], |row| row.get(0))?
                        .collect::<Result<_, _>>()?;
                    for member in members {
                        deliveries.push(ds::enqueue(
                            &transaction,
                            &member,
                            InboxKind::DeviceAdded,
                            &group_id,
                            &caller,
                            caller.device_id.as_bytes(),
                            false,
                        )?);
                    }
                }
                transaction.execute("DELETE FROM rejoins WHERE device_id = ?1", params![caller.device_id])?;
            }
            transaction.commit()?;
            Ok(deliveries)
        })
        .await?;
    state.deliver(deliveries).await;
    Ok(StatusCode::NO_CONTENT)
}

/// How many a device has that are good for a while: it makes new ones once
/// they're few.
async fn key_package_count(State(state): State<AppState>, Auth(caller): Auth) -> AppResult<Json<KeyPackageCount>> {
    let mut stored: Vec<(Vec<u8>, bool)> = state
        .db
        .call(move |connection| {
            Ok(connection
                .prepare("SELECT data, last_resort FROM key_packages WHERE device_id = ?1")?
                .query_map(params![caller.device_id], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<Result<_, _>>()?)
        })
        .await?;
    // Checking them takes a moment, so not while the database is held.
    let crypto = state.crypto.clone();
    let count = tokio::task::spawn_blocking(move || {
        stored.retain(|(key_package, _)| is_good(&crypto, key_package).1);
        let last_resort = stored.iter().filter(|(_, last_resort)| *last_resort).count();
        KeyPackageCount { count: (stored.len() - last_resort) as u32, has_last_resort: last_resort > 0 }
    });
    Ok(Json(count.await.map_err(AppError::internal)?))
}

/// Count a first conversation with someone toward the day's limit, which is
/// what keeps a spam account from messaging everyone. People who already
/// share a conversation don't count.
fn reach(connection: &Connection, user_id: &str, other: &str, (first_day, per_day): (u32, u32)) -> AppResult<()> {
    let known = connection
        .query_row(
            "SELECT 1 FROM reached WHERE user_id = ?1 AND other_user_id = ?2
             UNION ALL
             SELECT 1 FROM group_members a JOIN devices da ON da.device_id = a.device_id
             JOIN group_members b ON b.group_id = a.group_id JOIN devices db ON db.device_id = b.device_id
             WHERE da.user_id = ?1 AND db.user_id = ?2
             LIMIT 1",
            params![user_id, other],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if known {
        return Ok(());
    }
    let now = now_ms();
    let day = 24 * 3600 * 1000;
    let created_at: i64 =
        connection.query_row("SELECT created_at FROM users WHERE user_id = ?1", params![user_id], |row| row.get(0))?;
    let today: u32 = connection.query_row(
        "SELECT COUNT(*) FROM reached WHERE user_id = ?1 AND at > ?2",
        params![user_id, now - day],
        |row| row.get(0),
    )?;
    let limit = if now - created_at < day { first_day } else { per_day };
    if today >= limit {
        tracing::warn!(user = %user_id, today, "hit the daily limit on new people");
        return Err(AppError::too_many(
            "You've started conversations with a lot of new people today. Try again tomorrow.",
        ));
    }
    connection.execute(
        "INSERT INTO reached (user_id, other_user_id, at) VALUES (?1, ?2, ?3)",
        params![user_id, other, now],
    )?;
    Ok(())
}

async fn claim_key_packages(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Json(request): Json<ClaimKeyPackages>,
) -> AppResult<Json<ClaimedKeyPackages>> {
    if request.user_ids.len() > 100 {
        return Err(AppError::bad_request("too_many", "Claim for at most 100 users at once."));
    }
    let limits = (state.config.signup.new_people_first_day, state.config.signup.new_people_per_day);
    let crypto = state.crypto.clone();
    let claimed = state
        .db
        .call(move |connection| {
            let transaction = connection.transaction()?;
            let mut claimed = Vec::new();
            for user_id in &request.user_ids {
                if *user_id != caller.user_id {
                    reach(&transaction, &caller.user_id, user_id, limits)?;
                }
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
                    let Some((id, data, last_resort)) = best_key_package(&transaction, &crypto, &device_id)? else {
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
    let group = group_id.clone();
    let (epoch, deliveries, gone) = state
        .db
        .call(move |connection| {
            ds::commit(connection, &crypto, &caller, &group_id, &request.commit, request.welcome.as_deref())
        })
        .await?;
    state.put_out_of_calls(gone.into_iter().map(|device| (group.clone(), device)).collect());
    state.deliver(deliveries).await;
    Ok(Json(CommitAccepted { epoch }))
}

async fn group_status(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Path(group_id): Path<String>,
) -> AppResult<Json<GroupStatus>> {
    Ok(Json(state.db.call(move |connection| ds::status(connection, &caller, &group_id)).await?))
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

/// Don't let anyone fill a device's inbox without bound: the oldest messages
/// go. Counting takes longer the more is waiting, so it's only done now and
/// then, and after something big.
fn trim_inbox(connection: &Connection, delivery: &Delivery, size: usize, most: i64) -> AppResult<()> {
    if !delivery.seq.is_multiple_of((most / 1000).clamp(1, 50) as u64) && size < 64 * 1024 {
        return Ok(());
    }
    let (items, bytes): (i64, i64) = connection.query_row(
        "SELECT COUNT(*), COALESCE(SUM(LENGTH(payload)), 0) FROM inbox WHERE device_id = ?1",
        params![delivery.device_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let (mut items, mut bytes) = (items - most, bytes - INBOX_BYTES);
    if items <= 0 && bytes <= 0 {
        return Ok(());
    }
    let mut last = 0;
    let mut messages = connection
        .prepare("SELECT seq, LENGTH(payload) FROM inbox WHERE device_id = ?1 AND kind = 'message' ORDER BY seq")?;
    let mut rows = messages.query(params![delivery.device_id])?;
    while let Some(row) = rows.next()?.filter(|_| items > 0 || bytes > 0) {
        last = row.get(0)?;
        (items, bytes) = (items - 1, bytes - row.get::<_, i64>(1)?);
    }
    connection.execute(
        "DELETE FROM inbox WHERE device_id = ?1 AND kind = 'message' AND seq <= ?2",
        params![delivery.device_id, last],
    )?;
    Ok(())
}

async fn send_message(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Path(group_id): Path<String>,
    Json(request): Json<SendMessage>,
) -> AppResult<Json<MessageAccepted>> {
    let in_use = state.in_use.devices();
    let inbox_limit = state.config.quota.inbox_items as i64;
    let sender = (caller.user_id.clone(), group_id.clone());
    let device_id = caller.device_id.clone();
    let once = request.once.clone().filter(|once| once.len() <= proto::MAX_ONCE);
    let accepted = state.accepted.clone();
    let (deliveries, server_time) = state
        .db
        .call(move |connection| {
            // One after the other in here, so the second of two sees the first.
            if let Some(time) = once.as_ref().and_then(|once| accepted.find(&caller.device_id, once)) {
                return Ok((Vec::new(), time));
            }
            let (deliveries, server_time) = ds::application_message(connection, &caller, &group_id, &request, &in_use)?;
            if let Some(once) = &once {
                accepted.add(&caller.device_id, once, server_time);
            }
            for delivery in &deliveries {
                trim_inbox(connection, delivery, request.message.len(), inbox_limit)?;
            }
            Ok((deliveries, server_time))
        })
        .await?;
    state.activity.record(&sender.0, &sender.1, server_time);
    // Sending there means it was looked at here.
    state.shown.take(&device_id, &sender.1);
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
            let (mut items, mut size, mut more) = (Vec::new(), 0, false);
            let mut waiting = connection.prepare(
                "SELECT seq, kind, group_id, sender_user_id, sender_device_id, payload, server_time, silent
                 FROM inbox WHERE device_id = ?1 AND seq > ?2 ORDER BY seq",
            )?;
            let mut rows = waiting.query(params![caller.device_id, query.after as i64])?;
            while let Some(row) = rows.next()? {
                if items.len() == INBOX_PAGE || size >= INBOX_PAGE_BYTES {
                    more = true;
                    break;
                }
                let payload: Vec<u8> = row.get(5)?;
                size += payload.len();
                items.push(InboxItem {
                    seq: row.get::<_, i64>(0)? as u64,
                    kind: inbox_kind(&row.get::<_, String>(1)?),
                    group_id: row.get(2)?,
                    sender_user_id: row.get(3)?,
                    sender_device_id: row.get(4)?,
                    payload,
                    server_time: row.get(6)?,
                    silent: row.get(7)?,
                });
            }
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
    let Some(going) = state.streams.start(&caller.device_id, STREAMS_AT_ONCE) else {
        return AppError::busy("This device has too many connections. Wait a moment.").into_response();
    };
    let subscription = state.notifier.subscribe(&caller.device_id);
    let usage = state.in_use.connection(caller.clone());
    // An app says next to nothing here.
    upgrade.max_message_size(64 * 1024).on_upgrade(move |socket| async move {
        run_stream(socket, subscription, usage, &state.db, &caller.device_id).await;
        drop(going);
    })
}

/// Every app answers pings, so this long without a word means it's gone.
const STREAM_SILENCE: Duration = Duration::from_secs(60);

/// Whether a device may still be here: it wasn't signed out, nor its account
/// deleted or banned (which happens in another process).
async fn may_stay(db: &Db, device_id: &str) -> bool {
    let device_id = device_id.to_owned();
    db.call(move |connection| {
        Ok(connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM devices d JOIN users u ON u.user_id = d.user_id
             WHERE d.device_id = ?1 AND d.removed = 0 AND u.banned = 0)",
            params![device_id],
            |row| row.get(0),
        )?)
    })
    .await
    .unwrap_or(true)
}

/// Tell the device something. `false` if it takes nothing any more.
async fn tell(socket: &mut WebSocket, message: Message) -> bool {
    matches!(tokio::time::timeout(STREAM_SILENCE, socket.send(message)).await, Ok(Ok(())))
}

async fn run_stream(
    mut socket: WebSocket,
    subscription: crate::notify::Subscription,
    usage: Usage,
    db: &Db,
    device_id: &str,
) {
    let mut heard = tokio::time::Instant::now();
    let crate::notify::Subscription { seq: mut receiver, mut signals } = subscription;
    let mut ping = tokio::time::interval(Duration::from_secs(25));
    // Tell the device to check its inbox once when it connects.
    let hello = serde_json::to_string(&StreamEvent::Inbox { seq: *receiver.borrow() }).unwrap_or_default();
    if !tell(&mut socket, Message::Text(hello.into())).await {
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
                if !tell(&mut socket, Message::Text(event.into())).await {
                    break;
                }
            }
            signal = signals.recv() => {
                match signal {
                    Ok(event) => {
                        let event = serde_json::to_string(&event).unwrap_or_default();
                        if !tell(&mut socket, Message::Text(event.into())).await {
                            break;
                        }
                    }
                    // Fell behind: those signals are stale anyway.
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
            _ = ping.tick() => {
                if heard.elapsed() >= STREAM_SILENCE || !may_stay(db, device_id).await {
                    break;
                }
                if !tell(&mut socket, Message::Ping(Bytes::new())).await {
                    break;
                }
            }
            incoming = socket.recv() => {
                heard = tokio::time::Instant::now();
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(DeviceEvent::InUse { in_use }) = serde_json::from_str(&text) {
                            usage.set(in_use);
                        }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    Some(Ok(_)) => {}
                }
            }
        }
    }
}

/// How long an upload may go without anything more coming.
const UPLOAD_SILENCE: Duration = Duration::from_secs(120);

/// A file that goes again, unless it's kept.
struct Unfinished(Option<PathBuf>);

impl Unfinished {
    fn keep(mut self) {
        self.0 = None;
    }
}

impl Drop for Unfinished {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Write what's uploaded to `path` as it comes, so that nobody's files fill
/// the memory. How big it is.
async fn receive(headers: &HeaderMap, body: Body, path: &std::path::Path) -> AppResult<i64> {
    let announced =
        headers.get(header::CONTENT_LENGTH).and_then(|size| size.to_str().ok()).and_then(|size| size.parse().ok());
    let too_big = || AppError::new(StatusCode::PAYLOAD_TOO_LARGE, "too_big", "Files can be at most 100 MB.");
    if announced.is_some_and(|size: usize| size > proto::MAX_BLOB_SIZE) {
        return Err(too_big());
    }
    let broken_off = || AppError::busy("The upload broke off.");
    let mut file = tokio::fs::File::create(path).await.map_err(AppError::internal)?;
    let (mut pieces, mut size) = (body.into_data_stream(), 0);
    while let Some(piece) = tokio::time::timeout(UPLOAD_SILENCE, pieces.next()).await.map_err(|_| broken_off())? {
        let piece = piece.map_err(|_| broken_off())?;
        size += piece.len();
        if size > proto::MAX_BLOB_SIZE {
            return Err(too_big());
        }
        file.write_all(&piece).await.map_err(AppError::internal)?;
    }
    if announced.is_some_and(|announced| announced != size) {
        return Err(broken_off());
    }
    if size == 0 {
        return Err(AppError::bad_request("empty", "The attachment is empty."));
    }
    // It's said to be there, also when the power goes right after.
    file.sync_all().await.map_err(AppError::internal)?;
    Ok(size as i64)
}

async fn upload_blob(
    State(state): State<AppState>,
    Auth(caller): Auth,
    headers: HeaderMap,
    body: Body,
) -> AppResult<Json<BlobUploaded>> {
    let _going: Going = state
        .uploads
        .start(&caller.user_id, UPLOADS_AT_ONCE)
        .ok_or_else(|| AppError::busy("You're uploading a lot at once. Wait a moment."))?;
    let directory = state.blob_dir();
    tokio::fs::create_dir_all(&directory).await.map_err(AppError::internal)?;
    let quota = state.config.quota.storage_bytes as i64;
    let blob_id = random_token(16);
    let id = blob_id.clone();
    // First the file, then its row: without one, it's cleaned up some day
    // (see `sweep`) and takes nothing of anyone's space.
    let file = Unfinished(Some(directory.join(&blob_id)));
    let size = receive(&headers, body, &directory.join(&blob_id)).await?;
    state
        .db
        .call(move |connection| {
            let transaction = connection.transaction()?;
            let updated = transaction.execute(
                "UPDATE users SET storage_used = storage_used + ?2 WHERE user_id = ?1 AND storage_used + ?2 <= ?3",
                params![caller.user_id, size, quota],
            )?;
            if updated == 0 {
                return Err(AppError::forbidden(
                    "quota",
                    "Your attachment space is full. Old attachments expire after a while.",
                ));
            }
            transaction.execute(
                "INSERT INTO blobs (blob_id, owner_user_id, size, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![id, caller.user_id, size, now_ms()],
            )?;
            transaction.commit()?;
            Ok(())
        })
        .await?;
    file.keep();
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

/// Forget an upload: its row and the owner's storage. Returns whether there
/// was one; the caller deletes the file once the transaction is done.
fn forget_blob(connection: &Connection, blob_id: &str) -> AppResult<bool> {
    let Some((owner, size)) = connection
        .query_row("SELECT owner_user_id, size FROM blobs WHERE blob_id = ?1", params![blob_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .optional()?
    else {
        return Ok(false);
    };
    connection.execute("DELETE FROM blobs WHERE blob_id = ?1", params![blob_id])?;
    connection.execute(
        "UPDATE users SET storage_used = MAX(storage_used - ?2, 0) WHERE user_id = ?1",
        params![owner, size],
    )?;
    Ok(true)
}

async fn delete_blob_file(state: &AppState, blob_id: Option<String>) {
    if let Some(blob_id) = blob_id {
        let _ = tokio::fs::remove_file(state.blob_dir().join(blob_id)).await;
    }
}

/// Turn on recovery, or change the recovery key.
async fn set_recovery(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Json(request): Json<SetRecovery>,
) -> AppResult<StatusCode> {
    if request.auth_hash.len() != 32 || request.wrapped_identity.is_empty() || request.wrapped_identity.len() > 256 {
        return Err(AppError::bad_request("bad_recovery", "That recovery setup is malformed."));
    }
    state
        .db
        .call(move |connection| {
            connection.execute(
                "UPDATE users SET recovery_auth_hash = ?2, recovery_wrapped = ?3 WHERE user_id = ?1",
                params![caller.user_id, request.auth_hash, request.wrapped_identity],
            )?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Turn recovery off. The backup stays: the account's devices still share
/// history through it.
async fn clear_recovery(State(state): State<AppState>, Auth(caller): Auth) -> AppResult<StatusCode> {
    state
        .db
        .call(move |connection| {
            connection.execute(
                "UPDATE users SET recovery_auth_hash = NULL, recovery_wrapped = NULL WHERE user_id = ?1",
                params![caller.user_id],
            )?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn backup_status(State(state): State<AppState>, Auth(caller): Auth) -> AppResult<Json<BackupStatus>> {
    let status = state
        .db
        .call(move |connection| {
            Ok(connection.query_row(
                "SELECT recovery_auth_hash IS NOT NULL, backup_at, backup_blob_id, backup_since_at, backup_since_blob_id
                 FROM users WHERE user_id = ?1",
                params![caller.user_id],
                |row| {
                    Ok(BackupStatus {
                        enabled: row.get(0)?,
                        backup_at: row.get(1)?,
                        blob_id: row.get(2)?,
                        since: Some(BackupSince { at: row.get(3)?, blob_id: row.get(4)? }),
                    })
                },
            )?)
        })
        .await?;
    Ok(Json(status))
}

async fn set_backup(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Json(request): Json<SetBackup>,
) -> AppResult<StatusCode> {
    keep_backup(&state, caller.user_id, request.blob_id, ("backup_blob_id", "backup_at")).await
}

async fn set_backup_since(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Json(request): Json<SetBackup>,
) -> AppResult<StatusCode> {
    keep_backup(&state, caller.user_id, request.blob_id, ("backup_since_blob_id", "backup_since_at")).await
}

/// Keep one of somebody's uploads as their account's backup (or as the small
/// one: in other columns), replacing (and deleting) the previous one.
async fn keep_backup(
    state: &AppState,
    user_id: String,
    blob_id: String,
    (column, at): (&'static str, &'static str),
) -> AppResult<StatusCode> {
    let old = state
        .db
        .call(move |connection| {
            let transaction = connection.transaction()?;
            let old: Option<String> = transaction.query_row(
                &format!("SELECT {column} FROM users WHERE user_id = ?1"),
                params![user_id],
                |row| row.get(0),
            )?;
            check_own_blob(&transaction, Some(&blob_id), &user_id)?;
            transaction.execute(
                &format!("UPDATE users SET {column} = ?2, {at} = ?3 WHERE user_id = ?1"),
                params![user_id, blob_id, now_ms()],
            )?;
            let old = old.filter(|old| *old != blob_id);
            if let Some(old) = &old {
                forget_blob(&transaction, old)?;
            }
            transaction.commit()?;
            Ok(old)
        })
        .await?;
    delete_blob_file(state, old).await;
    Ok(StatusCode::NO_CONTENT)
}

/// The account a recovery key opens.
struct Recovering {
    user_id: String,
    wrapped_identity: Vec<u8>,
    backup: Option<String>,
    identity_key: Vec<u8>,
}

/// The account `username` if `auth` comes from its recovery key. One
/// answer for every way of getting it wrong.
fn recovering(connection: &Connection, username: &str, auth: &[u8]) -> AppResult<Recovering> {
    let wrong = || AppError::forbidden("recovery_failed", "That username and recovery key don't match.");
    let row = connection
        .query_row(
            "SELECT user_id, recovery_auth_hash, recovery_wrapped, backup_blob_id, identity_key FROM users
             WHERE username = ?1 AND banned = 0",
            params![username.trim().to_lowercase()],
            |row| {
                let account = Recovering {
                    user_id: row.get(0)?,
                    wrapped_identity: row.get::<_, Option<Vec<u8>>>(2)?.unwrap_or_default(),
                    backup: row.get(3)?,
                    identity_key: row.get(4)?,
                };
                Ok((row.get::<_, Option<Vec<u8>>>(1)?, account))
            },
        )
        .optional()?;
    // No such account, or no recovery key set up.
    let Some((Some(expected), account)) = row.filter(|(_, account)| !account.wrapped_identity.is_empty()) else {
        return Err(wrong());
    };
    let given = Sha256::digest(auth);
    // Compare without stopping at the first difference.
    if given.len() != expected.len() || given.iter().zip(&expected).fold(0u8, |acc, (a, b)| acc | (a ^ b)) != 0 {
        return Err(wrong());
    }
    Ok(account)
}

async fn recover_start(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<RecoverStart>,
) -> AppResult<Json<RecoverInfo>> {
    if !state.recoveries.allow(client_address(&state, &headers, peer)) {
        return Err(AppError::too_many("Too many recovery attempts. Try again in an hour."));
    }
    let info = state
        .db
        .call(move |connection| {
            let account = recovering(connection, &request.username, &request.auth)?;
            Ok(RecoverInfo {
                user_id: account.user_id,
                wrapped_identity: account.wrapped_identity,
                has_backup: account.backup.is_some(),
            })
        })
        .await?;
    Ok(Json(info))
}

/// The backup itself (encrypted), for the recovery key's holder.
async fn recover_backup(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<RecoverStart>,
) -> AppResult<Response> {
    if !state.recoveries.allow(client_address(&state, &headers, peer)) {
        return Err(AppError::too_many("Too many recovery attempts. Try again in an hour."));
    }
    let backup = state
        .db
        .call(move |connection| Ok(recovering(connection, &request.username, &request.auth)?.backup))
        .await?
        .ok_or_else(|| AppError::not_found("no_backup", "There's no backup for this account."))?;
    let bytes = tokio::fs::read(state.blob_dir().join(&backup))
        .await
        .map_err(|_| AppError::not_found("no_backup", "The backup is missing."))?;
    Ok(([(header::CONTENT_TYPE, "application/octet-stream")], Body::from(bytes)).into_response())
}

/// Add a device with the recovered identity key. Every other device of the
/// account is signed out and removed (they're lost, or worse); the people in
/// its conversations add the new one back once it has key packages.
async fn recover(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<RecoverRequest>,
) -> AppResult<Json<SessionResponse>> {
    if !state.recoveries.allow(client_address(&state, &headers, peer)) {
        return Err(AppError::too_many("Too many recovery attempts. Try again in an hour."));
    }
    check_uuid(&request.device_id)?;
    check_new_device(&request.device)?;
    let (session, deliveries, old, calls) = state
        .db
        .call(move |connection| {
            let transaction = connection.transaction()?;
            let Recovering { user_id, identity_key, .. } = recovering(&transaction, &request.username, &request.auth)?;
            check_certificate(
                &request.certificate,
                &identity_key,
                &user_id,
                &request.device_id,
                &request.device.signature_key,
            )?;
            let old: Vec<String> = transaction
                .prepare("SELECT device_id FROM devices WHERE user_id = ?1 AND removed = 0")?
                .query_map(params![user_id], |row| row.get(0))?
                .collect::<Result<_, _>>()?;
            let mut groups = std::collections::BTreeSet::new();
            let (mut deliveries, mut calls) = (Vec::new(), Vec::new());
            for device in &old {
                let device = DeviceRef { user_id: user_id.clone(), device_id: device.clone() };
                let (theirs, told) = ds::take_out(&transaction, &device)?;
                calls.extend(theirs.iter().map(|group_id| (group_id.clone(), device.clone())));
                groups.extend(theirs);
                deliveries.extend(told);
                sign_out(&transaction, &device.device_id)?;
            }
            insert_device(&transaction, &user_id, &request.device_id, &request.device, &request.certificate)?;
            transaction.execute("UPDATE devices SET announced = 0 WHERE device_id = ?1", params![request.device_id])?;
            for group in &groups {
                transaction.execute(
                    "INSERT OR IGNORE INTO rejoins (device_id, group_id) VALUES (?1, ?2)",
                    params![request.device_id, group],
                )?;
            }
            let device = DeviceRef { user_id, device_id: request.device_id.clone() };
            let session = new_session(&transaction, &device)?;
            transaction.commit()?;
            Ok((session, deliveries, old, calls))
        })
        .await?;
    old.iter().for_each(|device| state.notifier.close(device));
    state.put_out_of_calls(calls);
    state.deliver(deliveries).await;
    Ok(Json(session))
}

/// Signed out for good; nobody can add it anywhere again.
fn sign_out(connection: &Connection, device_id: &str) -> AppResult<()> {
    connection.execute(
        "UPDATE devices SET removed = 1, push_service = NULL, push_token = NULL, voip_token = NULL WHERE device_id = ?1",
        params![device_id],
    )?;
    for table in ["sessions", "key_packages", "inbox", "rejoins"] {
        connection.execute(&format!("DELETE FROM {table} WHERE device_id = ?1"), params![device_id])?;
    }
    // It may have let another device in just before, to come back with.
    connection.execute(
        "DELETE FROM links WHERE approver_user_id = (SELECT user_id FROM devices WHERE device_id = ?1)",
        params![device_id],
    )?;
    Ok(())
}

/// The caller's devices, the oldest first.
async fn own_devices(State(state): State<AppState>, Auth(caller): Auth) -> AppResult<Json<Vec<OwnDevice>>> {
    let devices = state
        .db
        .call(move |connection| {
            Ok(connection
                .prepare(
                    "SELECT device_id, name, platform, created_at, last_seen FROM devices
                     WHERE user_id = ?1 AND removed = 0 ORDER BY created_at",
                )?
                .query_map(params![caller.user_id], |row| {
                    Ok(OwnDevice {
                        device_id: row.get(0)?,
                        name: row.get(1)?,
                        platform: row.get(2)?,
                        created_at: row.get(3)?,
                        last_seen: row.get(4)?,
                    })
                })?
                .collect::<Result<_, _>>()?)
        })
        .await?;
    Ok(Json(devices))
}

/// Sign one of the caller's devices out (this one, or one that was lost) and
/// take it out of every conversation. Not the last: nothing could bring the
/// account's conversations to a new device any more.
async fn remove_device(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Path(device_id): Path<String>,
) -> AppResult<StatusCode> {
    let device = DeviceRef { user_id: caller.user_id, device_id };
    let gone = device.device_id.clone();
    let (deliveries, calls) = state
        .db
        .call(move |connection| {
            let transaction = connection.transaction()?;
            let devices: Vec<String> = transaction
                .prepare("SELECT device_id FROM devices WHERE user_id = ?1 AND removed = 0")?
                .query_map(params![device.user_id], |row| row.get(0))?
                .collect::<Result<_, _>>()?;
            if !devices.contains(&device.device_id) {
                return Err(AppError::not_found("unknown_device", "That device isn't in your account any more."));
            }
            if devices.len() == 1 {
                return Err(AppError::conflict("last_device", "This is your only device."));
            }
            let (groups, deliveries) = ds::take_out(&transaction, &device)?;
            sign_out(&transaction, &device.device_id)?;
            transaction.commit()?;
            Ok((deliveries, groups.into_iter().map(|group_id| (group_id, device.clone())).collect()))
        })
        .await?;
    state.notifier.close(&gone);
    state.put_out_of_calls(calls);
    state.deliver(deliveries).await;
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

/// All of a file, or what's asked for with `Range`: a download that broke off
/// goes on from there.
async fn download_blob(
    State(state): State<AppState>,
    _auth: Auth,
    Path(blob_id): Path<String>,
    request: Request,
) -> AppResult<Response> {
    if blob_id.len() != 22 || !blob_id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        return Err(AppError::not_found("unknown_blob", "No such attachment."));
    }
    let path = state.blob_dir().join(&blob_id);
    if !tokio::fs::try_exists(&path).await.unwrap_or(false) {
        return Err(AppError::not_found("unknown_blob", "No such attachment, or it expired."));
    }
    let mut asked = Request::new(Body::empty());
    asked.headers_mut().extend(request.headers().get(header::RANGE).map(|range| (header::RANGE, range.clone())));
    // There's no ending to tell the type from: "application/octet-stream".
    let response = ServeFile::new(path).try_call(asked).await.map_err(AppError::internal)?;
    Ok(response.into_response())
}

/// Whether these can be a push service's tokens.
fn check_push_tokens(service: &str, token: &Option<String>, voip_token: &Option<String>) -> AppResult<()> {
    if !matches!(service, "fcm" | "apns" | "apns-nse" | "none") {
        return Err(AppError::bad_request("bad_service", "Push service must be fcm, apns, apns-nse or none."));
    }
    // Apple's tokens are hex, and go into the address pushes are sent to.
    let hex = |token: &Option<String>| {
        token.as_ref().is_none_or(|token| token.len() <= 200 && token.bytes().all(|byte| byte.is_ascii_hexdigit()))
    };
    if service.starts_with("apns") && !(hex(token) && hex(voip_token)) {
        return Err(AppError::bad_request("bad_token", "That isn't an APNs token."));
    }
    check_push_length(token, voip_token)
}

fn check_push_length(token: &Option<String>, voip_token: &Option<String>) -> AppResult<()> {
    if [token, voip_token].into_iter().flatten().any(|token| token.len() > 4096) {
        return Err(AppError::bad_request("bad_token", "That's too long for a push token."));
    }
    Ok(())
}

async fn register_push(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Json(request): Json<RegisterPush>,
) -> AppResult<Response> {
    let none = request.token.is_none() && request.voip_token.is_none();
    if request.tickets && !none {
        if state.pusher.through().is_none() {
            return Err(AppError::bad_request("bad_token", "This server doesn't wake phones through another."));
        }
        check_push_length(&request.token, &request.voip_token)?;
    } else {
        check_push_tokens(&request.service, &request.token, &request.voip_token)?;
        if !none
            && !state.pusher.has_keys(&request.service, request.app.as_deref())
            && let Some(through) = state.pusher.through()
        {
            return Ok(Json(PushThrough { through: through.to_owned() }).into_response());
        }
    }
    state
        .db
        .call(move |connection| {
            let transaction = connection.transaction()?;
            // A token is one app on one phone. If another device had it, that
            // was this phone before it was set up again: it would get pushes
            // for both, and for what it can't fetch any more.
            for (column, token) in [("push_token", &request.token), ("voip_token", &request.voip_token)] {
                transaction.execute(
                    &format!("UPDATE devices SET {column} = NULL WHERE {column} = ?1 AND device_id != ?2"),
                    params![token, caller.device_id],
                )?;
            }
            // iOS hands out the message and call tokens one at a time, so an
            // iPhone may register with only one of them. That mustn't erase
            // the other: no messages would be announced until the app is next
            // opened. One that stops working is forgotten when Apple says so.
            transaction.execute(
                "UPDATE devices SET push_service = ?2, push_tickets = ?5,
                     push_token = CASE WHEN ?2 LIKE 'apns%' AND push_tickets = ?5
                                       THEN COALESCE(?3, push_token) ELSE ?3 END,
                     voip_token = CASE WHEN ?2 LIKE 'apns%' AND push_tickets = ?5
                                       THEN COALESCE(?4, voip_token) ELSE ?4 END
                 WHERE device_id = ?1",
                params![caller.device_id, request.service, request.token, request.voip_token, request.tickets],
            )?;
            transaction.commit()?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

fn passing(state: &AppState) -> AppResult<&Passing> {
    let passing = state.passing.as_deref();
    passing.ok_or_else(|| AppError::not_found("not_passed_on", "This server doesn't wake phones for others."))
}

/// A phone that's on a server without the keys to wake it gets itself
/// something to be woken with.
async fn push_tickets(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(request): Json<PushTicketsRequest>,
) -> AppResult<Json<PushTickets>> {
    let passing = passing(&state)?;
    let PushTicketsRequest { service, token, voip_token, app, apart } = request;
    check_push_tokens(&service, &token, &voip_token)?;
    if apart.len() > 100 {
        return Err(AppError::bad_request("bad_request", "That's too long."));
    }
    if !state.pusher.has_keys(&service, app.as_deref()) {
        return Err(AppError::not_found("no_keys", "This server doesn't have the keys for that app."));
    }
    if !passing.given.allow(client_address(&state, &headers, peer)) {
        return Err(AppError::too_many("That's a lot of phones from your network. Wait a bit."));
    }
    let give = |token: Option<String>, voip| token.map(|token| passing.tickets.give(&service, token, voip, &apart));
    Ok(Json(PushTickets { token: give(token, false), voip_token: give(voip_token, true) }))
}

/// Another server has a phone woken that's on it.
async fn pass_push(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(PassPush { ticket, wake, at_once }): Json<PassPush>,
) -> AppResult<StatusCode> {
    let passing = passing(&state)?;
    if !passing.from.take(&crate::limits::network(client_address(&state, &headers, peer)).to_string()) {
        return Err(AppError::busy("That's a lot at once. Wait a moment."));
    }
    let gone = || AppError::new(StatusCode::GONE, "gone", "That phone can't be woken with this any more.");
    let ticket = passing.tickets.open(&ticket).ok_or_else(gone)?;
    if ticket.voip && wake != Wake::Ring {
        return Err(AppError::bad_request("bad_wake", "That's only for calls."));
    }
    let limit = if wake == Wake::Ring { &passing.rings } else { &passing.to };
    if !limit.take(&hex::encode(Sha256::digest(ticket.token.as_bytes()))) {
        return Err(AppError::too_many("That phone was woken a lot just now."));
    }
    match state.pusher.pass_on(&ticket, wake, at_once).await {
        Ok(Sent::Delivered) => Ok(StatusCode::NO_CONTENT),
        Ok(Sent::Unregistered) => Err(gone()),
        Ok(Sent::Refused(why)) => {
            tracing::warn!(?wake, "a push for another server failed: {why}");
            Err(AppError::bad_request("refused", "The phone's push service didn't take it."))
        }
        Err(error) => {
            tracing::info!(?wake, "a push for another server failed for now: {error:#}");
            Err(AppError::busy("The phone's push service can't be reached right now."))
        }
    }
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
    if !state.call_tokens.take(&caller.user_id) {
        return Err(AppError::busy("You're joining a lot of calls. Wait a moment."));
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
    let room = livekit::room_name(&request.group_id, &request.call_id.to_lowercase());
    let identity = proto::credential_identity(&caller.user_id, &caller.device_id);
    livekit::ensure_room(&state.http, &livekit, &room).await?;
    let token = livekit::join_token(&livekit, &room, &identity, &username)?;
    Ok(Json(CallToken { url: livekit.ws_url, token, room, identity }))
}

async fn ongoing_call(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Json(request): Json<OngoingCallRequest>,
) -> AppResult<Json<OngoingCall>> {
    let Some(livekit) = state.config.livekit.clone() else {
        return Ok(Json(OngoingCall { call_ids: Vec::new(), calls: Vec::new() }));
    };
    ds::parse_group_id(&request.group_id)?;
    let (group_id, device_id) = (request.group_id.clone(), caller.device_id.clone());
    if !state.db.call(move |connection| ds::is_member(connection, &group_id, &device_id)).await? {
        return Err(AppError::forbidden("not_member", "You're not in this conversation."));
    }
    let prefix = livekit::room_name(&request.group_id, "");
    let (mut call_ids, mut calls) = (Vec::new(), Vec::new());
    for room in livekit::live_rooms(&state.http, &livekit, &prefix).await? {
        let Some(id) = room.strip_prefix(&prefix) else { continue };
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        if request.people {
            // It may be over by now.
            let people = state.calls.people(&state.http, &livekit, &room).await.unwrap_or_default();
            calls.push(CallGoingOn { call_id: id.to_owned(), people });
        }
        call_ids.push(id.to_owned());
    }
    Ok(Json(OngoingCall { call_ids, calls }))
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
    if request.pake.as_ref().is_some_and(|pake| pake.len() > 64) {
        return Err(AppError::bad_request("bad_key", "That link message is too big."));
    }
    let link_id = state
        .db
        .call(move |connection| {
            connection.execute("DELETE FROM links WHERE expires_at < ?1", params![now_ms()])?;
            for _ in 0..20 {
                // A short code is typed by hand, so its id is six digits; the
                // password check keeps it safe to guess at.
                let link_id = if request.pake.is_some() {
                    format!("{:06}", rand::random::<u32>() % 1_000_000)
                } else {
                    random_token(16)
                };
                let inserted = connection.execute(
                    "INSERT OR IGNORE INTO links (link_id, ephemeral_key, pake, expires_at) VALUES (?1, ?2, ?3, ?4)",
                    params![link_id, request.ephemeral_key, request.pake, now_ms() + 10 * 60_000],
                )?;
                if inserted == 1 {
                    return Ok(link_id);
                }
            }
            Err(AppError::too_many("Too many devices are linking right now. Try again in a minute."))
        })
        .await?;
    Ok(Json(LinkCreated { link_id }))
}

/// A link that hasn't expired.
struct LiveLink {
    ephemeral_key: Vec<u8>,
    sealed: Option<Vec<u8>>,
    approver: Option<String>,
    pake: Option<Vec<u8>>,
    pake_answer: Option<Vec<u8>>,
}

fn live_link(connection: &Connection, link_id: &str) -> AppResult<LiveLink> {
    connection
        .query_row(
            "SELECT ephemeral_key, sealed, approver_user_id, pake, pake_answer FROM links
             WHERE link_id = ?1 AND expires_at >= ?2",
            params![link_id, now_ms()],
            |row| {
                Ok(LiveLink {
                    ephemeral_key: row.get(0)?,
                    sealed: row.get(1)?,
                    approver: row.get(2)?,
                    pake: row.get(3)?,
                    pake_answer: row.get(4)?,
                })
            },
        )
        .optional()?
        .ok_or_else(|| {
            AppError::not_found("unknown_link", "No new device is waiting with that code. Check it, or start again.")
        })
}

/// Short codes are quickly gone through, and answering one that's someone
/// else's keeps their new device out.
fn count_code(state: &AppState, caller: &DeviceRef) -> AppResult<()> {
    if state.codes.take(&caller.user_id) {
        return Ok(());
    }
    Err(AppError::too_many("You've tried a lot of codes. Wait a few minutes."))
}

async fn link_info(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Path(link_id): Path<String>,
) -> AppResult<Json<LinkInfo>> {
    count_code(&state, &caller)?;
    let link = state.db.call(move |connection| live_link(connection, &link_id)).await?;
    if link.sealed.is_some() {
        return Err(AppError::conflict("link_used", "That link code was already used."));
    }
    Ok(Json(LinkInfo { ephemeral_key: link.ephemeral_key, pake: link.pake }))
}

async fn approve_link(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Path(link_id): Path<String>,
    Json(request): Json<LinkApproval>,
) -> AppResult<StatusCode> {
    if request.sealed.len() > 4096 || request.pake.as_ref().is_some_and(|pake| pake.len() > 64) {
        return Err(AppError::bad_request("too_big", "The sealed link answer is too big."));
    }
    count_code(&state, &caller)?;
    state
        .db
        .call(move |connection| {
            let updated = connection.execute(
                "UPDATE links SET sealed = ?2, approver_user_id = ?3, pake_answer = ?5
                 WHERE link_id = ?1 AND sealed IS NULL AND expires_at >= ?4",
                params![link_id, request.sealed, caller.user_id, now_ms(), request.pake],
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
    let link = state.db.call(move |connection| live_link(connection, &link_id)).await?;
    let sealed = link.sealed.ok_or_else(|| AppError::new(StatusCode::ACCEPTED, "pending", "Not approved yet."))?;
    Ok(Json(LinkApproval { sealed, pake: link.pake_answer }))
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
            let link = live_link(&transaction, &link_id)?;
            if link.sealed.is_none() || link.approver.as_deref() != Some(request.user_id.as_str()) {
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

/// Delete the caller's own account, for good.
async fn delete_account(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Json(request): Json<DeleteAccount>,
) -> AppResult<StatusCode> {
    let deleted = state
        .db
        .call(move |connection| {
            let username: String = connection.query_row(
                "SELECT username FROM users WHERE user_id = ?1",
                params![caller.user_id],
                |row| row.get(0),
            )?;
            if request.username != username {
                return Err(AppError::bad_request("wrong_username", "That isn't your username."));
            }
            admin::delete_account(connection, &username)
        })
        .await?;
    if let Some(deleted) = deleted {
        deleted.devices.iter().for_each(|device| state.notifier.close(device));
        state.put_out_of_calls(deleted.calls);
        for blob in deleted.blobs {
            delete_blob_file(&state, Some(blob)).await;
        }
        state.deliver(deleted.deliveries).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Reports one account may send in a day.
const REPORTS_PER_DAY: i64 = 20;

async fn report(
    State(state): State<AppState>,
    Auth(caller): Auth,
    Json(request): Json<ReportRequest>,
) -> AppResult<StatusCode> {
    let size = request.reason.len() + request.messages.iter().map(String::len).sum::<usize>();
    if size > proto::MAX_REPORT_SIZE || request.messages.len() > 100 {
        return Err(AppError::bad_request("too_long", "That report is too long."));
    }
    state
        .db
        .call(move |connection| {
            let name = |user_id: &str| {
                connection
                    .query_row("SELECT username FROM users WHERE user_id = ?1", params![user_id], |row| {
                        row.get::<_, String>(0)
                    })
                    .optional()
            };
            let reported =
                name(&request.user_id)?.ok_or_else(|| AppError::not_found("unknown_user", "No such user."))?;
            let reporter = name(&caller.user_id)?.unwrap_or_default();
            let today: i64 = connection.query_row(
                "SELECT COUNT(*) FROM reports WHERE reporter_user_id = ?1 AND created_at > ?2",
                params![caller.user_id, now_ms() - 24 * 60 * 60 * 1000],
                |row| row.get(0),
            )?;
            if today >= REPORTS_PER_DAY {
                return Err(AppError::bad_request(
                    "too_many",
                    "You've sent a lot of reports today. Try again tomorrow.",
                ));
            }
            let messages = serde_json::to_string(&request.messages).map_err(AppError::internal)?;
            connection.execute(
                "INSERT INTO reports (reporter_user_id, reporter, reported, reason, messages, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![caller.user_id, reporter, reported, request.reason, messages, now_ms()],
            )?;
            tracing::info!("someone sent a report; see `admin reports`");
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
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
                "INSERT OR IGNORE INTO blocks (user_id, blocked_user_id) SELECT ?1, user_id FROM users WHERE user_id = ?2",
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_proxy_says_counts() {
        let from = |lines: &[&'static str]| {
            let lines = lines.iter().map(|line| (header::HeaderName::from_static("x-forwarded-for"), *line));
            forwarded(&lines.map(|(name, line)| (name, HeaderValue::from_static(line))).collect())
        };
        let (phone, other) = ("203.0.113.5".parse().ok(), "2001:db8::7".parse().ok());
        assert_eq!(from(&["203.0.113.5"]), phone);
        assert_eq!(from(&["2001:db8::7"]), other);
        // The phone can write whatever it likes before that.
        assert_eq!(from(&["192.0.2.1, 203.0.113.5"]), phone);
        assert_eq!(from(&["192.0.2.1", "2001:db8::7"]), other);
        for nobody in [&[][..], &[""], &["203.0.113.5,"], &["somebody"]] {
            assert_eq!(from(nobody), None, "{nobody:?}");
        }
    }
}
