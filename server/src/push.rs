//! Waking up phones that aren't connected: Firebase Cloud Messaging for
//! Android (APNs for iOS comes with the iPhone app). Pushes never carry
//! content or ids, only "check your inbox" or "a call is ringing"; the phone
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

use crate::db::Db;

/// At most one "check your inbox" push per device this often; a busy group
/// shouldn't buzz a phone for every message, and one sync fetches them all.
const INBOX_EVERY: Duration = Duration::from_secs(5);

#[derive(Clone, Default)]
pub struct Pusher {
    fcm: Option<Arc<Fcm>>,
    /// When each device last got an inbox push.
    recent: Arc<Mutex<HashMap<String, Instant>>>,
}

impl Pusher {
    /// Read the Firebase service account; without one, pushes are off.
    pub fn new(fcm_credentials: Option<&Path>, http: reqwest::Client) -> anyhow::Result<Self> {
        let fcm = match fcm_credentials {
            Some(path) => Some(Arc::new(Fcm::load(path, http)?)),
            None => None,
        };
        Ok(Self { fcm, recent: Arc::default() })
    }

    /// Wake `device_id` if it has a push service registered.
    pub async fn wake(&self, db: &Db, device_id: &str, ring: bool) {
        if !ring {
            let mut recent = self.recent.lock().unwrap();
            let now = Instant::now();
            if recent.get(device_id).is_some_and(|last| now.duration_since(*last) < INBOX_EVERY) {
                return;
            }
            recent.retain(|_, last| now.duration_since(*last) < INBOX_EVERY);
            recent.insert(device_id.to_owned(), now);
        }
        let device = device_id.to_owned();
        let target = db
            .call(move |connection| {
                Ok(connection
                    .query_row(
                        "SELECT push_service, push_token FROM devices
                         WHERE device_id = ?1 AND push_service IS NOT NULL AND push_token IS NOT NULL",
                        params![device],
                        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
                    )
                    .optional()?)
            })
            .await
            .ok()
            .flatten();
        let Some((service, token)) = target else { return };
        match (service.as_str(), &self.fcm) {
            ("fcm", Some(fcm)) => {
                let (fcm, db, device) = (fcm.clone(), db.clone(), device_id.to_owned());
                // Never hold up the request that caused the push.
                tokio::spawn(async move {
                    match fcm.send(&token, ring).await {
                        Ok(Sent::Delivered) => {}
                        Ok(Sent::Unregistered) => {
                            tracing::info!(device, "push token is no longer valid; forgetting it");
                            let _ = db
                                .call(move |connection| {
                                    connection.execute(
                                        "UPDATE devices SET push_token = NULL WHERE device_id = ?1 AND push_token = ?2",
                                        params![device, token],
                                    )?;
                                    Ok(())
                                })
                                .await;
                        }
                        Err(error) => tracing::warn!(device, "push failed: {error:#}"),
                    }
                });
            }
            ("none", _) => {}
            (service, _) => tracing::debug!(device = device_id, service, ring, "push not sent: no sender configured"),
        }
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
