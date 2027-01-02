//! A real server on a temporary database, and clients talking to it.

#![allow(dead_code)]

use std::{
    path::PathBuf,
    sync::Once,
    time::{Duration, SystemTime},
};

use tether_core::{Client, ClientConfig, Message, MessageBody};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

pub struct TestServer {
    pub url: String,
    pub dir: tempfile::TempDir,
    pub state: tether_server::api::AppState,
}

impl TestServer {
    pub fn data_dir(&self) -> PathBuf {
        self.dir.path().join("server")
    }

    pub fn client_config(&self, name: &str) -> ClientConfig {
        ClientConfig {
            server_url: self.url.clone(),
            data_dir: self.dir.path().join("clients").join(name),
            db_key: [name.len() as u8; 32],
        }
    }

    pub async fn register(&self, username: &str, device: &str) -> Client {
        Client::register(self.client_config(&format!("{username}-{device}")), username, device, "cli", None)
            .await
            .unwrap_or_else(|error| panic!("registering {username}: {error}"))
    }

    /// Wait until `client`'s live connection (`spawn_stream`) is up.
    pub async fn hears(&self, client: &Client) {
        let device = client.account().device_id.clone();
        for _ in 0..600 {
            if self.state.notifier.listening(&device) {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("the live connection never came up");
    }

    /// Link a second device to `existing`'s account.
    pub async fn link(&self, existing: &Client, device: &str) -> Client {
        let name = format!("{}-{device}", existing.account().username);
        let pending = Client::begin_link(self.client_config(&name), device, "cli").await.unwrap();
        let code = pending.code();
        let waiting = tokio::spawn(pending.wait());
        existing.approve_link(&code).await.unwrap();
        waiting.await.unwrap().unwrap()
    }
}

pub fn init_logging() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()))
            .with_test_writer()
            .try_init();
    });
}

/// Start a server. `extra` is added to its TOML settings.
pub async fn server(extra: &str) -> TestServer {
    init_logging();
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("tether.toml");
    let data_dir = dir.path().join("server");
    std::fs::write(&config_path, format!("data_dir = {:?}\n{extra}", data_dir.display().to_string())).unwrap();
    let config = tether_server::config::Config::load(&config_path).unwrap();
    let state = tether_server::state(config).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(tether_server::serve(state.clone(), listener));
    TestServer { url, dir, state }
}

/// Settings of a server with calls, which are `fake_livekit`'s.
pub fn with_calls(livekit: &str) -> String {
    format!(
        "[livekit]\nws_url = \"wss://calls.example\"\napi_url = \"{livekit}\"\napi_key = \"key\"\napi_secret = \"{}\"\n",
        "s".repeat(32)
    )
}

/// Tell `fake_livekit` who is in all of its rooms, the first one in at the front.
pub async fn are_in(livekit: &str, devices: &[&Client]) {
    let identities: Vec<String> = devices
        .iter()
        .map(|client| tether_proto::credential_identity(&client.account().user_id, &client.account().device_id))
        .collect();
    reqwest::Client::new().post(format!("{livekit}/there")).json(&identities).send().await.unwrap();
}

/// A stand-in for LiveKit's API that accepts every CreateRoom, and lists
/// the rooms made as just created.
pub async fn fake_livekit() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let rooms = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let there = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else { return };
            let (rooms, there) = (rooms.clone(), there.clone());
            tokio::spawn(async move {
                let mut request = Vec::new();
                let mut buffer = [0u8; 4096];
                loop {
                    let Ok(read) = socket.read(&mut buffer).await else { return };
                    if read == 0 {
                        return;
                    }
                    request.extend_from_slice(&buffer[..read]);
                    let text = String::from_utf8_lossy(&request).to_lowercase();
                    if let Some(end) = text.find("\r\n\r\n") {
                        let length = text
                            .lines()
                            .find_map(|line| line.strip_prefix("content-length:"))
                            .and_then(|value| value.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        if request.len() >= end + 4 + length {
                            break;
                        }
                    }
                }
                let text = String::from_utf8_lossy(&request).into_owned();
                let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
                let answer = if head.contains("/CreateRoom") {
                    let room: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
                    rooms.lock().unwrap().push(room["name"].as_str().unwrap_or_default().to_owned());
                    "{}".to_owned()
                } else if head.contains("/ListRooms") {
                    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
                    let listed: Vec<_> = rooms
                        .lock()
                        .unwrap()
                        .iter()
                        .map(|name| serde_json::json!({ "name": name, "num_participants": 0, "creation_time": now.to_string() }))
                        .collect();
                    serde_json::json!({ "rooms": listed }).to_string()
                } else if head.contains("/ListParticipants") {
                    // In no order: when they joined says that.
                    let there = there.lock().unwrap();
                    let listed: Vec<_> = there
                        .iter()
                        .enumerate()
                        .map(|(at, identity)| {
                            serde_json::json!({ "identity": identity, "state": "ACTIVE", "joined_at": (at + 100).to_string() })
                        })
                        .rev()
                        .collect();
                    serde_json::json!({ "participants": listed }).to_string()
                } else if head.starts_with("POST /there") {
                    *there.lock().unwrap() = serde_json::from_str(body).unwrap_or_default();
                    "{}".to_owned()
                } else if head.starts_with("GET /everyone-left") {
                    rooms.lock().unwrap().clear();
                    there.lock().unwrap().clear();
                    "{}".to_owned()
                } else {
                    "{}".to_owned()
                };
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                    answer.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
            });
        }
    });
    url
}

/// The texts in a conversation, in order, as `sender: text`.
pub fn texts(client: &Client, conversation_id: &str) -> Vec<String> {
    client
        .messages(conversation_id, None, 500)
        .unwrap()
        .into_iter()
        .filter_map(|message: Message| match message.body {
            MessageBody::Text { text, .. } => Some(format!("{}: {text}", message.sender_username)),
            _ => None,
        })
        .collect()
}

pub fn notices(client: &Client, conversation_id: &str) -> Vec<String> {
    client
        .messages(conversation_id, None, 500)
        .unwrap()
        .into_iter()
        .filter_map(|message| match message.body {
            MessageBody::Notice { text } => Some(text),
            _ => None,
        })
        .collect()
}

pub async fn sync_all(clients: &[&Client]) {
    // Twice, so follow-up work (such as committing someone leaving) reaches everyone.
    for _ in 0..2 {
        for client in clients {
            client.sync().await.unwrap();
        }
    }
}

/// What goes wrong with a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lost {
    /// Nothing: it's a later one that gets lost.
    Nothing,
    /// It never gets to the server.
    Request,
    /// The server does it, but the answer never comes back.
    Reply,
    /// The connection breaks halfway through the answer.
    Rest,
    /// It gets to the server twice; the answer to the first comes back.
    Twice,
    /// The same, but it's the answer to the second.
    Again,
}

/// Says what becomes of a request, by its path. `None`: it goes through.
pub type Decide = std::sync::Arc<dyn Fn(&str) -> Option<Lost> + Send + Sync>;

/// A bad connection: passes requests on to the server, except those told to
/// go missing.
#[derive(Clone)]
pub struct BadConnection {
    pub url: String,
    offline: std::sync::Arc<std::sync::atomic::AtomicBool>,
    slow: std::sync::Arc<std::sync::atomic::AtomicBool>,
    lose: std::sync::Arc<std::sync::Mutex<Vec<(String, Lost)>>>,
    /// How many requests in a hundred go wrong, one way or another.
    flaky: std::sync::Arc<std::sync::atomic::AtomicU32>,
    sent: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    asked: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    older: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// How many seconds the server's clock is behind.
    behind: std::sync::Arc<std::sync::atomic::AtomicU64>,
    decide: std::sync::Arc<std::sync::Mutex<Option<Decide>>>,
    held: std::sync::Arc<std::sync::Mutex<Option<String>>>,
}

/// An answer, dated by a clock that's so many seconds behind.
fn dated(answer: &[u8], behind: u64) -> Vec<u8> {
    let end = answer.windows(4).position(|bytes| bytes == b"\r\n\r\n").unwrap_or(answer.len());
    let date = httpdate::fmt_http_date(SystemTime::now() - Duration::from_secs(behind));
    let head: Vec<String> = String::from_utf8_lossy(&answer[..end])
        .split("\r\n")
        .map(|line| if line.to_lowercase().starts_with("date:") { format!("date: {date}") } else { line.to_owned() })
        .collect();
    [head.join("\r\n").as_bytes(), &answer[end..]].concat()
}

impl BadConnection {
    pub async fn to(server: &TestServer) -> Self {
        // The computer itself keeps little of what's on its way, or a whole
        // file would have left before any of it arrived.
        let socket = tokio::net::TcpSocket::new_v4().unwrap();
        socket.set_recv_buffer_size(64 * 1024).unwrap();
        socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let listener = socket.listen(1024).unwrap();
        let connection = Self {
            url: format!("http://{}", listener.local_addr().unwrap()),
            offline: Default::default(),
            slow: Default::default(),
            lose: Default::default(),
            flaky: Default::default(),
            sent: Default::default(),
            asked: Default::default(),
            older: Default::default(),
            behind: Default::default(),
            decide: Default::default(),
            held: Default::default(),
        };
        let (this, upstream) = (connection.clone(), server.url.trim_start_matches("http://").to_owned());
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let (this, upstream) = (this.clone(), upstream.clone());
                tokio::spawn(async move { this.pass_on(socket, &upstream).await });
            }
        });
        connection
    }

    pub fn set_offline(&self, offline: bool) {
        self.offline.store(offline, std::sync::atomic::Ordering::SeqCst);
    }

    /// Take what's sent at some 3 MB a second.
    pub fn set_slow(&self, slow: bool) {
        self.slow.store(slow, std::sync::atomic::Ordering::SeqCst);
    }

    /// Lose the next request whose path ends with `path`, or is under it if
    /// that ends with a slash.
    pub fn lose_next(&self, path: &str, what: Lost) {
        self.lose.lock().unwrap().push((path.to_owned(), what));
    }

    /// Nothing else gets lost.
    pub fn lose_no_more(&self) {
        self.lose.lock().unwrap().clear();
    }

    /// Lose so many requests in a hundred, at random.
    pub fn set_flaky(&self, percent: u32) {
        self.flaky.store(percent, std::sync::atomic::Ordering::SeqCst);
    }

    /// Up to 0.2.51, servers didn't know `once`: a message sent again goes to
    /// everyone again. And up to 0.3.9 they kept no small backup.
    pub fn set_older_server(&self) {
        self.older.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// Have this device's clock so many seconds ahead of the server's.
    pub fn set_clock_ahead(&self, seconds: u64) {
        self.behind.store(seconds, std::sync::atomic::Ordering::SeqCst);
    }

    /// Have a function say what becomes of each request, before anything else.
    pub fn set_decide(&self, decide: Decide) {
        *self.decide.lock().unwrap() = Some(decide);
    }

    /// Keep requests under this path waiting until `let_go`, as something large
    /// does on a very slow line.
    pub fn hold(&self, path: &str) {
        *self.held.lock().unwrap() = Some(path.to_owned());
    }

    pub fn let_go(&self) {
        *self.held.lock().unwrap() = None;
    }

    fn holds(&self, path: &str) -> bool {
        self.held.lock().unwrap().as_ref().is_some_and(|held| path.starts_with(held.as_str()))
    }

    /// How many bytes of answers have come through.
    pub fn sent(&self) -> usize {
        self.sent.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// The paths asked for since the last time.
    pub fn take_asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }

    /// Whether everything that was to go missing has.
    pub fn all_lost(&self) -> bool {
        self.lose.lock().unwrap().is_empty()
    }

    fn fate(&self, path: &str) -> Option<Lost> {
        let decide = self.decide.lock().unwrap().clone();
        if let Some(fate) = decide.and_then(|decide| decide(path)) {
            return Some(fate);
        }
        if self.offline.load(std::sync::atomic::Ordering::SeqCst) {
            return Some(Lost::Request);
        }
        if rand::random::<u32>() % 100 < self.flaky.load(std::sync::atomic::Ordering::SeqCst) {
            return Some([Lost::Request, Lost::Reply, Lost::Rest][rand::random::<usize>() % 3]);
        }
        let mut lose = self.lose.lock().unwrap();
        let at = lose.iter().position(|(wanted, _)| {
            path.ends_with(wanted.as_str()) || (wanted.ends_with('/') && path.starts_with(wanted.as_str()))
        })?;
        Some(lose.remove(at).1)
    }

    /// One request per connection, so none is quietly tried again.
    async fn pass_on(&self, mut socket: tokio::net::TcpStream, upstream: &str) -> Option<()> {
        let mut request = Vec::new();
        let head_end = loop {
            if let Some(end) = request.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
                break end + 4;
            }
            if socket.read_buf(&mut request).await.ok()? == 0 {
                return None;
            }
        };
        let head = String::from_utf8_lossy(&request[..head_end]).into_owned();
        let header = |name: &str| {
            head.lines().skip(1).find_map(|line| {
                let (key, value) = line.split_once(':')?;
                key.eq_ignore_ascii_case(name).then(|| value.trim().to_owned())
            })
        };
        let path = head.split_whitespace().nth(1)?;
        self.asked.lock().unwrap().push(path.to_owned());
        while self.holds(path) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let fate = self.fate(path);
        if fate == Some(Lost::Request) {
            return None;
        }
        let mut server = tokio::net::TcpStream::connect(upstream).await.ok()?;
        if header("upgrade").is_some() {
            server.write_all(&request).await.ok()?;
            let gone = async {
                while !self.offline.load(std::sync::atomic::Ordering::SeqCst) {
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
            };
            tokio::select! {
                _ = tokio::io::copy_bidirectional(&mut socket, &mut server) => {}
                () = gone => {}
            }
            return None;
        }
        let length: usize = header("content-length").and_then(|value| value.parse().ok()).unwrap_or(0);
        let mut piece = vec![0; 64 * 1024];
        while request.len() < head_end + length {
            let read = socket.read(&mut piece).await.ok()?;
            if read == 0 {
                return None;
            }
            request.extend_from_slice(&piece[..read]);
            if self.slow.load(std::sync::atomic::Ordering::SeqCst) {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        }
        if self.older.load(std::sync::atomic::Ordering::SeqCst) {
            while let Some(at) = request.windows(6).position(|bytes| bytes == b"\"once\"") {
                request[at..at + 6].copy_from_slice(b"\"what\"");
            }
        }
        let mut reply = Vec::new();
        let times = if matches!(fate, Some(Lost::Twice | Lost::Again)) { 2 } else { 1 };
        for time in 0..times {
            if time > 0 {
                server = tokio::net::TcpStream::connect(upstream).await.ok()?;
            }
            server.write_all(&request[..head_end - 2]).await.ok()?;
            server.write_all(b"Connection: close\r\n\r\n").await.ok()?;
            server.write_all(&request[head_end..]).await.ok()?;
            let mut answer = Vec::new();
            server.read_to_end(&mut answer).await.ok()?;
            if time == 0 || fate == Some(Lost::Again) {
                reply = answer;
            }
        }
        if self.older.load(std::sync::atomic::Ordering::SeqCst) && path == "/v1/account/backup" {
            while let Some(at) = reply.windows(7).position(|bytes| bytes == b"\"since\"") {
                reply[at..at + 7].copy_from_slice(b"\"whats\"");
            }
        }
        let behind = self.behind.load(std::sync::atomic::Ordering::SeqCst);
        if behind > 0 {
            reply = dated(&reply, behind);
        }
        if fate != Some(Lost::Reply) {
            let sent = if fate == Some(Lost::Rest) { reply.len() / 2 } else { reply.len() };
            socket.write_all(&reply[..sent]).await.ok()?;
            socket.shutdown().await.ok()?;
            self.sent.fetch_add(sent, std::sync::atomic::Ordering::SeqCst);
        }
        Some(())
    }
}

impl TestServer {
    /// Like `register`, over a bad connection.
    pub async fn register_over(&self, connection: &BadConnection, username: &str, device: &str) -> Client {
        let config =
            ClientConfig { server_url: connection.url.clone(), ..self.client_config(&format!("{username}-{device}")) };
        Client::register(config, username, device, "cli", None).await.unwrap()
    }

    /// The server's own database.
    pub fn database(&self) -> rusqlite::Connection {
        let path = std::fs::read_dir(self.data_dir())
            .unwrap()
            .filter_map(|entry| Some(entry.ok()?.path()))
            .find(|path| path.extension().is_some_and(|extension| extension == "db" || extension == "sqlite"))
            .expect("the server's database");
        let database = rusqlite::Connection::open(path).unwrap();
        database.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
        database
    }
}
