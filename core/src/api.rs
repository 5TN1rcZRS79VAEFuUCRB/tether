//! The HTTP client for the Tether server.

use std::{
    sync::{
        RwLock,
        atomic::{AtomicBool, AtomicI64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use ed25519_dalek::{Signer, SigningKey};
use reqwest::{Method, StatusCode};
use serde::{Serialize, de::DeserializeOwned};
use tether_proto::{ChallengeRequest, ChallengeResponse, ErrorBody, LoginRequest, SessionResponse, login_message};

use crate::error::{Error, Result};

/// How far this device's clock may be from the server's. Encryption keys
/// carry a start time with an hour's slack, so past that, others reject
/// them as "from the future" (or this device rejects theirs).
pub const CLOCK_TOLERANCE_SECONDS: i64 = 30 * 60;

/// What a device needs to log in again when its session ends.
pub struct Login {
    pub device_id: String,
    pub signing_key: SigningKey,
}

pub struct Api {
    http: reqwest::Client,
    base: String,
    token: RwLock<Option<String>>,
    login: RwLock<Option<Login>>,
    /// Seconds this device's clock is ahead of the server's (negative if
    /// behind), from the newest answer's Date header.
    clock_skew: AtomicI64,
    clock_known: AtomicBool,
}

impl Api {
    pub fn new(base: &str) -> Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent(concat!("tether/", env!("CARGO_PKG_VERSION")))
            // Only link previews need it; what comes from here is mostly encrypted.
            .no_gzip()
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(120))
            .build()?;
        Ok(Self {
            http,
            base: base.trim_end_matches('/').to_owned(),
            token: RwLock::default(),
            login: RwLock::default(),
            clock_skew: AtomicI64::new(0),
            clock_known: AtomicBool::new(false),
        })
    }

    pub fn set_token(&self, token: Option<String>) {
        *self.token.write().expect("token lock") = token;
    }

    pub fn token(&self) -> Option<String> {
        self.token.read().expect("token lock").clone()
    }

    pub fn set_login(&self, login: Login) {
        *self.login.write().expect("login lock") = Some(login);
    }

    async fn send(&self, method: Method, path: &str, body: Option<Vec<u8>>, json: bool) -> Result<reqwest::Response> {
        let mut request = self.http.request(method, format!("{}{path}", self.base));
        if let Some(token) = self.token() {
            request = request.bearer_auth(token);
        }
        if let Some(body) = body {
            request = request
                .header(
                    reqwest::header::CONTENT_TYPE,
                    if json { "application/json" } else { "application/octet-stream" },
                )
                .body(body);
        }
        let response = request.send().await?;
        self.note_clock(&response);
        Ok(response)
    }

    fn note_clock(&self, response: &reqwest::Response) {
        let Some(server) = response
            .headers()
            .get(reqwest::header::DATE)
            .and_then(|date| date.to_str().ok())
            .and_then(|date| httpdate::parse_http_date(date).ok())
        else {
            return;
        };
        let seconds = |time: SystemTime| match time.duration_since(UNIX_EPOCH) {
            Ok(after) => after.as_secs() as i64,
            Err(before) => -(before.duration().as_secs() as i64),
        };
        self.clock_skew.store(seconds(SystemTime::now()) - seconds(server), Ordering::Relaxed);
        self.clock_known.store(true, Ordering::Relaxed);
    }

    /// Seconds this device's clock is ahead of the server's (negative if
    /// behind), once any answer has come back.
    pub fn clock_skew(&self) -> Option<i64> {
        self.clock_known.load(Ordering::Relaxed).then(|| self.clock_skew.load(Ordering::Relaxed))
    }

    /// Ask the server the time and fail if this device's clock is too far
    /// off for encryption to work. Any answer carries the time.
    pub async fn check_clock(&self) -> Result<()> {
        self.send(Method::GET, "/v1/health", None, false).await?;
        match self.clock_skew() {
            Some(skew) if skew.abs() > CLOCK_TOLERANCE_SECONDS => Err(Error::ClockWrong(skew)),
            _ => Ok(()),
        }
    }

    /// Send a request, logging in again once if the session ended.
    async fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<Vec<u8>>,
        json: bool,
    ) -> Result<reqwest::Response> {
        let response = self.send(method.clone(), path, body.clone(), json).await?;
        if response.status() == StatusCode::UNAUTHORIZED && self.login.read().expect("login lock").is_some() {
            self.relogin().await?;
            return self.send(method, path, body, json).await;
        }
        Ok(response)
    }

    async fn check(response: reqwest::Response) -> Result<reqwest::Response> {
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        let body = response.json::<ErrorBody>().await.unwrap_or_else(|_| ErrorBody {
            code: "http".into(),
            message: format!("The server answered {status}."),
            current_epoch: None,
        });
        Err(Error::server(status.as_u16(), body))
    }

    pub async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        let response = Self::check(self.request(Method::GET, path, None, false).await?).await?;
        Ok(response.json().await?)
    }

    pub async fn post<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> Result<T> {
        let body = serde_json::to_vec(body).map_err(|error| Error::Invalid(error.to_string()))?;
        let response = Self::check(self.request(Method::POST, path, Some(body), true).await?).await?;
        Ok(response.json().await?)
    }

    /// POST that answers with no body.
    pub async fn post_empty<B: Serialize>(&self, path: &str, body: &B) -> Result<()> {
        let body = serde_json::to_vec(body).map_err(|error| Error::Invalid(error.to_string()))?;
        Self::check(self.request(Method::POST, path, Some(body), true).await?).await?;
        Ok(())
    }

    /// PUT that answers with no body.
    pub async fn put_empty<B: Serialize>(&self, path: &str, body: &B) -> Result<()> {
        let body = serde_json::to_vec(body).map_err(|error| Error::Invalid(error.to_string()))?;
        Self::check(self.request(Method::PUT, path, Some(body), true).await?).await?;
        Ok(())
    }

    /// DELETE that answers with no body.
    pub async fn delete(&self, path: &str) -> Result<()> {
        Self::check(self.request(Method::DELETE, path, None, true).await?).await?;
        Ok(())
    }

    /// GET that may answer 202 "pending" (link polling): `None` while pending.
    pub async fn get_pending<T: DeserializeOwned>(&self, path: &str) -> Result<Option<T>> {
        let response = self.request(Method::GET, path, None, false).await?;
        if response.status() == StatusCode::ACCEPTED {
            return Ok(None);
        }
        Ok(Some(Self::check(response).await?.json().await?))
    }

    pub async fn upload(&self, path: &str, bytes: Vec<u8>) -> Result<reqwest::Response> {
        Self::check(self.request(Method::POST, path, Some(bytes), false).await?).await
    }

    pub async fn download(&self, path: &str) -> Result<Vec<u8>> {
        let response = Self::check(self.request(Method::GET, path, None, false).await?).await?;
        Ok(response.bytes().await?.to_vec())
    }

    /// Prove the device key and get a new session token.
    pub async fn relogin(&self) -> Result<SessionResponse> {
        let (device_id, signing_key) = {
            let login = self.login.read().expect("login lock");
            let login = login.as_ref().ok_or_else(|| Error::Invalid("no login details".into()))?;
            (login.device_id.clone(), login.signing_key.clone())
        };
        self.set_token(None);
        let challenge: ChallengeResponse =
            self.post_unauthenticated("/v1/auth/challenge", &ChallengeRequest { device_id: device_id.clone() }).await?;
        let signature = signing_key.sign(&login_message(&challenge.challenge)).to_bytes().to_vec();
        let session: SessionResponse = self
            .post_unauthenticated(
                "/v1/auth/login",
                &LoginRequest { device_id, challenge: challenge.challenge, signature },
            )
            .await?;
        self.set_token(Some(session.session_token.clone()));
        Ok(session)
    }

    async fn post_unauthenticated<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> Result<T> {
        let response = Self::check(
            self.send(
                Method::POST,
                path,
                Some(serde_json::to_vec(body).map_err(|e| Error::Invalid(e.to_string()))?),
                true,
            )
            .await?,
        )
        .await?;
        Ok(response.json().await?)
    }

    /// The WebSocket URL for `/v1/stream`.
    pub fn stream_url(&self) -> String {
        let base = if let Some(rest) = self.base.strip_prefix("https://") {
            format!("wss://{rest}")
        } else if let Some(rest) = self.base.strip_prefix("http://") {
            format!("ws://{rest}")
        } else {
            self.base.clone()
        };
        format!("{base}/v1/stream")
    }
}
