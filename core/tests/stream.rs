//! The live connection notices when it has silently died, and connects again.

mod common;

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use common::server;
use tether_core::{Client, MessageBody};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

/// A proxy in front of the server that can make every live connection
/// (WebSocket) go silent, as one does when a laptop sleeps or changes
/// network: still open, but nothing gets through either way. Ordinary
/// requests and new connections pass.
async fn proxy(target: String, frozen: Arc<AtomicBool>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (mut client, _) = listener.accept().await.unwrap();
            let target = target.clone();
            let frozen = frozen.clone();
            tokio::spawn(async move {
                let mut upstream = TcpStream::connect(&target).await.unwrap();
                let mut first = vec![0u8; 8192];
                let n = client.read(&mut first).await.unwrap_or(0);
                let live = String::from_utf8_lossy(&first[..n]).to_lowercase().contains("upgrade: websocket");
                // Only connections made before the freeze go silent.
                let frozen = (live && !frozen.load(Ordering::SeqCst)).then_some(frozen);
                upstream.write_all(&first[..n]).await.unwrap();
                let (client_read, client_write) = client.into_split();
                let (upstream_read, upstream_write) = upstream.into_split();
                let pump = |mut from: tokio::net::tcp::OwnedReadHalf,
                            mut to: tokio::net::tcp::OwnedWriteHalf,
                            frozen: Option<Arc<AtomicBool>>| async move {
                    let mut buffer = vec![0u8; 16384];
                    while let Ok(n) = from.read(&mut buffer).await {
                        if n == 0 {
                            break;
                        }
                        if frozen.as_ref().is_some_and(|frozen| frozen.load(Ordering::SeqCst)) {
                            // Swallow everything, never close.
                            continue;
                        }
                        if to.write_all(&buffer[..n]).await.is_err() {
                            break;
                        }
                    }
                    std::future::pending::<()>().await;
                };
                tokio::spawn(pump(client_read, upstream_write, frozen.clone()));
                pump(upstream_read, client_write, frozen).await;
            });
        }
    });
    format!("http://{address}")
}

fn texts(client: &Client, conversation: &str) -> Vec<String> {
    client
        .messages(conversation, None, 100)
        .unwrap()
        .into_iter()
        .filter_map(|message| match message.body {
            MessageBody::Text { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_silently_dead_connection_is_replaced() {
    // SAFETY: set before anything else runs; this file holds one test.
    unsafe { std::env::set_var("TETHER_TEST_FAST_STREAM", "1") };
    let server = server("").await;
    let frozen = Arc::new(AtomicBool::new(false));
    let via = proxy(server.url.trim_start_matches("http://").to_owned(), frozen.clone()).await;
    let mut config = server.client_config("alice-laptop");
    config.server_url = via;
    let alice = Client::register(config, "alice", "laptop", "cli").await.unwrap();
    let bob = server.register("bob", "phone").await;

    let dm = bob.start_dm("alice").await.unwrap();
    bob.send_text(&dm, "before").await.unwrap();
    let _stream = alice.spawn_stream();
    let wait_for = |text: &'static str| {
        let alice = alice.clone();
        let dm = dm.clone();
        async move {
            for _ in 0..100 {
                if texts(&alice, &dm).iter().any(|t| t == text) {
                    return true;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            false
        }
    };
    assert!(wait_for("before").await, "the live connection works at first");

    // The connection goes silent without closing.
    frozen.store(true, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(300)).await;
    bob.send_text(&dm, "after").await.unwrap();
    assert!(wait_for("after").await, "a new connection picked up what came after");
}
