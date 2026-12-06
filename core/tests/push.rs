//! What reaches an iPhone's push service, and when.

mod common;

use std::time::Duration;

use axum::{
    Json, Router,
    extract::Path,
    http::{HeaderMap, StatusCode},
    routing::post,
};
use common::{fake_livekit, server};
use p256::pkcs8::{EncodePrivateKey, LineEnding};
use serde_json::{Value, json};
use tether_core::Event;
use tokio::{net::TcpListener, sync::mpsc, time::timeout};

#[derive(Debug)]
struct Push {
    token: String,
    kind: String,
    topic: String,
    body: Value,
}

/// A stand-in for APNs. The token "dead" belongs to an uninstalled app.
async fn fake_apns() -> (String, mpsc::UnboundedReceiver<Push>) {
    let (sender, receiver) = mpsc::unbounded_channel();
    let router = Router::new().route(
        "/3/device/{token}",
        post(move |Path(token): Path<String>, headers: HeaderMap, Json(body): Json<Value>| async move {
            let header = |name: &str| headers[name].to_str().unwrap().to_owned();
            assert!(header("authorization").starts_with("bearer ") || header("authorization").starts_with("Bearer "));
            let status = if token == "dead" { StatusCode::GONE } else { StatusCode::OK };
            let _ = sender.send(Push { token, kind: header("apns-push-type"), topic: header("apns-topic"), body });
            status
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });
    (url, receiver)
}

async fn next(pushes: &mut mpsc::UnboundedReceiver<Push>) -> Push {
    timeout(Duration::from_secs(5), pushes.recv()).await.expect("a push").unwrap()
}

async fn none(pushes: &mut mpsc::UnboundedReceiver<Push>) {
    if let Ok(push) = timeout(Duration::from_millis(400), pushes.recv()).await {
        panic!("unexpected {push:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn iphones_announce_messages_ring_for_calls_and_stay_quiet_otherwise() {
    let (apns, mut pushes) = fake_apns().await;
    let livekit = fake_livekit().await;
    let keys = tempfile::tempdir().unwrap();
    let key = keys.path().join("apns.p8");
    let secret = p256::SecretKey::random(&mut rand::rngs::OsRng);
    std::fs::write(&key, secret.to_pkcs8_pem(LineEnding::LF).unwrap().as_bytes()).unwrap();
    let server = server(&format!(
        "[livekit]\nws_url = \"wss://calls.example\"\napi_url = \"{livekit}\"\napi_key = \"key\"\napi_secret = \"{}\"\n\
         [push.apns]\nkey = {key:?}\nkey_id = \"KEY\"\nteam_id = \"TEAM\"\ntopic = \"app\"\nurl = \"{apns}\"\n",
        "s".repeat(32)
    ))
    .await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "laptop").await;
    let chat = bob.start_dm("alice").await.unwrap();
    alice.sync().await.unwrap();
    alice.accept_request(&chat).unwrap();
    let hers = server.link(&alice, "laptop").await;
    for client in [&alice, &hers, &bob, &alice] {
        client.sync().await.unwrap();
    }

    assert!(alice.register_push("apns", Some("../elsewhere".into()), None).await.is_err(), "tokens are hex");
    alice.register_push("apns", Some("aa".into()), Some("bb".into())).await.unwrap();

    let message = bob.send_text(&chat, "a secret").await.unwrap();
    let push = next(&mut pushes).await;
    assert_eq!((push.token.as_str(), push.kind.as_str(), push.topic.as_str()), ("aa", "alert", "app"));
    assert_eq!(push.body, json!({ "aps": { "alert": "New message", "sound": "default", "content-available": 1 } }));

    // A reaction fetches without announcing, even right after a message.
    bob.react(&chat, &message.id, Some("👍")).await.unwrap();
    let push = next(&mut pushes).await;
    assert_eq!((push.token.as_str(), push.kind.as_str()), ("aa", "background"));
    assert_eq!(push.body, json!({ "aps": { "content-available": 1 } }));

    // Calls ring through the call token.
    let call = bob.start_call(&chat, false).await.unwrap();
    let push = next(&mut pushes).await;
    assert_eq!((push.token.as_str(), push.kind.as_str(), push.topic.as_str()), ("bb", "voip", "app.voip"));
    assert_eq!(push.body, json!({ "aps": {} }));
    // Answering on her laptop stops the phone.
    hers.sync().await.unwrap();
    let mut events = alice.events();
    hers.join_call(&chat, &call.call_id).await.unwrap();
    timeout(Duration::from_secs(5), async {
        loop {
            alice.sync().await.unwrap();
            while let Ok(event) = events.try_recv() {
                if matches!(event, Event::CallHandled { ref call_id } if *call_id == call.call_id) {
                    return;
                }
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the phone hears the call was answered");
    bob.sync().await.unwrap();
    bob.end_call(&chat, &call.call_id, false).await.unwrap();

    // What she does on her laptop neither rings nor announces on her phone.
    tokio::time::sleep(Duration::from_millis(5_200)).await;
    while pushes.try_recv().is_ok() {}
    hers.sync().await.unwrap();
    hers.send_text(&chat, "from my laptop").await.unwrap();
    assert_eq!(next(&mut pushes).await.kind, "background");
    hers.start_call(&chat, false).await.unwrap();
    none(&mut pushes).await;

    // A token Apple no longer knows is forgotten.
    alice.register_push("apns", Some("dead".into()), None).await.unwrap();
    bob.sync().await.unwrap();
    bob.send_text(&chat, "gone").await.unwrap();
    assert_eq!(next(&mut pushes).await.token, "dead");
    tokio::time::sleep(Duration::from_millis(5_200)).await;
    bob.send_text(&chat, "still gone").await.unwrap();
    none(&mut pushes).await;
}
