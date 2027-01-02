//! The HTTP client for the Tether server.

use std::{
    sync::{
        RwLock,
        atomic::{AtomicBool, AtomicI64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use bytes::Bytes;
use ed25519_dalek::{Signer, SigningKey};
use reqwest::{Method, StatusCode};
use serde::{Serialize, de::DeserializeOwned};
use tether_proto::{
    ChallengeRequest, ChallengeResponse, ErrorBody, LoginRequest, MAX_BLOB_SIZE, SessionResponse, login_message,
};

use crate::error::{Error, Result};

/// How far this device's clock may be from the server's. Encryption keys
/// carry a start time with an hour's slack, so past that, others reject
/// them as "from the future" (or this device rejects theirs).
pub const CLOCK_TOLERANCE_SECONDS: i64 = 30 * 60;

pub const USER_AGENT: &str = concat!("tether/", env!("CARGO_PKG_VERSION"));

/// How long the server may take for an ordinary request, all of it.
const ANSWER: Duration = Duration::from_secs(120);
/// A file takes as long as it takes, on a slow connection many minutes: it's
/// only given up on when nothing has moved for this long.
const STALLED: Duration = Duration::from_secs(60);
/// And in any case after this.
const FILE: Duration = Duration::from_secs(6 * 3600);
/// How often to try to go on with a download before anything more comes.
const TRIES: u32 = 4;
/// Files are sent in pieces of this size.
const PIECE: usize = 64 * 1024;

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
    stalled: Duration,
    /// Whether the server said, the last time this device logged in, that it
    /// isn't part of the account any more.
    pub signed_out: tokio::sync::watch::Sender<bool>,
}

fn stalled() -> Error {
    Error::Network("the connection stalled".into())
}

impl Api {
    pub fn new(base: &str) -> Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            // Only link previews need it; what comes from here is mostly encrypted.
            .no_gzip()
            .connect_timeout(Duration::from_secs(10))
            .timeout(ANSWER)
            .build()?;
        Ok(Self {
            http,
            base: base.trim_end_matches('/').to_owned(),
            token: RwLock::default(),
            login: RwLock::default(),
            clock_skew: AtomicI64::new(0),
            clock_known: AtomicBool::new(false),
            stalled: STALLED,
            signed_out: tokio::sync::watch::Sender::new(false),
        })
    }

    /// Where the server is, without a slash at the end.
    pub fn base(&self) -> &str {
        &self.base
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

    fn to(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        let request = self.http.request(method, format!("{}{path}", self.base));
        match self.token() {
            Some(token) => request.bearer_auth(token),
            None => request,
        }
    }

    async fn send(&self, method: Method, path: &str, body: Option<Vec<u8>>, json: bool) -> Result<reqwest::Response> {
        let mut request = self.to(method, path);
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

    /// Before an account goes on this device: fail if there's no Tether server
    /// at that address, or see [`Self::check_clock`].
    pub async fn greet(&self) -> Result<()> {
        let response = self.send(Method::GET, "/v1/health", None, false).await?;
        let status = response.status();
        if !status.is_server_error() && (!status.is_success() || response.text().await? != "ok") {
            return Err(crate::server::no_server(&self.base));
        }
        self.clock_fits()
    }

    /// Ask the server the time and fail if this device's clock is too far
    /// off for encryption to work. Any answer carries the time.
    pub async fn check_clock(&self) -> Result<()> {
        self.send(Method::GET, "/v1/health", None, false).await?;
        self.clock_fits()
    }

    fn clock_fits(&self) -> Result<()> {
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
        if self.logged_out(&response) {
            self.relogin().await?;
            return self.send(method, path, body, json).await;
        }
        Ok(response)
    }

    fn logged_out(&self, response: &reqwest::Response) -> bool {
        response.status() == StatusCode::UNAUTHORIZED && self.login.read().expect("login lock").is_some()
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

    /// POST that may answer with no body.
    pub async fn post_maybe<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> Result<Option<T>> {
        let body = serde_json::to_vec(body).map_err(|error| Error::Invalid(error.to_string()))?;
        let response = Self::check(self.request(Method::POST, path, Some(body), true).await?).await?;
        if response.status() == StatusCode::NO_CONTENT {
            return Ok(None);
        }
        Ok(Some(response.json().await?))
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

    /// Upload a file. `progress` hears how many percent have gone.
    pub async fn upload(
        &self,
        path: &str,
        bytes: Vec<u8>,
        progress: impl Fn(u8) + Send + Sync,
    ) -> Result<reqwest::Response> {
        let bytes = Bytes::from(bytes);
        let mut response = self.upload_once(path, &bytes, &progress).await?;
        if self.logged_out(&response) {
            self.relogin().await?;
            response = self.upload_once(path, &bytes, &progress).await?;
        }
        Self::check(response).await
    }

    async fn upload_once(&self, path: &str, bytes: &Bytes, progress: &impl Fn(u8)) -> Result<reqwest::Response> {
        let (count, mut taken) = tokio::sync::watch::channel(0);
        let whole = bytes.clone();
        let pieces = (0..bytes.len()).step_by(PIECE).map(move |start| {
            let end = whole.len().min(start + PIECE);
            let _ = count.send(end);
            Ok::<_, std::convert::Infallible>(whole.slice(start..end))
        });
        let request = self
            .to(Method::POST, path)
            .timeout(FILE)
            .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
            .header(reqwest::header::CONTENT_LENGTH, bytes.len())
            .body(reqwest::Body::wrap_stream(futures_util::stream::iter(pieces)));
        let mut answer = std::pin::pin!(request.send());
        let mut going = true;
        loop {
            // Once all is handed over, some of it is still on its way.
            let patience = if going { self.stalled } else { self.stalled * 2 };
            tokio::select! {
                response = &mut answer => {
                    let response = response?;
                    self.note_clock(&response);
                    return Ok(response);
                }
                moved = tokio::time::timeout(patience, taken.changed()), if going => match moved {
                    Ok(Ok(())) => progress((*taken.borrow_and_update() as u64 * 100 / bytes.len().max(1) as u64) as u8),
                    Ok(Err(_)) => going = false,
                    Err(_) => return Err(stalled()),
                },
                () = tokio::time::sleep(patience), if !going => return Err(stalled()),
            }
        }
    }

    pub async fn download(&self, path: &str) -> Result<Vec<u8>> {
        self.download_telling(path, |_| {}).await
    }

    /// Download a file. When the connection breaks halfway, it goes on from
    /// there. `progress` hears how many percent are here.
    pub async fn download_telling(&self, path: &str, progress: impl Fn(u8)) -> Result<Vec<u8>> {
        self.download_all(path, MAX_BLOB_SIZE, progress).await
    }

    /// Download something small: whoever said where it is can't have this
    /// device fetch more than `most` bytes for it.
    pub async fn download_at_most(&self, path: &str, most: usize) -> Result<Vec<u8>> {
        self.download_all(path, most, |_| {}).await
    }

    async fn download_all(&self, path: &str, largest: usize, progress: impl Fn(u8)) -> Result<Vec<u8>> {
        let (mut bytes, mut most, mut tries) = (Vec::new(), 0, 0);
        loop {
            let Err(error) = self.download_more(path, &mut bytes, largest, &progress).await else { return Ok(bytes) };
            if bytes.len() > most {
                (most, tries) = (bytes.len(), 0);
            }
            if most == 0 || tries == TRIES || !error.is_temporary() {
                return Err(error);
            }
            tracing::debug!("a download broke off after {} bytes: {error}", bytes.len());
            // A second, two, four...
            tokio::time::sleep(self.stalled / 60 * (1 << tries)).await;
            tries += 1;
        }
    }

    /// Get what comes after `bytes` in a file, unless it's larger than
    /// `largest`.
    async fn download_more(
        &self,
        path: &str,
        bytes: &mut Vec<u8>,
        largest: usize,
        progress: &impl Fn(u8),
    ) -> Result<()> {
        let here = bytes.len();
        let ask = || async {
            let mut request = self.to(Method::GET, path).timeout(FILE);
            if here > 0 {
                request = request.header(reqwest::header::RANGE, format!("bytes={here}-"));
            }
            tokio::time::timeout(self.stalled, request.send()).await.map_err(|_| stalled())?.map_err(Error::from)
        };
        let mut response = ask().await?;
        if self.logged_out(&response) {
            self.relogin().await?;
            response = ask().await?;
        }
        self.note_clock(&response);
        let mut response = Self::check(response).await?;
        let goes_on = response
            .headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|range| range.to_str().ok())
            .is_some_and(|range| range.starts_with(&format!("bytes {here}-")));
        if response.status() != StatusCode::PARTIAL_CONTENT || !goes_on {
            // All of it, from a server that doesn't know better.
            bytes.clear();
        }
        let too_large = || Error::Invalid("The file is larger than it should be.".into());
        let size = response.content_length().map(|rest| bytes.len() as u64 + rest);
        if size.is_some_and(|size| size > largest as u64) {
            return Err(too_large());
        }
        bytes.reserve_exact(size.unwrap_or(0).saturating_sub(bytes.len() as u64) as usize);
        while let Some(piece) = tokio::time::timeout(self.stalled, response.chunk()).await.map_err(|_| stalled())?? {
            if bytes.len() + piece.len() > largest {
                return Err(too_large());
            }
            bytes.extend_from_slice(&piece);
            if let Some(size) = size.filter(|size| *size > 0) {
                progress((bytes.len() as u64 * 100 / size).min(100) as u8);
            }
        }
        Ok(())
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
        let session: Result<SessionResponse> = self
            .post_unauthenticated(
                "/v1/auth/login",
                &LoginRequest { device_id, challenge: challenge.challenge, signature },
            )
            .await;
        // Only the server's word for it counts, not that it couldn't be asked.
        match &session {
            Ok(_) => self.note_signed_out(false),
            Err(error) if error.is_signed_out() => self.note_signed_out(true),
            Err(_) => {}
        }
        let session = session?;
        self.set_token(Some(session.session_token.clone()));
        Ok(session)
    }

    fn note_signed_out(&self, signed_out: bool) {
        self.signed_out.send_if_modified(|was| std::mem::replace(was, signed_out) != signed_out);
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

#[cfg(test)]
mod tests {
    use axum::{
        Router,
        body::{Body, Bytes as Piece},
        routing::{get, post},
    };
    use futures_util::StreamExt;

    use super::*;

    /// A server that takes and gives a piece every 50 ms, and stops halfway
    /// where asked to.
    async fn slow_server() -> Api {
        async fn pause() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        async fn take(body: Body) -> String {
            let mut pieces = body.into_data_stream();
            let mut size = 0;
            while let Some(piece) = pieces.next().await {
                size += piece.unwrap().len();
                pause().await;
            }
            size.to_string()
        }
        async fn take_some(body: Body) -> String {
            let _held = body;
            std::future::pending().await
        }
        fn give(pieces: usize, whole: bool) -> Body {
            let pieces = futures_util::stream::iter(0..pieces).then(|_| async {
                pause().await;
                Ok::<_, std::convert::Infallible>(Piece::from_static(&[7; 1000]))
            });
            if whole {
                Body::from_stream(pieces)
            } else {
                Body::from_stream(pieces.chain(futures_util::stream::pending()))
            }
        }
        let app = Router::new()
            .route("/take", post(take).layer(axum::extract::DefaultBodyLimit::disable()))
            .route("/take-some", post(take_some))
            .route("/give", get(|| async { give(20, true) }))
            .route("/give-some", get(|| async { give(3, false) }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut api = Api::new(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        // A sending system lets a few pieces go at once: it can take half of
        // this until there's room for more.
        api.stalled = Duration::from_millis(800);
        api
    }

    #[tokio::test]
    async fn slow_files_get_there_and_stuck_ones_dont_wait_forever() {
        let api = slow_server().await;
        // More than fits in what the system holds on the way.
        let file = vec![1; 12_000_000];
        let heard = std::sync::Mutex::new(Vec::new());
        let start = std::time::Instant::now();
        let answer = api.upload("/take", file.clone(), |percent| heard.lock().unwrap().push(percent)).await.unwrap();
        assert_eq!(answer.text().await.unwrap(), "12000000");
        assert!(start.elapsed() > Duration::from_millis(800), "slower than what counts as stuck");
        let heard = heard.into_inner().unwrap();
        assert!(heard.is_sorted() && heard.last() == Some(&100), "{heard:?}");
        assert_eq!(api.download("/give").await.unwrap(), vec![7; 20_000]);

        for stuck in
            [api.upload("/take-some", file, |_| {}).await.map(drop), api.download("/give-some").await.map(drop)]
        {
            assert!(stuck.unwrap_err().is_temporary());
        }
    }
}
