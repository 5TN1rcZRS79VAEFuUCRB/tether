//! Waking up phones that aren't connected: Firebase Cloud Messaging for
//! Android, APNs for iPhones. Pushes never carry content or ids, only
//! "check your inbox", "new message" or "a call is ringing"; the phone
//! fetches and decrypts the rest itself. A server without the keys for an app
//! has the one that has them wake it (see tickets.rs).

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::Context;
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tether_proto::{PassPush, Wake};

use crate::{
    config::{ApnsConfig, PushConfig},
    db::Db,
    ds::Delivery,
    tickets::Ticket,
};

/// At most one push of each kind (but calls) per device this often; a busy group
/// shouldn't buzz a phone for every message, and one sync fetches them all.
/// What comes in between gets one push together, at the end of it.
const INBOX_EVERY: Duration = Duration::from_secs(4);
/// After a push service failed, try again after these. A call that starts
/// ringing late is worse than one that doesn't.
const RETRY_AFTER: [Duration; 3] = [Duration::from_secs(1), Duration::from_secs(5), Duration::from_secs(25)];
const RETRY_RING_AFTER: [Duration; 2] = [Duration::from_millis(500), Duration::from_secs(3)];
/// This long after ringing a phone, what follows (answered elsewhere, the
/// caller gave up) reaches it at once too.
const RINGING: Duration = Duration::from_secs(60);

#[derive(Clone, Default)]
pub struct Pusher {
    fcm: Option<Arc<Fcm>>,
    apns: Option<Arc<Apns>>,
    through: Option<Arc<Through>>,
    /// When each device last got each kind of push.
    recent: Arc<Mutex<HashMap<(String, Wake), Last>>>,
}

struct Last {
    at: Instant,
    /// Another one goes out once it may, for what was delivered up to here.
    another: Option<u64>,
}

/// Whether a push may go out.
enum Due {
    Now,
    /// One just went: after this long.
    In(Duration),
    /// One is on its way out already, and will do for this too.
    Covered,
}

/// Where a device's pushes go.
struct Target {
    service: String,
    token: Option<String>,
    voip_token: Option<String>,
    /// The tokens are tickets for the server in `Pusher::through`.
    tickets: bool,
}

/// Whoever takes a push to the phone.
#[derive(Clone)]
enum Way {
    Fcm(Arc<Fcm>),
    Apns {
        apns: Arc<Apns>,
        voip: bool,
        /// As for `Apns::send`.
        extension: bool,
    },
    Through(Arc<Through>),
}

impl Way {
    /// `at_once`: even while the phone sleeps.
    async fn send(&self, token: &str, wake: Wake, at_once: bool) -> anyhow::Result<Sent> {
        match self {
            Self::Fcm(fcm) => fcm.send(token, wake, at_once).await,
            Self::Apns { apns, voip, extension } => apns.send(token, wake, *voip, *extension).await,
            Self::Through(through) => through.send(token, wake, at_once).await,
        }
    }
}

impl Pusher {
    /// Read the keys; without one, that service's pushes are off.
    pub fn new(config: &PushConfig, http: reqwest::Client) -> anyhow::Result<Self> {
        let fcm = config.fcm_credentials.as_deref().map(|path| Fcm::load(path, http.clone())).transpose()?;
        let apns = config.apns.as_ref().map(|config| Apns::load(config, http.clone())).transpose()?;
        let through = config.through.as_ref().map(|url| Through { url: url.trim_end_matches('/').to_owned(), http });
        Ok(Self {
            fcm: fcm.map(Arc::new),
            apns: apns.map(Arc::new),
            through: through.map(Arc::new),
            recent: Arc::default(),
        })
    }

    /// Whether this server has the keys to wake an app on its own: `app` is
    /// the one they have to be for, unless it doesn't say.
    pub fn has_keys(&self, service: &str, app: Option<&str>) -> bool {
        let ours = match service {
            "fcm" => self.fcm.as_ref().map(|fcm| &fcm.project_id),
            "apns" | "apns-nse" => self.apns.as_ref().map(|apns| &apns.topic),
            _ => None,
        };
        ours.is_some_and(|ours| app.is_none_or(|app| app == ours))
    }

    /// The server that wakes the phones this one can't.
    pub fn through(&self) -> Option<&str> {
        self.through.as_ref().map(|through| through.url.as_str())
    }

    /// Wake a phone for another server, which tries again if it has to.
    pub async fn pass_on(&self, ticket: &Ticket, wake: Wake, at_once: bool) -> anyhow::Result<Sent> {
        let way = self.way(&ticket.service, ticket.voip);
        way.context("there are no keys for it")?.send(&ticket.token, wake, at_once).await
    }

    fn way(&self, service: &str, voip: bool) -> Option<Way> {
        match service {
            "fcm" => Some(Way::Fcm(self.fcm.clone()?)),
            "apns" | "apns-nse" => Some(Way::Apns { apns: self.apns.clone()?, voip, extension: service == "apns-nse" }),
            _ => None,
        }
    }

    /// Wake the device if it has a push service registered.
    pub async fn wake(&self, db: &Db, delivery: &Delivery) {
        let Some(target) = target(db, &delivery.device_id).await else { return };
        let apple = target.service.starts_with("apns");
        // An iPhone shows a call for every call push, so it gets none for
        // calls started on its owner's other devices.
        let wake = match delivery {
            Delivery { ring: true, own, .. } if !(apple && *own) => Wake::Ring,
            Delivery { announce: true, .. } => Wake::Announce,
            Delivery { tidy: true, .. } => Wake::Tidy,
            _ => Wake::Fetch,
        };
        let device = crate::ds::short(&delivery.device_id).to_owned();
        match self.due(delivery, wake) {
            Due::Now => self.send(db, target, &delivery.device_id, wake, delivery.seq),
            Due::Covered => tracing::info!(device, ?wake, "push skipped: one is about to go"),
            Due::In(wait) => {
                tracing::info!(device, ?wake, "push put off: one just went");
                let (pusher, db, delivery) = (self.clone(), db.clone(), delivery.clone());
                tokio::spawn(async move {
                    tokio::time::sleep(wait).await;
                    let newest = pusher.sent(&delivery.device_id, wake).unwrap_or(delivery.seq);
                    if !waiting(&db, &delivery.device_id, newest).await {
                        return tracing::info!(device, ?wake, "push not needed: fetched meanwhile");
                    }
                    if let Some(target) = self::target(&db, &delivery.device_id).await {
                        pusher.send(&db, target, &delivery.device_id, wake, newest);
                    }
                });
            }
        }
    }

    /// For what was delivered up to `seq`. Never holds up the request that
    /// caused the push.
    fn send(&self, db: &Db, target: Target, device_id: &str, wake: Wake, seq: u64) {
        let device = crate::ds::short(device_id);
        if target.service == "none" {
            return;
        }
        // An iPhone has a token of its own for calls.
        let voip = wake == Wake::Ring && target.service.starts_with("apns") && target.voip_token.is_some();
        let Some(token) = target.voip_token.filter(|_| voip).or(target.token) else {
            return tracing::warn!(device, ?wake, "push not sent: no token");
        };
        let way = if target.tickets { self.through.clone().map(Way::Through) } else { self.way(&target.service, voip) };
        let Some(way) = way else {
            return tracing::debug!(device, service = target.service, "push not sent: no sender configured");
        };
        let at_once = matches!(wake, Wake::Ring | Wake::Announce) || self.rang(device_id);
        let to = token.clone();
        let send = move || {
            let (way, to) = (way.clone(), to.clone());
            async move { way.send(&to, wake, at_once).await }
        };
        tokio::spawn(keep_trying(send, db.clone(), device_id.to_owned(), token, (wake, seq)));
    }

    /// Whether the device may get another push of this kind yet.
    fn due(&self, delivery: &Delivery, wake: Wake) -> Due {
        let mut recent = self.recent.lock().unwrap();
        recent.retain(|(_, wake), last| last.another.is_some() || last.at.elapsed() < remembered(*wake));
        // Apart, so a reaction never swallows the message right after it.
        let key = (delivery.device_id.clone(), wake);
        if wake != Wake::Ring
            && let Some(last) = recent.get_mut(&key)
        {
            return match last.another.replace(delivery.seq) {
                Some(_) => Due::Covered,
                None => Due::In(INBOX_EVERY.saturating_sub(last.at.elapsed())),
            };
        }
        recent.insert(key, Last { at: Instant::now(), another: None });
        Due::Now
    }

    /// One that was put off goes out: up to where it's for.
    fn sent(&self, device_id: &str, wake: Wake) -> Option<u64> {
        let last = Last { at: Instant::now(), another: None };
        self.recent.lock().unwrap().insert((device_id.to_owned(), wake), last)?.another
    }

    /// Whether the device was told of a call just now.
    fn rang(&self, device_id: &str) -> bool {
        let recent = self.recent.lock().unwrap();
        recent.get(&(device_id.to_owned(), Wake::Ring)).is_some_and(|last| last.at.elapsed() < RINGING)
    }
}

/// How long having sent one matters.
fn remembered(wake: Wake) -> Duration {
    if wake == Wake::Ring { RINGING } else { INBOX_EVERY }
}

async fn target(db: &Db, device_id: &str) -> Option<Target> {
    let device = device_id.to_owned();
    db.call(move |connection| {
        Ok(connection
            .query_row(
                "SELECT push_service, push_token, voip_token, push_tickets FROM devices
                 WHERE device_id = ?1 AND push_service IS NOT NULL",
                params![device],
                |row| {
                    Ok(Target {
                        service: row.get(0)?,
                        token: row.get(1)?,
                        voip_token: row.get(2)?,
                        tickets: row.get(3)?,
                    })
                },
            )
            .optional()?)
    })
    .await
    .ok()
    .flatten()
}

/// Whether the device still hasn't fetched this item.
pub async fn waiting(db: &Db, device_id: &str, seq: u64) -> bool {
    let (device, seq) = (device_id.to_owned(), seq as i64);
    db.call(move |connection| {
        Ok(connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM inbox WHERE device_id = ?1 AND seq = ?2)",
            params![device, seq],
            |row| row.get(0),
        )?)
    })
    .await
    .unwrap_or(true)
}

/// Send, and again after a while if the push service couldn't take it just then.
async fn keep_trying<F>(send: impl Fn() -> F, db: Db, device: String, token: String, (wake, seq): (Wake, u64))
where
    F: Future<Output = anyhow::Result<Sent>>,
{
    let waits = if wake == Wake::Ring { &RETRY_RING_AFTER[..] } else { &RETRY_AFTER };
    for wait in waits {
        match send().await {
            Ok(Sent::Refused(why)) => {
                return tracing::warn!(device = crate::ds::short(&device), ?wake, "push failed: {why}");
            }
            Ok(sent) => return finish(Ok(sent), &db, device, token, (wake, seq)).await,
            Err(error) => {
                tracing::info!(device = crate::ds::short(&device), ?wake, "push failed, trying again: {error:#}");
                tokio::time::sleep(*wait).await;
            }
        }
    }
    finish(send().await, &db, device, token, (wake, seq)).await;
}

/// Note that the device was told, log a failure, and forget a token that no
/// longer reaches the device.
async fn finish(sent: anyhow::Result<Sent>, db: &Db, device: String, token: String, (wake, seq): (Wake, u64)) {
    match sent {
        Ok(Sent::Delivered) => {
            tracing::info!(device = crate::ds::short(&device), ?wake, "push sent");
            if wake == Wake::Announce {
                let told = "UPDATE inbox SET announce = 0 WHERE device_id = ?1 AND seq <= ?2 AND announce = 1";
                let _ = db.call(move |connection| Ok(connection.execute(told, params![device, seq as i64])?)).await;
            }
        }
        Ok(Sent::Unregistered) => {
            tracing::info!(device, "push token is no longer valid; forgetting it");
            let _ = db
                .call(move |connection| {
                    for column in ["push_token", "voip_token"] {
                        connection.execute(
                            &format!("UPDATE devices SET {column} = NULL WHERE device_id = ?1 AND {column} = ?2"),
                            params![device, token],
                        )?;
                    }
                    Ok(())
                })
                .await;
        }
        Ok(Sent::Refused(why)) => tracing::warn!(device = crate::ds::short(&device), ?wake, "push failed: {why}"),
        Err(error) => tracing::warn!(device = crate::ds::short(&device), ?wake, "push failed: {error:#}"),
    }
}

/// What a push service that didn't take a push answered: worth another try,
/// or not.
fn refused(service: &str, status: reqwest::StatusCode, text: &str, again: bool) -> anyhow::Result<Sent> {
    let why = format!("{service} said {status}: {}", text.chars().take(300).collect::<String>());
    if again || status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        anyhow::bail!(why);
    }
    Ok(Sent::Refused(why))
}

/// The server that has the keys for the apps in the stores.
struct Through {
    url: String,
    http: reqwest::Client,
}

impl Through {
    async fn send(&self, ticket: &str, wake: Wake, at_once: bool) -> anyhow::Result<Sent> {
        let push = PassPush { ticket: ticket.to_owned(), wake, at_once };
        let response = self.http.post(format!("{}/v1/push/pass", self.url)).json(&push).send().await?;
        let status = response.status();
        if status.is_success() {
            return Ok(Sent::Delivered);
        }
        if status == reqwest::StatusCode::GONE {
            return Ok(Sent::Unregistered);
        }
        refused(&self.url, status, &response.text().await.unwrap_or_default(), false)
    }
}

/// Apple's push service.
struct Apns {
    url: String,
    topic: String,
    key_id: String,
    team_id: String,
    key: EncodingKey,
    http: reqwest::Client,
    /// The signed token and when to replace it. Apple wants each one used
    /// for 20 to 60 minutes.
    access: Mutex<Option<(String, Instant)>>,
}

#[derive(Serialize)]
struct ApnsClaims<'a> {
    iss: &'a str,
    iat: u64,
}

impl Apns {
    fn load(config: &ApnsConfig, http: reqwest::Client) -> anyhow::Result<Self> {
        let pem = std::fs::read(&config.key).with_context(|| format!("reading {}", config.key.display()))?;
        Ok(Self {
            url: config.url.clone(),
            topic: config.topic.clone(),
            key_id: config.key_id.clone(),
            team_id: config.team_id.clone(),
            key: EncodingKey::from_ec_pem(&pem).context("reading the APNs key")?,
            http,
            access: Mutex::default(),
        })
    }

    fn access_token(&self) -> anyhow::Result<String> {
        let mut access = self.access.lock().unwrap();
        if let Some((token, until)) = access.as_ref()
            && Instant::now() < *until
        {
            return Ok(token.clone());
        }
        let claims = ApnsClaims { iss: &self.team_id, iat: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() };
        let header = Header { kid: Some(self.key_id.clone()), ..Header::new(Algorithm::ES256) };
        let token = jsonwebtoken::encode(&header, &claims, &self.key)?;
        *access = Some((token.clone(), Instant::now() + Duration::from_secs(40 * 60)));
        Ok(token)
    }

    /// `extension`: the app has a notification extension (`apns-nse`),
    /// which iOS runs for every message push, even after the app was swiped
    /// away: it fetches and decrypts the messages and shows them in place of
    /// "New message", so the app itself needn't wake, and each message keeps
    /// its own notification.
    async fn send(&self, token: &str, wake: Wake, voip: bool, extension: bool) -> anyhow::Result<Sent> {
        // Without the extension, the app replaces "New message" with the
        // real one if iOS lets it run; after being swiped away, this is all
        // that shows.
        let alert = |text: &str| json!({ "aps": { "alert": text, "sound": "default", "content-available": 1 } });
        let (kind, priority, lasts, body) = match wake {
            Wake::Ring if voip => ("voip", "10", 30, json!({ "aps": {} })),
            Wake::Ring => ("alert", "10", 30, alert("Incoming call")),
            Wake::Announce if extension => (
                "alert",
                "10",
                86_400,
                json!({ "aps": { "alert": "New message", "sound": "default", "mutable-content": 1 } }),
            ),
            Wake::Announce => ("alert", "10", 86_400, alert("New message")),
            Wake::Fetch | Wake::Tidy => ("background", "5", 86_400, json!({ "aps": { "content-available": 1 } })),
        };
        let expires = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs() + lasts;
        let mut request = self
            .http
            .post(format!("{}/3/device/{token}", self.url))
            .bearer_auth(self.access_token()?)
            .header("apns-topic", if voip { format!("{}.voip", self.topic) } else { self.topic.clone() })
            .header("apns-push-type", kind)
            .header("apns-priority", priority)
            .header("apns-expiration", expires)
            .json(&body);
        if wake == Wake::Announce && !extension {
            // One "New message" at a time, however many there are.
            request = request.header("apns-collapse-id", "inbox");
        }
        let response = request.send().await?;
        let status = response.status();
        if status.is_success() {
            return Ok(Sent::Delivered);
        }
        let text = response.text().await.unwrap_or_default();
        if status == reqwest::StatusCode::GONE || text.contains("BadDeviceToken") {
            return Ok(Sent::Unregistered);
        }
        // Perhaps only the access token: start over with a fresh one.
        let access = status == reqwest::StatusCode::FORBIDDEN;
        if access {
            *self.access.lock().unwrap() = None;
        }
        refused("APNs", status, &text, access)
    }
}

/// The parts of a Google service account key that sending needs.
#[derive(Deserialize)]
struct ServiceAccount {
    project_id: String,
    client_email: String,
    private_key: String,
    #[serde(default = "default_token_uri")]
    token_uri: String,
    /// Tests: where to send instead of Google's.
    #[serde(default = "default_fcm_url")]
    fcm_url: String,
}

fn default_fcm_url() -> String {
    "https://fcm.googleapis.com".into()
}

fn default_token_uri() -> String {
    "https://oauth2.googleapis.com/token".into()
}

struct Fcm {
    url: String,
    project_id: String,
    client_email: String,
    token_uri: String,
    key: EncodingKey,
    http: reqwest::Client,
    /// An OAuth access token and when to stop using it.
    access: tokio::sync::Mutex<Option<(String, Instant)>>,
}

pub enum Sent {
    Delivered,
    /// The app was uninstalled or the token replaced.
    Unregistered,
    /// And it wouldn't be taken another time either.
    Refused(String),
}

#[derive(Serialize)]
struct Claims<'a> {
    iss: &'a str,
    scope: &'a str,
    aud: &'a str,
    iat: u64,
    exp: u64,
}

#[derive(Deserialize)]
struct AccessToken {
    access_token: String,
    expires_in: u64,
}

impl Fcm {
    fn load(path: &Path, http: reqwest::Client) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let account: ServiceAccount =
            serde_json::from_str(&text).with_context(|| format!("{} isn't a service account key", path.display()))?;
        let key =
            EncodingKey::from_rsa_pem(account.private_key.as_bytes()).context("reading the service account key")?;
        Ok(Self {
            url: account.fcm_url,
            project_id: account.project_id,
            client_email: account.client_email,
            token_uri: account.token_uri,
            key,
            http,
            access: tokio::sync::Mutex::default(),
        })
    }

    /// A short-lived OAuth token for FCM, signed with the service account key.
    async fn access_token(&self) -> anyhow::Result<String> {
        let mut access = self.access.lock().await;
        if let Some((token, until)) = access.as_ref()
            && Instant::now() < *until
        {
            return Ok(token.clone());
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        let claims = Claims {
            iss: &self.client_email,
            scope: "https://www.googleapis.com/auth/firebase.messaging",
            aud: &self.token_uri,
            iat: now,
            exp: now + 3600,
        };
        let assertion = jsonwebtoken::encode(&Header::new(Algorithm::RS256), &claims, &self.key)?;
        let response = self
            .http
            .post(&self.token_uri)
            .form(&[("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"), ("assertion", &assertion)])
            .send()
            .await?;
        if !response.status().is_success() {
            anyhow::bail!("Google refused the service account ({})", response.status());
        }
        let token: AccessToken = response.json().await?;
        let until = Instant::now() + Duration::from_secs(token.expires_in.saturating_sub(120));
        *access = Some((token.access_token.clone(), until));
        Ok(token.access_token)
    }

    /// `at_once`: even while the phone sleeps. Google holds back apps that
    /// ask for that with nothing to show for it, so only what shows does.
    async fn send(&self, token: &str, wake: Wake, at_once: bool) -> anyhow::Result<Sent> {
        // The newest of a kind stands for all of it while the phone is off,
        // but one that can wait never replaces one that can't.
        let (what, lasts) = match wake {
            Wake::Ring => ("ring", "45s"),
            Wake::Announce => ("message", "86400s"),
            Wake::Fetch | Wake::Tidy => ("inbox", "86400s"),
        };
        let mut android = json!({ "priority": if at_once { "HIGH" } else { "NORMAL" }, "ttl": lasts });
        if wake != Wake::Ring {
            android["collapse_key"] = json!(what);
        }
        let body = json!({ "message": { "token": token, "data": { "wake": what }, "android": android } });
        let url = format!("{}/v1/projects/{}/messages:send", self.url, self.project_id);
        let response = self.http.post(&url).bearer_auth(self.access_token().await?).json(&body).send().await?;
        let status = response.status();
        if status.is_success() {
            return Ok(Sent::Delivered);
        }
        let text = response.text().await.unwrap_or_default();
        // Only what's said about the token: a "not found" may be about the
        // project, and that would lose everyone's.
        if text.contains("UNREGISTERED") || text.contains("not a valid FCM registration token") {
            return Ok(Sent::Unregistered);
        }
        // Perhaps only the access token: start over with a fresh one.
        let access = status == reqwest::StatusCode::UNAUTHORIZED;
        if access {
            *self.access.lock().await = None;
        }
        refused("FCM", status, &text, access)
    }
}
