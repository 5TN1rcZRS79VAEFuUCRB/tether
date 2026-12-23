//! Waking up phones that aren't connected: Firebase Cloud Messaging for
//! Android, APNs for iPhones. Pushes never carry content or ids, only
//! "check your inbox", "new message" or "a call is ringing"; the phone
//! fetches and decrypts the rest itself.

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

use crate::{
    config::{ApnsConfig, PushConfig},
    db::Db,
    ds::Delivery,
};

/// At most one push of each kind (but calls) per device this often; a busy group
/// shouldn't buzz a phone for every message, and one sync fetches them all.
const INBOX_EVERY: Duration = Duration::from_secs(5);

/// What a push is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Wake {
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

#[derive(Clone, Default)]
pub struct Pusher {
    fcm: Option<Arc<Fcm>>,
    apns: Option<Arc<Apns>>,
    /// When each device last got each kind of push (never a ring).
    recent: Arc<Mutex<HashMap<(String, Wake), Instant>>>,
}

/// Where a device's pushes go.
struct Target {
    service: String,
    token: Option<String>,
    voip_token: Option<String>,
}

impl Pusher {
    /// Read the keys; without one, that service's pushes are off.
    pub fn new(config: &PushConfig, http: reqwest::Client) -> anyhow::Result<Self> {
        let fcm = config.fcm_credentials.as_deref().map(|path| Fcm::load(path, http.clone())).transpose()?;
        let apns = config.apns.as_ref().map(|config| Apns::load(config, http)).transpose()?;
        Ok(Self { fcm: fcm.map(Arc::new), apns: apns.map(Arc::new), recent: Arc::default() })
    }

    /// Wake the device if it has a push service registered.
    pub async fn wake(&self, db: &Db, delivery: &Delivery) {
        let device = delivery.device_id.clone();
        let target = db
            .call(move |connection| {
                Ok(connection
                    .query_row(
                        "SELECT push_service, push_token, voip_token FROM devices
                         WHERE device_id = ?1 AND push_service IS NOT NULL",
                        params![device],
                        |row| Ok(Target { service: row.get(0)?, token: row.get(1)?, voip_token: row.get(2)? }),
                    )
                    .optional()?)
            })
            .await
            .ok()
            .flatten();
        let Some(target) = target else { return };
        let apple = target.service.starts_with("apns");
        // An iPhone shows a call for every call push, so it gets none for
        // calls started on its owner's other devices.
        let wake = match delivery {
            Delivery { ring: true, own, .. } if !(apple && *own) => Wake::Ring,
            // Android fetches first and then decides what to show.
            Delivery { announce: true, .. } if apple => Wake::Announce,
            Delivery { tidy: true, .. } => Wake::Tidy,
            _ => Wake::Fetch,
        };
        if wake != Wake::Ring && !self.due(&delivery.device_id, wake) {
            tracing::info!(device = crate::ds::short(&delivery.device_id), ?wake, "push skipped: one just went");
            return;
        }
        // Never hold up the request that caused the push.
        match (target.service.as_str(), &self.fcm, &self.apns) {
            ("fcm", Some(fcm), _) => {
                let Some(token) = target.token else { return };
                let (fcm, db, device) = (fcm.clone(), db.clone(), delivery.device_id.clone());
                tokio::spawn(async move {
                    let sent = fcm.send(&token, wake == Wake::Ring).await;
                    finish(sent, &db, device, token, wake).await;
                });
            }
            ("apns" | "apns-nse", _, Some(apns)) => {
                let extension = target.service == "apns-nse";
                let (token, voip) = match (wake, target.voip_token, target.token) {
                    (Wake::Ring, Some(token), _) => (token, true),
                    (_, _, Some(token)) => (token, false),
                    _ => {
                        tracing::warn!(
                            device = crate::ds::short(&delivery.device_id),
                            ?wake,
                            "push not sent: no token"
                        );
                        return;
                    }
                };
                let (apns, db, device) = (apns.clone(), db.clone(), delivery.device_id.clone());
                tokio::spawn(async move {
                    let sent = apns.send(&token, wake, voip, extension).await;
                    finish(sent, &db, device, token, wake).await;
                });
            }
            ("none", ..) => {}
            (service, ..) => {
                tracing::debug!(device = delivery.device_id, service, "push not sent: no sender configured")
            }
        }
    }

    /// Whether the device may get another push of this kind yet.
    fn due(&self, device_id: &str, wake: Wake) -> bool {
        let mut recent = self.recent.lock().unwrap();
        let now = Instant::now();
        recent.retain(|_, last| now.duration_since(*last) < INBOX_EVERY);
        // Apart, so a reaction never swallows the message right after it.
        let key = (device_id.to_owned(), wake);
        if recent.contains_key(&key) {
            return false;
        }
        recent.insert(key, now);
        true
    }
}

/// Log a failure, and forget a token that no longer reaches the device.
async fn finish(sent: anyhow::Result<Sent>, db: &Db, device: String, token: String, wake: Wake) {
    match sent {
        Ok(Sent::Delivered) => tracing::info!(device = crate::ds::short(&device), ?wake, "push sent"),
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
        Err(error) => tracing::warn!(device, "push failed: {error:#}"),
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
        if status == reqwest::StatusCode::FORBIDDEN {
            *self.access.lock().unwrap() = None;
        }
        anyhow::bail!("APNs said {status}: {}", text.chars().take(300).collect::<String>())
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
}

fn default_token_uri() -> String {
    "https://oauth2.googleapis.com/token".into()
}

struct Fcm {
    project_id: String,
    client_email: String,
    token_uri: String,
    key: EncodingKey,
    http: reqwest::Client,
    /// An OAuth access token and when to stop using it.
    access: tokio::sync::Mutex<Option<(String, Instant)>>,
}

enum Sent {
    Delivered,
    /// The app was uninstalled or the token replaced.
    Unregistered,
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

    async fn send(&self, token: &str, ring: bool) -> anyhow::Result<Sent> {
        let mut android = json!({ "priority": "HIGH", "ttl": if ring { "45s" } else { "86400s" } });
        if !ring {
            android["collapse_key"] = json!("inbox");
        }
        let body = json!({
            "message": {
                "token": token,
                "data": { "wake": if ring { "ring" } else { "inbox" } },
                "android": android,
            }
        });
        let url = format!("https://fcm.googleapis.com/v1/projects/{}/messages:send", self.project_id);
        let response = self.http.post(&url).bearer_auth(self.access_token().await?).json(&body).send().await?;
        let status = response.status();
        if status.is_success() {
            return Ok(Sent::Delivered);
        }
        let text = response.text().await.unwrap_or_default();
        if status == reqwest::StatusCode::NOT_FOUND || text.contains("UNREGISTERED") {
            return Ok(Sent::Unregistered);
        }
        if status == reqwest::StatusCode::UNAUTHORIZED {
            // Start over with a fresh access token next time.
            *self.access.lock().await = None;
        }
        anyhow::bail!("FCM said {status}: {}", text.chars().take(300).collect::<String>())
    }
}
