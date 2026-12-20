//! A real server on a temporary database, and clients talking to it.

#![allow(dead_code)]

use std::{path::PathBuf, sync::Once};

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
        Client::register(self.client_config(&format!("{username}-{device}")), username, device, "cli")
            .await
            .unwrap_or_else(|error| panic!("registering {username}: {error}"))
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

/// A stand-in for LiveKit's API that accepts every CreateRoom, and lists
/// the rooms made as just created.
pub async fn fake_livekit() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let rooms = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else { return };
            let rooms = rooms.clone();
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
