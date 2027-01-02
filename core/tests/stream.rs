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
/// requests and new connections pass, unless `cut`, which drops ordinary
/// requests only.
async fn proxy(target: String, frozen: Arc<AtomicBool>, cut: Arc<AtomicBool>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (mut client, _) = listener.accept().await.unwrap();
            let target = target.clone();
            let frozen = frozen.clone();
            let cut = cut.clone();
            tokio::spawn(async move {
                let mut upstream = TcpStream::connect(&target).await.unwrap();
                let mut first = vec![0u8; 8192];
                let n = client.read(&mut first).await.unwrap_or(0);
                let live = String::from_utf8_lossy(&first[..n]).to_lowercase().contains("upgrade: websocket");
                let cut = (!live).then_some(cut);
                let dropped = move || cut.as_ref().is_some_and(|cut| cut.load(Ordering::SeqCst));
                if dropped() {
                    return;
                }
                // Only connections made before the freeze go silent.
                let frozen = (live && !frozen.load(Ordering::SeqCst)).then_some(frozen);
                upstream.write_all(&first[..n]).await.unwrap();
                let (client_read, client_write) = client.into_split();
                let (upstream_read, upstream_write) = upstream.into_split();
                let pump = |mut from: tokio::net::tcp::OwnedReadHalf,
                            mut to: tokio::net::tcp::OwnedWriteHalf,
                            frozen: Option<Arc<AtomicBool>>| {
                    let dropped = dropped.clone();
                    async move {
                        let mut buffer = vec![0u8; 16384];
                        while let Ok(n) = from.read(&mut buffer).await {
                            if n == 0 {
                                break;
                            }
                            if dropped() {
                                return;
                            }
                            if frozen.as_ref().is_some_and(|frozen| frozen.load(Ordering::SeqCst)) {
                                // Swallow everything, never close.
                                continue;
                            }
                            if to.write_all(&buffer[..n]).await.is_err() {
                                break;
                            }
                        }
                        if live {
                            std::future::pending::<()>().await;
                        }
                    }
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
    let cut = Arc::new(AtomicBool::new(false));
    let via = proxy(server.url.trim_start_matches("http://").to_owned(), frozen.clone(), cut.clone()).await;
    let mut config = server.client_config("alice-laptop");
    config.server_url = via;
    let alice = Client::register(config, "alice", "laptop", "cli", None).await.unwrap();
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

    // The notice gets through, but fetching the message fails at first.
    cut.store(true, Ordering::SeqCst);
    bob.send_text(&dm, "fetched late").await.unwrap();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(!texts(&alice, &dm).contains(&"fetched late".to_owned()));
    cut.store(false, Ordering::SeqCst);
    assert!(wait_for("fetched late").await, "it tried again by itself");

    // The connection goes silent without closing.
    frozen.store(true, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(300)).await;
    bob.send_text(&dm, "after").await.unwrap();
    assert!(wait_for("after").await, "a new connection picked up what came after");
}

/// In an app that stays open, what's said is backed up within a minute (a
/// second here), with a recovery key. The first time at once.
#[tokio::test(flavor = "multi_thread")]
async fn what_was_said_is_backed_up_soon() {
    unsafe { std::env::set_var("TETHER_TEST_FAST_STREAM", "1") };
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let _bob = server.register("bob", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    alice.set_up_recovery().await.unwrap();
    let small = || {
        let query = "SELECT backup_since_blob_id FROM users WHERE username = 'alice'";
        server.database().query_row(query, [], |row| row.get::<_, Option<String>>(0)).unwrap()
    };
    let stream = alice.spawn_stream();
    let mut last = None;
    for text in ["one", "two", "three"] {
        alice.send_text(&dm, text).await.unwrap();
        let start = std::time::Instant::now();
        while small() == last {
            assert!(start.elapsed() < Duration::from_secs(5), "{text} isn't backed up");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        last = small();
    }
    stream.abort();
}
