//! What reaches the push services of iPhones and Android phones, and when.

mod common;

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Json, Router,
    extract::Path,
    http::{HeaderMap, StatusCode},
    routing::post,
};
use common::{BadConnection, TestServer, fake_livekit, server, with_calls};
use p256::pkcs8::{EncodePrivateKey, LineEnding};
use serde_json::{Value, json};
use tether_core::{Client, ConversationKind, Event};
use tokio::{net::TcpListener, sync::mpsc, time::timeout};

#[derive(Debug)]
struct Push {
    token: String,
    kind: String,
    topic: String,
    body: Value,
}

/// A stand-in for APNs. The token "dead" belongs to an uninstalled app,
/// "bad" is never taken, and "f1a4e" not the first time.
async fn fake_apns() -> (String, mpsc::UnboundedReceiver<Push>) {
    let (sender, receiver) = mpsc::unbounded_channel();
    let failed = Arc::new(Mutex::new(false));
    let router = Router::new().route(
        "/3/device/{token}",
        post(move |Path(token): Path<String>, headers: HeaderMap, Json(body): Json<Value>| async move {
            let header = |name: &str| headers[name].to_str().unwrap().to_owned();
            assert!(header("authorization").starts_with("bearer ") || header("authorization").starts_with("Bearer "));
            let status = match token.as_str() {
                "dead" => StatusCode::GONE,
                "bad" => StatusCode::BAD_REQUEST,
                "f1a4e" if !std::mem::replace(&mut *failed.lock().unwrap(), true) => StatusCode::SERVICE_UNAVAILABLE,
                _ => StatusCode::OK,
            };
            let _ = sender.send(Push { token, kind: header("apns-push-type"), topic: header("apns-topic"), body });
            status
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });
    (url, receiver)
}

/// A server that pushes to that, with more `[push]` settings, and more
/// sections.
async fn apns_server(apns: &str, push: &str, more: &str) -> TestServer {
    let keys = tempfile::tempdir().unwrap();
    let key = keys.path().join("apns.p8");
    let secret = p256::SecretKey::random(&mut rand::rngs::OsRng);
    std::fs::write(&key, secret.to_pkcs8_pem(LineEnding::LF).unwrap().as_bytes()).unwrap();
    // Behind a proxy, which says who asks.
    server(&format!(
        "trust_proxy = true\n[push]\n{push}\n[push.apns]\nkey = {key:?}\nkey_id = \"KEY\"\nteam_id = \"TEAM\"\ntopic = \"app\"\nurl = \"{apns}\"\n{more}"
    ))
    .await
}

/// Alice's phone and Bob, who have a conversation.
async fn alice_and_bob(server: &TestServer) -> (Client, Client, String) {
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "laptop").await;
    let chat = bob.start_dm("alice").await.unwrap();
    alice.sync().await.unwrap();
    alice.accept_request(&chat).unwrap();
    for client in [&alice, &bob, &alice] {
        client.sync().await.unwrap();
    }
    (alice, bob, chat)
}

async fn next(pushes: &mut mpsc::UnboundedReceiver<Push>) -> Push {
    timeout(Duration::from_secs(5), pushes.recv()).await.expect("a push").unwrap()
}

/// The next that the phone does something for, besides fetching what's there.
async fn shown(pushes: &mut mpsc::UnboundedReceiver<Push>) -> Push {
    loop {
        let push = next(pushes).await;
        if push.kind != "background" {
            break push;
        }
    }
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
    let calls = format!(
        "[livekit]\nws_url = \"wss://calls.example\"\napi_url = \"{livekit}\"\napi_key = \"key\"\napi_secret = \"{}\"",
        "s".repeat(32)
    );
    let server = apns_server(&apns, "", &calls).await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "laptop").await;
    let chat = bob.start_dm("alice").await.unwrap();
    alice.sync().await.unwrap();
    alice.accept_request(&chat).unwrap();
    let hers = server.link(&alice, "laptop").await;
    for client in [&alice, &hers, &bob, &alice] {
        client.sync().await.unwrap();
    }

    assert!(alice.register_push("apns", Some("../elsewhere".into()), None, None).await.is_err(), "tokens are hex");
    // iOS gives the two tokens one at a time: registering with one keeps the other.
    alice.register_push("apns", Some("aa".into()), None, None).await.unwrap();
    alice.register_push("apns", None, Some("bb".into()), None).await.unwrap();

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
    alice.register_push("apns", Some("dead".into()), None, None).await.unwrap();
    bob.sync().await.unwrap();
    bob.send_text(&chat, "gone").await.unwrap();
    assert_eq!(next(&mut pushes).await.token, "dead");
    tokio::time::sleep(Duration::from_millis(5_200)).await;
    bob.send_text(&chat, "still gone").await.unwrap();
    none(&mut pushes).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_kept_quiet_for_another_device_is_announced_if_nobody_looks() {
    let (apns, mut pushes) = fake_apns().await;
    let server = apns_server(&apns, "hold_seconds = 1", "").await;
    let laptop = server.register("alice", "laptop").await;
    let bob = server.register("bob", "laptop").await;
    let chat = bob.start_dm("alice").await.unwrap();
    laptop.sync().await.unwrap();
    laptop.accept_request(&chat).unwrap();
    let phone = server.link(&laptop, "phone").await;
    for client in [&laptop, &phone, &bob, &laptop, &phone] {
        client.sync().await.unwrap();
    }
    phone.register_push("apns", Some("aa".into()), None, None).await.unwrap();
    laptop.set_in_use(true);
    let _stream = laptop.spawn_stream();
    timeout(Duration::from_secs(5), async {
        while server.state.in_use.devices().is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the server heard");
    while pushes.try_recv().is_ok() {}

    // Not looked at on the laptop: the phone hears after all.
    bob.send_text(&chat, "are you there").await.unwrap();
    none(&mut pushes).await;
    let push = next(&mut pushes).await;
    assert_eq!((push.token.as_str(), push.kind.as_str()), ("aa", "alert"));
    let mut events = phone.events();
    phone.sync().await.unwrap();
    let silent = std::iter::from_fn(|| events.try_recv().ok())
        .find_map(|event| match event {
            Event::Message { silent, .. } => Some(silent),
            _ => None,
        })
        .expect("the message came");
    assert!(!silent, "and shows it");

    // Read on the laptop in time: the phone stays quiet.
    tokio::time::sleep(Duration::from_millis(5_200)).await;
    bob.send_text(&chat, "still there?").await.unwrap();
    laptop.sync().await.unwrap();
    laptop.mark_read(&chat).unwrap();
    laptop.send_read_receipt(&chat).await.unwrap();
    // Only the quiet wake that takes back the first message's notification.
    assert_eq!(next(&mut pushes).await.kind, "background");
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    none(&mut pushes).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_catching_up_stays_quiet_about_what_was_read_elsewhere() {
    let server = server("").await;
    let laptop = server.register("alice", "laptop").await;
    let bob = server.register("bob", "laptop").await;
    let chat = bob.start_dm("alice").await.unwrap();
    laptop.sync().await.unwrap();
    laptop.accept_request(&chat).unwrap();
    let phone = server.link(&laptop, "phone").await;
    for client in [&laptop, &phone, &bob, &laptop, &phone] {
        client.sync().await.unwrap();
    }
    let quiet = |events: &mut tokio::sync::broadcast::Receiver<Event>| -> Vec<bool> {
        std::iter::from_fn(|| events.try_recv().ok())
            .filter_map(|event| match event {
                Event::Message { silent, .. } => Some(silent),
                _ => None,
            })
            .collect()
    };

    // Read on the laptop while the phone was asleep.
    bob.send_text(&chat, "one").await.unwrap();
    bob.send_text(&chat, "two").await.unwrap();
    laptop.sync().await.unwrap();
    laptop.mark_read(&chat).unwrap();
    laptop.send_read_receipt(&chat).await.unwrap();
    bob.send_text(&chat, "three").await.unwrap();
    let mut events = phone.events();
    phone.sync().await.unwrap();
    assert_eq!(quiet(&mut events), [true, true, false], "only the unread one notifies");
}

#[tokio::test(flavor = "multi_thread")]
async fn reading_on_another_device_wakes_the_phone_to_take_its_notification_back() {
    let (apns, mut pushes) = fake_apns().await;
    let server = apns_server(&apns, "", "").await;
    let laptop = server.register("alice", "laptop").await;
    let bob = server.register("bob", "laptop").await;
    let chat = bob.start_dm("alice").await.unwrap();
    laptop.sync().await.unwrap();
    laptop.accept_request(&chat).unwrap();
    let phone = server.link(&laptop, "phone").await;
    for client in [&laptop, &phone, &bob, &laptop, &phone] {
        client.sync().await.unwrap();
    }
    phone.register_push("apns", Some("aa".into()), None, None).await.unwrap();
    while pushes.try_recv().is_ok() {}

    // A read receipt for a conversation the phone never notified about
    // wakes nothing.
    laptop.mark_read(&chat).unwrap();
    laptop.send_read_receipt(&chat).await.unwrap();
    none(&mut pushes).await;

    // The phone announced a message; reading it on the laptop right after
    // still wakes the phone, once, to tidy up.
    bob.send_text(&chat, "look at this").await.unwrap();
    assert_eq!(next(&mut pushes).await.kind, "alert");
    laptop.sync().await.unwrap();
    laptop.mark_read(&chat).unwrap();
    laptop.send_read_receipt(&chat).await.unwrap();
    let push = next(&mut pushes).await;
    assert_eq!((push.token.as_str(), push.kind.as_str()), ("aa", "background"));
    let mut events = phone.events();
    phone.sync().await.unwrap();
    assert!(
        std::iter::from_fn(|| events.try_recv().ok()).any(|event| matches!(event, Event::ConversationsChanged)),
        "the phone learns it was read"
    );
    assert_eq!(phone.conversation(&chat).unwrap().unread, 0);
    laptop.send_read_receipt(&chat).await.unwrap();
    none(&mut pushes).await;

    // The same for one it got over its own connection, which is gone by the
    // time it's read.
    let connection = server.state.notifier.subscribe(&phone.account().device_id);
    bob.send_text(&chat, "and this").await.unwrap();
    phone.sync().await.unwrap();
    drop(connection);
    none(&mut pushes).await;
    laptop.sync().await.unwrap();
    laptop.mark_read(&chat).unwrap();
    laptop.send_read_receipt(&chat).await.unwrap();
    assert_eq!(next(&mut pushes).await.kind, "background");
}

#[tokio::test(flavor = "multi_thread")]
async fn messages_close_together_get_one_more_push_unless_the_phone_has_them() {
    let (apns, mut pushes) = fake_apns().await;
    let server = apns_server(&apns, "", "").await;
    let (alice, bob, chat) = alice_and_bob(&server).await;
    alice.register_push("apns", Some("aa".into()), None, None).await.unwrap();

    // Two come right after the first, which the phone fetched before: it's
    // told once more, not twice.
    bob.send_text(&chat, "one").await.unwrap();
    assert_eq!(next(&mut pushes).await.kind, "alert");
    alice.sync().await.unwrap();
    bob.send_text(&chat, "two").await.unwrap();
    bob.send_text(&chat, "three").await.unwrap();
    none(&mut pushes).await;
    assert_eq!(next(&mut pushes).await.kind, "alert");
    tokio::time::sleep(Duration::from_millis(4_500)).await;
    none(&mut pushes).await;

    // Fetched before that second push: it isn't needed.
    bob.send_text(&chat, "four").await.unwrap();
    assert_eq!(next(&mut pushes).await.kind, "alert");
    bob.send_text(&chat, "five").await.unwrap();
    alice.sync().await.unwrap();
    tokio::time::sleep(Duration::from_millis(4_500)).await;
    none(&mut pushes).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_push_that_fails_is_tried_again_unless_it_never_would_be_taken() {
    let (apns, mut pushes) = fake_apns().await;
    let server = apns_server(&apns, "", "").await;
    let (alice, bob, chat) = alice_and_bob(&server).await;

    alice.register_push("apns", Some("f1a4e".into()), None, None).await.unwrap();
    bob.send_text(&chat, "one").await.unwrap();
    assert_eq!(next(&mut pushes).await.token, "f1a4e");
    assert_eq!(next(&mut pushes).await.token, "f1a4e", "tried again");
    tokio::time::sleep(Duration::from_millis(4_500)).await;
    none(&mut pushes).await;

    alice.register_push("apns", Some("bad".into()), None, None).await.unwrap();
    bob.send_text(&chat, "two").await.unwrap();
    assert_eq!(next(&mut pushes).await.token, "bad");
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    none(&mut pushes).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_connected_phone_that_takes_nothing_gets_a_push_after_all() {
    let (apns, mut pushes) = fake_apns().await;
    let server = apns_server(&apns, "taken_seconds = 1", "").await;
    let (alice, bob, chat) = alice_and_bob(&server).await;
    alice.register_push("apns", Some("aa".into()), None, None).await.unwrap();

    // The connection is there as far as the server knows, but the phone is
    // out of reach.
    let connection = server.state.notifier.subscribe(&alice.account().device_id);
    bob.send_text(&chat, "one").await.unwrap();
    none(&mut pushes).await;
    assert_eq!(next(&mut pushes).await.kind, "alert");
    alice.sync().await.unwrap();

    // Taken in time: none.
    tokio::time::sleep(Duration::from_millis(4_100)).await;
    bob.send_text(&chat, "two").await.unwrap();
    alice.sync().await.unwrap();
    tokio::time::sleep(Duration::from_millis(1_200)).await;
    none(&mut pushes).await;
    drop(connection);
}

/// A server that pushes to a stand-in for Google's, which answers each push
/// with what `answer` says for its token.
async fn fcm_server(
    push: &str,
    answer: fn(&str) -> (StatusCode, Value),
) -> (TestServer, mpsc::UnboundedReceiver<Value>) {
    let (sender, pushes) = mpsc::unbounded_channel::<Value>();
    let router = Router::new()
        .route("/token", post(|| async { Json(json!({ "access_token": "token", "expires_in": 3600 })) }))
        .route(
            "/v1/projects/tests/messages:send",
            post(move |Json(body): Json<Value>| async move {
                let message = body["message"].clone();
                let (status, said) = answer(message["token"].as_str().unwrap());
                let _ = sender.send(message);
                (status, Json(said))
            }),
        );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let google = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });
    let keys = tempfile::tempdir().unwrap();
    let credentials = keys.path().join("fcm.json");
    let account = json!({
        "project_id": "tests",
        "client_email": "tests@example.com",
        "private_key": include_str!("data/made-up-google-key.pem"),
        "token_uri": format!("{google}/token"),
        "fcm_url": google,
    });
    std::fs::write(&credentials, account.to_string()).unwrap();
    (server(&format!("[push]\n{push}\nfcm_credentials = {credentials:?}\n")).await, pushes)
}

#[tokio::test(flavor = "multi_thread")]
async fn android_wakes_at_once_only_for_what_shows() {
    let (server, mut pushes) = fcm_server("", |_| (StatusCode::OK, json!({}))).await;
    let (alice, bob, chat) = alice_and_bob(&server).await;
    alice.register_push("fcm", Some("aa".into()), None, None).await.unwrap();

    let message = bob.send_text(&chat, "a secret").await.unwrap();
    let push = timeout(Duration::from_secs(5), pushes.recv()).await.expect("a push").unwrap();
    assert_eq!(
        push,
        json!({
            "token": "aa",
            "data": { "wake": "message" },
            "android": { "priority": "HIGH", "ttl": "86400s", "collapse_key": "message" },
        })
    );
    bob.react(&chat, &message.id, Some("👍")).await.unwrap();
    let push = timeout(Duration::from_secs(5), pushes.recv()).await.expect("a push").unwrap();
    assert_eq!(push["data"], json!({ "wake": "inbox" }));
    assert_eq!(push["android"], json!({ "priority": "NORMAL", "ttl": "86400s", "collapse_key": "inbox" }));
}

/// Google says in several ways that a token is no good any more. A "not
/// found" that isn't about the token (the project is gone, say) mustn't cost
/// everyone theirs.
#[tokio::test(flavor = "multi_thread")]
async fn androids_dead_tokens_are_forgotten_and_only_those() {
    let (server, mut pushes) = fcm_server("", |token| match token {
        "uninstalled" => (
            StatusCode::NOT_FOUND,
            json!({ "error": { "code": 404, "status": "NOT_FOUND", "details": [{ "errorCode": "UNREGISTERED" }] } }),
        ),
        "garbled" => (
            StatusCode::BAD_REQUEST,
            json!({ "error": {
                "code": 400, "status": "INVALID_ARGUMENT",
                "message": "The registration token is not a valid FCM registration token",
            } }),
        ),
        "another-project" => (
            StatusCode::FORBIDDEN,
            json!({ "error": { "code": 403, "details": [{ "errorCode": "SENDER_ID_MISMATCH" }] } }),
        ),
        _ => (StatusCode::NOT_FOUND, json!({ "error": { "code": 404, "status": "NOT_FOUND" } })),
    })
    .await;
    let (alice, bob, chat) = alice_and_bob(&server).await;
    for (token, kept) in [("uninstalled", false), ("garbled", false), ("another-project", true), ("good", true)] {
        alice.register_push("fcm", Some(token.into()), None, None).await.unwrap();
        bob.send_text(&chat, "hello").await.unwrap();
        // At most one every few seconds.
        let push = timeout(Duration::from_secs(8), pushes.recv()).await.expect("a push").unwrap();
        assert_eq!(push["token"], token);
        tokio::time::sleep(Duration::from_millis(300)).await;
        let now: Option<String> = server
            .database()
            .query_row("SELECT push_token FROM devices WHERE push_service = 'fcm'", [], |row| row.get(0))
            .unwrap();
        assert_eq!(now.as_deref(), kept.then_some(token));
    }
}

/// Blocking someone hides what they write. Their phone mustn't buzz or ring
/// for it either.
#[tokio::test(flavor = "multi_thread")]
async fn blocked_people_cant_make_a_phone_ring() {
    let (apns, mut pushes) = fake_apns().await;
    let livekit = fake_livekit().await;
    let calls = format!(
        "[livekit]\nws_url = \"wss://calls.example\"\napi_url = \"{livekit}\"\napi_key = \"key\"\napi_secret = \"{}\"",
        "s".repeat(32)
    );
    let server = apns_server(&apns, "", &calls).await;
    let (alice, bob, chat) = alice_and_bob(&server).await;
    alice.register_push("apns", Some("aa".into()), Some("bb".into()), None).await.unwrap();
    alice.block(&bob.account().user_id).await.unwrap();
    bob.send_text(&chat, "let me in").await.unwrap();
    let call = bob.start_call(&chat, false).await.unwrap();
    none(&mut pushes).await;
    bob.end_call(&chat, &call.call_id, false).await.unwrap();
    none(&mut pushes).await;

    alice.sync().await.unwrap();
    alice.unblock(&bob.account().user_id).await.unwrap();
    bob.send_text(&chat, "thanks").await.unwrap();
    assert_eq!(next(&mut pushes).await.kind, "alert");
    bob.start_call(&chat, false).await.unwrap();
    assert_eq!(next(&mut pushes).await.kind, "voip");
}

/// Somebody new can call, but until that's been accepted it's only told of.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_rings_only_for_people_its_owner_has_dealt_with() {
    let (apns, mut pushes) = fake_apns().await;
    let calls = format!(
        "[livekit]\nws_url = \"wss://calls.example\"\napi_url = \"{}\"\napi_key = \"key\"\napi_secret = \"{}\"",
        fake_livekit().await,
        "s".repeat(32)
    );
    let server = apns_server(&apns, "", &calls).await;
    let alice = server.register("alice", "phone").await;
    let [bob, carol] = [server.register("bob", "laptop").await, server.register("carol", "laptop").await];
    alice.register_push("apns", Some("aa".into()), None, None).await.unwrap();
    alice.register_push("apns", None, Some("bb".into()), None).await.unwrap();
    // What the phone is sent when she's called, besides that there's something
    // to fetch. A call in a group rings only whoever is wanted there.
    let mut a_call_is = async |expected: &str, from: &Client, chat: &str| {
        from.sync().await.unwrap();
        let group = from.conversation(chat).unwrap().kind == ConversationKind::Group;
        // One is told of a lot at once only once.
        let not_together = tokio::time::sleep(Duration::from_millis(4100));
        if group || expected == "alert" {
            not_together.await;
        }
        while pushes.try_recv().is_ok() {}
        let call = from.start_call(chat, false).await.unwrap();
        if group {
            assert_eq!(shown(&mut pushes).await.kind, "alert", "that it began");
            if expected == "alert" {
                tokio::time::sleep(Duration::from_millis(4100)).await;
            }
            from.ring(chat, &call.call_id, &alice.account().user_id).await.unwrap();
        }
        assert_eq!(shown(&mut pushes).await.kind, expected);
        from.end_call(chat, &call.call_id, false).await.unwrap();
    };

    let chat = bob.start_dm("alice").await.unwrap();
    alice.sync().await.unwrap();
    a_call_is("alert", &bob, &chat).await;
    alice.accept_request(&chat).unwrap();
    alice.sync().await.unwrap();
    a_call_is("voip", &bob, &chat).await;

    // In a group she has never said anything in: only those she knows.
    let group = bob.create_group("Trip", &["alice".into(), "carol".into()]).await.unwrap();
    for client in [&alice, &carol] {
        client.sync().await.unwrap();
    }
    a_call_is("voip", &bob, &group).await;
    a_call_is("alert", &carol, &group).await;
    alice.send_text(&group, "I'm in").await.unwrap();
    a_call_is("voip", &carol, &group).await;
    // One that she began herself.
    let theirs = alice.start_dm("carol").await.unwrap();
    a_call_is("voip", &carol, &theirs).await;
}

/// Everybody in a group hears that a call began. Whoever is in it rings one of
/// the others, and that one's phone only.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_in_a_group_rings_only_who_is_wanted() {
    let (apns, mut pushes) = fake_apns().await;
    let server = apns_server(&apns, "", &with_calls(&fake_livekit().await)).await;
    let [alice, bob, carol] = [
        server.register("alice", "phone").await,
        server.register("bob", "phone").await,
        server.register("carol", "laptop").await,
    ];
    let group = carol.create_group("Trip", &["alice".into(), "bob".into()]).await.unwrap();
    for (client, alerts, calls) in [(&alice, "aa", "ab"), (&bob, "ba", "bb")] {
        client.sync().await.unwrap();
        client.accept_request(&group).unwrap();
        client.sync().await.unwrap();
        client.register_push("apns", Some(alerts.into()), Some(calls.into()), None).await.unwrap();
    }
    carol.sync().await.unwrap();
    while pushes.try_recv().is_ok() {}

    let call = carol.start_call(&group, false).await.unwrap();
    let mut told = [shown(&mut pushes).await, shown(&mut pushes).await].map(|push| (push.kind, push.token));
    told.sort();
    assert_eq!(told, [("alert", "aa"), ("alert", "ba")].map(|(kind, token)| (kind.to_owned(), token.to_owned())));

    carol.ring(&group, &call.call_id, &bob.account().user_id).await.unwrap();
    let push = shown(&mut pushes).await;
    assert_eq!((push.kind.as_str(), push.token.as_str()), ("voip", "bb"));
    while let Ok(push) = timeout(Duration::from_millis(600), pushes.recv()).await {
        assert_eq!(push.unwrap().kind, "background");
    }
}

/// A message kept quiet for a moment, and then the server is killed: the
/// phone is told once it's back, and only once.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_is_announced_also_when_the_server_stops_before_that() {
    let (apns, mut pushes) = fake_apns().await;
    let keys = tempfile::tempdir().unwrap();
    let key = keys.path().join("apns.p8");
    let secret = p256::SecretKey::random(&mut rand::rngs::OsRng);
    std::fs::write(&key, secret.to_pkcs8_pem(LineEnding::LF).unwrap().as_bytes()).unwrap();
    let settings = format!(
        "[push]\nhold_seconds = 2\ntaken_seconds = 1\n[push.apns]\nkey = {key:?}\nkey_id = \"KEY\"\n\
         team_id = \"TEAM\"\ntopic = \"app\"\nurl = \"{apns}\""
    );
    let first = tokio::runtime::Runtime::new().unwrap();
    let server = first.spawn(async move { server(&settings).await }).await.unwrap();
    let laptop = server.register("alice", "laptop").await;
    let bob = server.register("bob", "laptop").await;
    let chat = bob.start_dm("alice").await.unwrap();
    laptop.sync().await.unwrap();
    laptop.accept_request(&chat).unwrap();
    let phone = server.link(&laptop, "phone").await;
    for client in [&laptop, &phone, &bob, &laptop, &phone] {
        client.sync().await.unwrap();
    }
    phone.register_push("apns", Some("aa".into()), None, None).await.unwrap();
    laptop.set_in_use(true);
    let _stream = laptop.spawn_stream();
    timeout(Duration::from_secs(5), async {
        while server.state.in_use.devices().is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the server heard");
    while pushes.try_recv().is_ok() {}

    // One that's read on the laptop in the meantime is done with.
    let to_announce = || -> i64 {
        let query = "SELECT COUNT(*) FROM inbox WHERE announce = 1 AND device_id = ?1";
        server.database().query_row(query, [&phone.account().device_id], |row| row.get(0)).unwrap()
    };
    bob.send_text(&chat, "good morning").await.unwrap();
    assert_eq!(to_announce(), 1);
    laptop.sync().await.unwrap();
    laptop.mark_read(&chat).unwrap();
    laptop.send_read_receipt(&chat).await.unwrap();
    timeout(Duration::from_secs(6), async {
        while to_announce() > 0 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("it's not to be announced any more");
    while pushes.try_recv().is_ok() {}

    bob.send_text(&chat, "are you there").await.unwrap();
    none(&mut pushes).await;
    first.shutdown_background();
    let start = || async {
        let config = tether_server::config::Config::load(&server.dir.path().join("tether.toml")).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        tokio::spawn(tether_server::serve(tether_server::state(config).unwrap(), listener));
    };
    start().await;
    let push = next(&mut pushes).await;
    assert_eq!((push.token.as_str(), push.kind.as_str()), ("aa", "alert"));
    tokio::time::sleep(Duration::from_millis(300)).await;
    start().await;
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    none(&mut pushes).await;
}

/// What a server has written down to wake the phones on it.
fn kept_for_pushes(server: &TestServer) -> Vec<(String, Option<String>, Option<String>, bool)> {
    let database = server.database();
    let mut devices = database
        .prepare(
            "SELECT push_service, push_token, voip_token, push_tickets FROM devices WHERE push_service IS NOT NULL",
        )
        .unwrap();
    let all = devices.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))).unwrap();
    all.collect::<Result<_, _>>().unwrap()
}

/// Somebody's own server doesn't have the keys for the apps in the stores.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_without_keys_has_another_wake_its_phones() {
    let (apns, mut pushes) = fake_apns().await;
    let ours = apns_server(&apns, "pass_on = true", "").await;
    let road = BadConnection::to(&ours).await;
    let calls = with_calls(&fake_livekit().await);
    let theirs = server(&format!("[push]\nthrough = \"{}/\"\n{calls}", road.url)).await;
    let (alice, bob, chat) = alice_and_bob(&theirs).await;

    // iOS gives the two tokens one at a time.
    let app = || Some("app".to_owned());
    alice.register_push("apns-nse", Some("aa".into()), None, app()).await.unwrap();
    alice.register_push("apns-nse", None, Some("bb".into()), app()).await.unwrap();
    let kept = kept_for_pushes(&theirs);
    let [(service, Some(token), Some(voip), true)] = &kept[..] else { panic!("{kept:?}") };
    assert_eq!(service, "apns-nse");
    assert!(token.len() > 40 && voip.len() > 40 && token != voip);
    assert_eq!(kept_for_pushes(&ours), [], "and ours keeps nothing");

    let message = bob.send_text(&chat, "a secret").await.unwrap();
    let push = next(&mut pushes).await;
    assert_eq!((push.token.as_str(), push.kind.as_str(), push.topic.as_str()), ("aa", "alert", "app"));
    assert_eq!(push.body, json!({ "aps": { "alert": "New message", "sound": "default", "mutable-content": 1 } }));
    bob.react(&chat, &message.id, Some("👍")).await.unwrap();
    let push = next(&mut pushes).await;
    assert_eq!((push.token.as_str(), push.kind.as_str()), ("aa", "background"));
    let call = bob.start_call(&chat, false).await.unwrap();
    let push = next(&mut pushes).await;
    assert_eq!((push.token.as_str(), push.kind.as_str(), push.topic.as_str()), ("bb", "voip", "app.voip"));
    bob.end_call(&chat, &call.call_id, false).await.unwrap();
    assert_eq!(next(&mut pushes).await.kind, "background", "to stop ringing");

    // Tether tells its server each time it starts. That's nobody else's business.
    assert_eq!(road.take_asked().iter().filter(|path| path.contains("tickets")).count(), 2);
    alice.register_push("apns-nse", Some("aa".into()), Some("bb".into()), app()).await.unwrap();
    assert_eq!(road.take_asked(), [""; 0]);
    assert_eq!(kept_for_pushes(&theirs), kept);

    // Signing out ends it, without any help.
    alice.register_push("none", None, None, None).await.unwrap();
    assert_eq!(kept_for_pushes(&theirs), [("none".into(), None, None, false)]);
}

/// Nothing shows two servers that it's the same phone on both.
#[tokio::test(flavor = "multi_thread")]
async fn each_server_gets_its_own_ticket_for_a_phone() {
    let (apns, _pushes) = fake_apns().await;
    let ours = apns_server(&apns, "pass_on = true", "").await;
    let mut tickets = Vec::new();
    for _ in 0..2 {
        let theirs = server(&format!("[push]\nthrough = \"{}\"\n", ours.url)).await;
        let alice = theirs.register("alice", "phone").await;
        alice.register_push("apns", Some("aa".into()), None, None).await.unwrap();
        tickets.extend(kept_for_pushes(&theirs).into_iter().map(|(_, ticket, ..)| ticket.unwrap()));
    }
    assert_eq!(tickets.len(), 2);
    assert_ne!(tickets[0], tickets[1]);
}

/// A server got keys of its own, or has none any more. iOS gives an app its
/// two tokens one at a time, and what the other was before is no use now.
#[tokio::test(flavor = "multi_thread")]
async fn tickets_and_tokens_arent_kept_side_by_side() {
    let (apns, _pushes) = fake_apns().await;
    let ours = apns_server(&apns, "pass_on = true", "").await;
    let theirs = server(&format!("[push]\nthrough = \"{}\"\n", ours.url)).await;
    for (server, tickets) in [(&ours, false), (&theirs, true)] {
        let alice = server.register("alice", "phone").await;
        for (token, voip) in [(Some("aa"), None), (None, Some("bb"))] {
            let before =
                "UPDATE devices SET push_service = 'apns', push_token = 'c', voip_token = 'd', push_tickets = ?1";
            server.database().execute(before, [!tickets]).unwrap();
            let (token, voip) = (token.map(str::to_owned), voip.map(str::to_owned));
            alice.register_push("apns", token.clone(), voip.clone(), None).await.unwrap();
            let kept = kept_for_pushes(server);
            let [(_, now, voip_now, with)] = &kept[..] else { panic!("{kept:?}") };
            assert_eq!((now.is_some(), voip_now.is_some(), *with), (token.is_some(), voip.is_some(), tickets));
        }
    }
}

/// The app was deleted, say. What can't be reached just now is tried again.
#[tokio::test(flavor = "multi_thread")]
async fn another_server_hears_what_became_of_a_push() {
    let (apns, mut pushes) = fake_apns().await;
    let ours = apns_server(&apns, "pass_on = true", "").await;
    let theirs = server(&format!("[push]\nthrough = \"{}\"\n", ours.url)).await;
    let (alice, bob, chat) = alice_and_bob(&theirs).await;
    for (token, times, stays) in [("f1a4e", 2, true), ("bad", 1, true), ("dead", 1, false)] {
        alice.register_push("apns", Some(token.into()), None, None).await.unwrap();
        bob.send_text(&chat, "hello").await.unwrap();
        for _ in 0..times {
            assert_eq!(next(&mut pushes).await.token, token);
        }
        // At most one every few seconds.
        tokio::time::sleep(Duration::from_millis(4_500)).await;
        none(&mut pushes).await;
        let kept = kept_for_pushes(&theirs);
        assert_eq!((kept[0].1.is_some(), kept[0].3), (stays, true), "{token}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_goes_through_another_only_if_it_has_to() {
    let ok = |_: &str| (StatusCode::OK, json!({}));
    let (ours, mut at_ours) = fcm_server("pass_on = true", ok).await;
    let (theirs, mut at_theirs) = fcm_server(&format!("through = \"{}\"", ours.url), ok).await;
    let (alice, bob, chat) = alice_and_bob(&theirs).await;
    // They made this app themselves (or it doesn't say).
    for app in [Some("tests"), None] {
        alice.register_push("fcm", Some("aa".into()), None, app.map(str::to_owned)).await.unwrap();
        assert_eq!(kept_for_pushes(&theirs), [("fcm".into(), Some("aa".into()), None, false)]);
    }
    bob.send_text(&chat, "one").await.unwrap();
    assert_eq!(timeout(Duration::from_secs(5), at_theirs.recv()).await.unwrap().unwrap()["token"], "aa");
    // Nobody here has the keys for that one.
    let unknown = alice.register_push("fcm", Some("aa".into()), None, Some("elsewhere".into())).await;
    assert!(unknown.unwrap_err().to_string().contains("doesn't have the keys"));
    assert!(at_ours.try_recv().is_err());

    // Theirs can only wake Android phones, and ours neither.
    let iphone = alice.register_push("apns", Some("aa".into()), None, Some("app".into())).await;
    assert!(iphone.is_err());

    let keyless = server(&format!("[push]\nthrough = \"{}\"", ours.url)).await;
    let (alice, bob, chat) = alice_and_bob(&keyless).await;
    alice.register_push("fcm", Some("aa".into()), None, Some("tests".into())).await.unwrap();
    let message = bob.send_text(&chat, "two").await.unwrap();
    let push = timeout(Duration::from_secs(5), at_ours.recv()).await.unwrap().unwrap();
    assert_eq!((&push["token"], &push["data"]["wake"]), (&json!("aa"), &json!("message")));
    assert_eq!(push["android"]["priority"], "HIGH");
    bob.react(&chat, &message.id, Some("👍")).await.unwrap();
    let push = timeout(Duration::from_secs(5), at_ours.recv()).await.unwrap().unwrap();
    assert_eq!((&push["data"]["wake"], &push["android"]["priority"]), (&json!("inbox"), &json!("NORMAL")));

    // Without a word about another, a server without keys wakes nobody.
    let alone = server("").await;
    let (alice, ..) = alice_and_bob(&alone).await;
    alice.register_push("fcm", Some("aa".into()), None, Some("tests".into())).await.unwrap();
    assert_eq!(kept_for_pushes(&alone), [("fcm".into(), Some("aa".into()), None, false)]);
}

/// Anyone can ask it, so it mustn't do more than wake the phone that gave its
/// ticket away, and not without end.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_ticket_is_good_for() {
    let (apns, mut pushes) = fake_apns().await;
    let ours = apns_server(&apns, "pass_on = true", "").await;
    let post = async |server: &TestServer, path: &str, body: Value| {
        let response = reqwest::Client::new().post(format!("{}{path}", server.url)).json(&body).send().await.unwrap();
        (response.status().as_u16(), response.json::<Value>().await.unwrap_or_default())
    };
    let tickets = |token: &str| json!({ "service": "apns", "token": token, "voip_token": "bb", "apart": "theirs" });
    let (status, given) = post(&ours, "/v1/push/tickets", tickets("aa")).await;
    assert_eq!(status, 200, "{given}");
    let pass = |ticket: &Value, wake: &str| json!({ "ticket": ticket, "wake": wake });
    for (body, answer) in [
        (pass(&given["token"], "fetch"), 204),
        (pass(&given["voip_token"], "ring"), 204),
        (pass(&given["voip_token"], "announce"), 400),
        (pass(&json!("made up"), "fetch"), 410),
        (pass(&given["token"], "Buy now!"), 422),
    ] {
        assert_eq!(post(&ours, "/v1/push/pass", body.clone()).await.0, answer, "{body}");
    }
    assert_eq!((next(&mut pushes).await.kind, next(&mut pushes).await.kind), ("background".into(), "voip".into()));
    none(&mut pushes).await;
    assert_eq!(post(&ours, "/v1/push/tickets", tickets("../elsewhere")).await.0, 400);

    // So many at once, and then a few.
    let mut passed = 0;
    for _ in 0..100 {
        passed += (post(&ours, "/v1/push/pass", pass(&given["token"], "announce")).await.0 == 204) as u32;
    }
    assert!((55..80).contains(&passed), "{passed}");
    let other = post(&ours, "/v1/push/tickets", tickets("cc")).await.1;
    assert_eq!(post(&ours, "/v1/push/pass", pass(&other["token"], "announce")).await.0, 204, "others still can");

    // Only a server that's told to does it.
    let alone = apns_server(&apns, "", "").await;
    assert_eq!(post(&alone, "/v1/push/tickets", tickets("aa")).await.0, 404);
    assert_eq!(post(&alone, "/v1/push/pass", pass(&given["token"], "fetch")).await.0, 404);
}

/// Nobody keeps the others waiting by asking without end.
#[tokio::test(flavor = "multi_thread")]
async fn so_much_is_passed_on_for_one_address() {
    let (apns, _pushes) = fake_apns().await;
    let ours = apns_server(&apns, "pass_on = true", "").await;
    let passing = ours.state.passing.as_deref().unwrap();
    let post = async |from: &str, path: &str, body: Value| {
        let request = reqwest::Client::new().post(format!("{}{path}", ours.url)).header("x-forwarded-for", from);
        request.json(&body).send().await.unwrap().status().as_u16()
    };
    let (busy, other) = ("203.0.113.5", "203.0.113.6");
    let pass = json!({ "ticket": "made up", "wake": "fetch" });
    assert_eq!(post(busy, "/v1/push/pass", pass.clone()).await, 410);
    let mut refused = false;
    for _ in 0..50 {
        // A little of it comes back all the time.
        while passing.from.take(busy) {}
        refused |= post(busy, "/v1/push/pass", pass.clone()).await == 503;
    }
    assert!(refused);
    assert_eq!(post(other, "/v1/push/pass", pass).await, 410);

    let tickets = json!({ "service": "apns", "token": "aa", "apart": "theirs" });
    assert_eq!(post(busy, "/v1/push/tickets", tickets.clone()).await, 200);
    while passing.given.allow(busy.parse().unwrap()) {}
    assert_eq!(post(busy, "/v1/push/tickets", tickets.clone()).await, 429);
    assert_eq!(post(other, "/v1/push/tickets", tickets).await, 200);
}
