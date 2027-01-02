//! What the server puts up with: people who vanish halfway, strangers,
//! devices that were removed, being killed, and a disk that's full.

mod common;

use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{Json, Router, extract::Path, routing::post};
use common::{TestServer, server, texts};
use ed25519_dalek::{Signer as _, SigningKey};
use openmls::prelude::{
    tls_codec::{Deserialize as _, Serialize as _},
    *,
};
use openmls_basic_credential::SignatureKeyPair;
use openmls_rust_crypto::OpenMlsRustCrypto;
use reqwest::StatusCode;
use rusqlite::params;
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tether_core::Client;
use tether_proto::{self as proto, cert::DeviceCertificate};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};

/// An account's device that says to the server whatever a test wants.
struct Raw {
    url: String,
    http: reqwest::Client,
    token: String,
    user_id: String,
    device_id: String,
    identity: SigningKey,
    key: SigningKey,
}

fn key() -> SigningKey {
    SigningKey::generate(&mut rand::rngs::OsRng)
}

fn b64(bytes: &[u8]) -> String {
    proto::b64::encode(bytes)
}

/// A new device's id and key, what it says about itself, and its certificate.
fn new_device(identity: &SigningKey, user_id: &str) -> (String, SigningKey, Value, String) {
    let (device_id, key) = (uuid::Uuid::new_v4().to_string(), key());
    let signature_key = key.verifying_key().to_bytes().to_vec();
    let device = json!({ "name": "raw", "platform": "cli", "signature_key": b64(&signature_key) });
    let certificate =
        DeviceCertificate { user_id: user_id.to_owned(), device_id: device_id.clone(), signature_key, issued_at: 0 };
    (device_id, key, device, b64(&certificate.sign(identity)))
}

impl Raw {
    async fn register(server: &TestServer, username: &str) -> Self {
        let (identity, http) = (key(), reqwest::Client::new());
        let user_id = uuid::Uuid::new_v4().to_string();
        let (device_id, key, device, certificate) = new_device(&identity, &user_id);
        let body = json!({
            "username": username, "identity_key": b64(identity.verifying_key().as_bytes()), "device": device,
            "device_id": device_id, "user_id": user_id, "certificate": certificate,
        });
        let answer = http.post(format!("{}/v1/register", server.url)).json(&body).send().await.unwrap();
        let answer: Value = answer.json().await.unwrap();
        let token = answer["session_token"].as_str().unwrap_or_else(|| panic!("{answer}")).to_owned();
        Self { url: server.url.clone(), http, token, user_id, device_id, identity, key }
    }

    /// Another device of the same account.
    async fn link(&self) -> Self {
        let link: Value = self.post("/v1/link", &json!({ "ephemeral_key": b64(&[7; 32]) })).await.json().await.unwrap();
        let link = link["link_id"].as_str().unwrap().to_owned();
        assert!(
            self.post(&format!("/v1/link/{link}/approve"), &json!({ "sealed": b64(b"x") })).await.status().is_success()
        );
        self.complete(&link).await.expect("linked")
    }

    /// The new device's part in a link that was approved.
    async fn complete(&self, link: &str) -> Result<Self, StatusCode> {
        let (device_id, key, device, certificate) = new_device(&self.identity, &self.user_id);
        let body =
            json!({ "user_id": self.user_id, "device_id": device_id, "device": device, "certificate": certificate });
        let answer = self.post(&format!("/v1/link/{link}/complete"), &body).await;
        if !answer.status().is_success() {
            return Err(answer.status());
        }
        let token = answer.json::<Value>().await.unwrap()["session_token"].as_str().unwrap().to_owned();
        let (url, http, user_id) = (self.url.clone(), self.http.clone(), self.user_id.clone());
        Ok(Self { url, http, token, user_id, device_id, identity: self.identity.clone(), key })
    }

    async fn post(&self, path: &str, body: &impl Serialize) -> reqwest::Response {
        self.http.post(format!("{}{path}", self.url)).bearer_auth(&self.token).json(body).send().await.unwrap()
    }

    async fn get(&self, path: &str) -> reqwest::Response {
        self.http.get(format!("{}{path}", self.url)).bearer_auth(&self.token).send().await.unwrap()
    }

    async fn log_in(&self) -> reqwest::Response {
        let asked = json!({ "device_id": self.device_id });
        let challenge: proto::ChallengeResponse = self.post("/v1/auth/challenge", &asked).await.json().await.unwrap();
        self.answer(&self.device_id, &challenge.challenge).await
    }

    async fn answer(&self, device_id: &str, challenge: &[u8]) -> reqwest::Response {
        let signature = self.key.sign(&proto::login_message(challenge)).to_bytes();
        let body = json!({ "device_id": device_id, "challenge": b64(challenge), "signature": b64(&signature) });
        self.post("/v1/auth/login", &body).await
    }

    fn signer(&self) -> SignatureKeyPair {
        let public = self.key.verifying_key().to_bytes().to_vec();
        SignatureKeyPair::from_raw(SignatureScheme::ED25519, self.key.to_bytes().to_vec(), public)
    }

    fn credential(&self) -> CredentialWithKey {
        let identity = proto::credential_identity(&self.user_id, &self.device_id);
        CredentialWithKey {
            credential: BasicCredential::new(identity.into_bytes()).into(),
            signature_key: self.key.verifying_key().to_bytes().to_vec().into(),
        }
    }

    /// Start a conversation with only this device in it.
    async fn start_group(&self, provider: &OpenMlsRustCrypto) -> (MlsGroup, String) {
        let config = MlsGroupCreateConfig::builder()
            .ciphersuite(SUITE)
            .use_ratchet_tree_extension(true)
            .wire_format_policy(PURE_PLAINTEXT_WIRE_FORMAT_POLICY)
            .build();
        let id: [u8; 16] = rand::random();
        let group =
            MlsGroup::new_with_group_id(provider, &self.signer(), &config, GroupId::from_slice(&id), self.credential())
                .unwrap();
        let info = group.export_group_info(provider.crypto(), &self.signer(), true).unwrap();
        let body = json!({ "group_info": b64(&info.tls_serialize_detached().unwrap()) });
        let answer = self.post("/v1/groups", &body).await;
        assert!(answer.status().is_success(), "{}", answer.text().await.unwrap());
        (group, hex::encode(id))
    }
}

const SUITE: Ciphersuite = Ciphersuite::MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519;

/// Alice and Bob, who know each other.
async fn friends(server: &TestServer) -> (Client, Client, String) {
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "laptop").await;
    let chat = bob.start_dm("alice").await.unwrap();
    alice.sync().await.unwrap();
    alice.accept_request(&chat).unwrap();
    for client in [&alice, &bob, &alice] {
        client.sync().await.unwrap();
    }
    (alice, bob, chat)
}

/// A session of `client`'s device, to ask things its app wouldn't.
fn session(server: &TestServer, client: &Client) -> String {
    let token = uuid::Uuid::new_v4().to_string();
    server
        .database()
        .execute(
            "INSERT INTO sessions (token_hash, device_id, created_at) VALUES (?1, ?2, 1)",
            params![Sha256::digest(token.as_bytes()).to_vec(), client.account().device_id],
        )
        .unwrap();
    token
}

/// What the newest message looks like to the server.
fn newest_message(server: &TestServer) -> Vec<u8> {
    let newest = "SELECT payload FROM inbox WHERE kind = 'message' ORDER BY seq DESC LIMIT 1";
    server.database().query_row(newest, [], |row| row.get(0)).unwrap()
}

fn count(server: &TestServer, what: &str) -> i64 {
    server.database().query_row(&format!("SELECT COUNT(*) FROM {what}"), [], |row| row.get(0)).unwrap()
}

/// Keep the server's database busy for a while.
fn keep_busy(server: &TestServer, time: Duration) -> std::thread::JoinHandle<()> {
    let (database, (started, wait)) = (server.state.db.clone(), std::sync::mpsc::channel());
    let busy = std::thread::spawn(move || {
        let work = database.with(|_| {
            started.send(()).unwrap();
            std::thread::sleep(time);
            Ok(())
        });
        work.unwrap();
    });
    wait.recv().unwrap();
    busy
}

/// The same server started once more, after it was killed.
async fn started_again(server: &TestServer) -> tether_server::api::AppState {
    let config = tether_server::config::Config::load(&server.dir.path().join("tether.toml")).unwrap();
    let state = tether_server::state(config).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    tokio::spawn(tether_server::serve(state.clone(), listener));
    state
}

async fn until(what: &str, done: impl Fn() -> bool) {
    let wait = async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    timeout(Duration::from_secs(5), wait).await.unwrap_or_else(|_| panic!("not in time: {what}"));
}

/// A phone that loses its connection right after sending: what it sent is
/// kept, so whoever it's for hears of it too.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_is_told_also_when_its_sender_vanishes() {
    let server = server("").await;
    let (alice, bob, chat) = friends(&server).await;
    bob.send_text(&chat, "first").await.unwrap();
    let (message, token) = (newest_message(&server), session(&server, &bob));
    let before = count(&server, "inbox");
    let mut told = server.state.notifier.subscribe(&alice.account().device_id).seq;

    let body = json!({ "message": b64(&message) }).to_string();
    let head = format!(
        "POST /v1/groups/{chat}/messages HTTP/1.1\r\nHost: t\r\nAuthorization: Bearer {token}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    let mut socket = TcpStream::connect(server.url.trim_start_matches("http://")).await.unwrap();
    socket.write_all(head.as_bytes()).await.unwrap();
    // It's known who asks by the time the database gets busy.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let busy = keep_busy(&server, Duration::from_millis(500));
    socket.write_all(body.as_bytes()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    drop(socket);
    busy.join().unwrap();

    until("the message is kept", || count(&server, "inbox") > before).await;
    timeout(Duration::from_secs(3), told.changed()).await.expect("Alice's device is told").unwrap();
}

/// The same message twice at once (the first try seemed lost) is one.
#[tokio::test(flavor = "multi_thread")]
async fn sending_again_while_the_first_is_underway_sends_once() {
    let server = server("").await;
    let (_alice, bob, chat) = friends(&server).await;
    bob.send_text(&chat, "first").await.unwrap();
    let (message, token) = (newest_message(&server), session(&server, &bob));
    let before = count(&server, "inbox");
    let send = || {
        reqwest::Client::new()
            .post(format!("{}/v1/groups/{chat}/messages", server.url))
            .bearer_auth(&token)
            .json(&json!({ "message": b64(&message), "once": "the same" }))
            .send()
    };
    let busy = keep_busy(&server, Duration::from_millis(300));
    let answers = tokio::join!(send(), send(), send());
    busy.join().unwrap();
    let mut times = Vec::new();
    for answer in [answers.0, answers.1, answers.2] {
        times.push(answer.unwrap().json::<proto::MessageAccepted>().await.unwrap().server_time);
    }
    assert!(times.iter().all(|time| *time == times[0]), "{times:?}");
    assert_eq!(count(&server, "inbox"), before + 1);
}

/// MLS lets someone outside put themselves into a group with a commit of
/// their own. The people in it add others; nobody adds themselves.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_puts_themselves_into_a_conversation() {
    let server = server("").await;
    let (alice, mallory) = (Raw::register(&server, "alice").await, Raw::register(&server, "mallory").await);
    let (hers, theirs) = (OpenMlsRustCrypto::default(), OpenMlsRustCrypto::default());
    let (group, id) = alice.start_group(&hers).await;
    let info = group.export_group_info(hers.crypto(), &alice.signer(), true).unwrap().tls_serialize_detached().unwrap();
    let MlsMessageBodyIn::GroupInfo(info) = MlsMessageIn::tls_deserialize_exact(info).unwrap().extract() else {
        panic!("a group info")
    };
    let (_, commit) = MlsGroup::external_commit_builder()
        .with_config(MlsGroupJoinConfig::builder().wire_format_policy(PURE_PLAINTEXT_WIRE_FORMAT_POLICY).build())
        .build_group(&theirs, info, mallory.credential())
        .unwrap()
        .load_psks(theirs.storage())
        .unwrap()
        .build(theirs.rand(), theirs.crypto(), &mallory.signer(), |_| true)
        .unwrap()
        .finalize(&theirs)
        .unwrap();
    let commit = commit.into_commit().tls_serialize_detached().unwrap();
    // Any Welcome will do for the server.
    let (mut own, _) = mallory.start_group(&theirs).await;
    let friend = key();
    let friend_keys = SignatureKeyPair::from_raw(
        SignatureScheme::ED25519,
        friend.to_bytes().to_vec(),
        friend.verifying_key().to_bytes().to_vec(),
    );
    let credential = CredentialWithKey {
        credential: BasicCredential::new(b"any:one".to_vec()).into(),
        signature_key: friend.verifying_key().to_bytes().to_vec().into(),
    };
    let package = KeyPackage::builder().build(SUITE, &theirs, &friend_keys, credential).unwrap();
    let (_, welcome, _) = own.add_members(&theirs, &mallory.signer(), &[package.key_package().clone()]).unwrap();
    let welcome = welcome.tls_serialize_detached().unwrap();

    let body = json!({ "commit": b64(&commit), "welcome": b64(&welcome) });
    let answer = mallory.post(&format!("/v1/groups/{id}/commit"), &body).await;
    assert_eq!(answer.status(), StatusCode::FORBIDDEN);
    assert_eq!(mallory.get(&format!("/v1/groups/{id}")).await.status(), StatusCode::FORBIDDEN);
    let status: proto::GroupStatus = alice.get(&format!("/v1/groups/{id}")).await.json().await.unwrap();
    assert_eq!((status.epoch, status.members), (0, Some(vec![alice.user_id.clone()])));
}

/// An upload that fails leaves nothing behind: no file, and nothing that
/// counts toward the account's space.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_upload_leaves_nothing_behind() {
    let server = server("").await;
    let alice = Raw::register(&server, "alice").await;
    let used =
        || -> i64 { server.database().query_row("SELECT SUM(storage_used) FROM users", [], |row| row.get(0)).unwrap() };
    let upload = |size: usize| {
        alice.http.post(format!("{}/v1/blobs", server.url)).bearer_auth(&alice.token).body(vec![1u8; size]).send()
    };

    // Nothing can be written, as with a full disk.
    let folder = server.data_dir().join("blobs");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::write(&folder, "in the way").unwrap();
    assert!(upload(5000).await.unwrap().status().is_server_error());
    assert_eq!((count(&server, "blobs"), used()), (0, 0));
    std::fs::remove_file(&folder).unwrap();

    // The connection breaks halfway.
    let head = format!(
        "POST /v1/blobs HTTP/1.1\r\nHost: t\r\nAuthorization: Bearer {}\r\nContent-Length: 400000\r\n\r\n",
        alice.token
    );
    let mut socket = TcpStream::connect(server.url.trim_start_matches("http://")).await.unwrap();
    socket.write_all(head.as_bytes()).await.unwrap();
    socket.write_all(&[1; 200_000]).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    drop(socket);
    let files = || std::fs::read_dir(&folder).map_or(0, |files| files.count());
    tokio::time::sleep(Duration::from_millis(300)).await;
    until("the half is gone", || files() == 0).await;
    assert_eq!((count(&server, "blobs"), used()), (0, 0));

    // One that works still does, and too big a one is refused.
    let answer = upload(5000).await.unwrap();
    let blob: proto::BlobUploaded = answer.json().await.unwrap();
    assert_eq!(alice.get(&format!("/v1/blobs/{}", blob.blob_id)).await.bytes().await.unwrap(), vec![1u8; 5000]);
    assert_eq!((count(&server, "blobs"), used(), files()), (1, 5000, 1));
    let head = format!(
        "POST /v1/blobs HTTP/1.1\r\nHost: t\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\n\r\n",
        alice.token,
        proto::MAX_BLOB_SIZE + 1
    );
    let mut socket = TcpStream::connect(server.url.trim_start_matches("http://")).await.unwrap();
    socket.write_all(head.as_bytes()).await.unwrap();
    let mut answer = [0; 64];
    timeout(Duration::from_secs(5), socket.read_exact(&mut answer)).await.expect("an answer").unwrap();
    assert!(answer.starts_with(b"HTTP/1.1 413"), "{}", String::from_utf8_lossy(&answer));
    assert_eq!((count(&server, "blobs"), used(), files()), (1, 5000, 1));
}

/// What a killed server left on the disk goes when it's started again.
#[tokio::test(flavor = "multi_thread")]
async fn files_and_conversations_nobody_has_are_cleaned_up() {
    let server = server("").await;
    let (alice, bob, _) = friends(&server).await;
    let raw = Raw::register(&server, "carol").await;
    let (_, lonely) = raw.start_group(&OpenMlsRustCrypto::default()).await;
    let upload = raw.http.post(format!("{}/v1/blobs", server.url)).bearer_auth(&raw.token).body("kept").send().await;
    let kept = upload.unwrap().json::<proto::BlobUploaded>().await.unwrap().blob_id;
    let folder = server.data_dir().join("blobs");
    // From before anything that's still kept.
    let old = std::time::SystemTime::now() - Duration::from_secs(40 * 86_400);
    std::fs::File::create(folder.join("half-of-a-file")).unwrap().set_modified(old).unwrap();
    std::fs::write(folder.join("being-uploaded"), "").unwrap();
    std::fs::File::options().write(true).open(folder.join(&kept)).unwrap().set_modified(old).unwrap();
    // More than what's there: what a killed upload once took of the space.
    server.database().execute("UPDATE users SET storage_used = storage_used + 1000000", []).unwrap();

    // Carol goes, which leaves nobody in her conversation.
    let dave = Raw::register(&server, "dave").await;
    let deleted = server.state.db.with(|connection| tether_server::admin::delete_account(connection, "carol"));
    assert!(deleted.unwrap().is_some());
    let upload = dave.http.post(format!("{}/v1/blobs", server.url)).bearer_auth(&dave.token).body("kept").send().await;
    let his = upload.unwrap().json::<proto::BlobUploaded>().await.unwrap().blob_id;
    std::fs::File::options().write(true).open(folder.join(&his)).unwrap().set_modified(old).unwrap();
    let groups = count(&server, "groups");
    let mls = |id: &str| -> i64 {
        let like = format!("%{}%", hex::decode(id).unwrap().iter().map(u8::to_string).collect::<Vec<_>>().join(","));
        let query = "SELECT COUNT(*) FROM openmls_group_data WHERE CAST(group_id AS TEXT) LIKE ?1";
        server.database().query_row(query, [like], |row| row.get(0)).unwrap()
    };
    assert!(mls(&lonely) > 0);

    let _state = started_again(&server).await;
    until("the half of a file is gone", || !folder.join("half-of-a-file").exists()).await;
    until("the empty conversation is gone", || count(&server, "groups") == groups - 1).await;
    assert_eq!(mls(&lonely), 0);
    assert!(folder.join("being-uploaded").exists() && folder.join(&his).exists());
    let used: i64 = server
        .database()
        .query_row("SELECT storage_used FROM users WHERE username = 'dave'", [], |row| row.get(0))
        .unwrap();
    assert_eq!(used, 4, "only what's there counts");
    // The others notice nothing.
    let chat = bob.conversations().unwrap()[0].id.clone();
    bob.send_text(&chat, "still here").await.unwrap();
    alice.sync().await.unwrap();
    assert_eq!(texts(&alice, &chat), ["bob: still here"]);
}

/// Big messages come a few at a time: on a slow connection, a device that
/// had to get 200 of them in one go would never get anywhere.
#[tokio::test(flavor = "multi_thread")]
async fn an_inbox_page_is_never_too_big_to_get() {
    let server = server("").await;
    let alice = Raw::register(&server, "alice").await;
    for _ in 0..12 {
        server
            .database()
            .execute(
                "INSERT INTO inbox (device_id, kind, group_id, sender_user_id, sender_device_id, payload, server_time)
                 VALUES (?1, 'message', 'g', 'u', 'd', ?2, 0)",
                params![alice.device_id, vec![1u8; 400_000]],
            )
            .unwrap();
    }
    let (mut after, mut got) = (0, 0);
    loop {
        let page: proto::InboxPage = alice.get(&format!("/v1/inbox?after={after}")).await.json().await.unwrap();
        let size: usize = page.items.iter().map(|item| item.payload.len()).sum();
        assert!(size <= 1_500_000, "{size} bytes at once");
        got += page.items.len();
        after = page.items.last().expect("something").seq;
        if !page.more {
            break;
        }
    }
    assert_eq!(got, 12);
}

/// Anyone may ask for something to log in with. That mustn't fill the disk.
#[tokio::test(flavor = "multi_thread")]
async fn strangers_asking_to_log_in_leave_nothing() {
    let server = server("").await;
    let (alice, bob) = (Raw::register(&server, "alice").await, Raw::register(&server, "bob").await);
    let mallory = reqwest::Client::new();
    let ask = |device: String| {
        mallory.post(format!("{}/v1/auth/challenge", server.url)).json(&json!({ "device_id": device })).send()
    };
    ask("x".repeat(1_000_000)).await.unwrap();
    for _ in 0..50 {
        ask(uuid::Uuid::new_v4().to_string()).await.unwrap();
    }
    assert_eq!(count(&server, "challenges"), 0);

    // What's given out works once, for that device, as it was given.
    let challenge = async |device: &Raw| -> Vec<u8> {
        let answer = ask(device.device_id.clone()).await.unwrap();
        answer.json::<proto::ChallengeResponse>().await.unwrap().challenge
    };
    let first = challenge(&alice).await;
    assert_eq!(bob.answer(&bob.device_id, &first).await.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(bob.answer(&alice.device_id, &first).await.status(), StatusCode::UNAUTHORIZED);
    let mut changed = first.clone();
    for at in 0..first.len() {
        changed[at] ^= 1;
        assert_eq!(alice.answer(&alice.device_id, &changed).await.status(), StatusCode::UNAUTHORIZED, "byte {at}");
        changed[at] ^= 1;
    }
    assert!(alice.answer(&alice.device_id, &first).await.status().is_success());
    assert_eq!(alice.answer(&alice.device_id, &first).await.status(), StatusCode::UNAUTHORIZED, "only once");

    // An account's device can't fill it either.
    for _ in 0..30 {
        assert!(alice.log_in().await.status().is_success());
    }
    assert!(count(&server, "sessions") <= 15, "{} sessions", count(&server, "sessions"));
}

/// A device that was removed keeps the account's key: a link it approved
/// before mustn't bring it back.
#[tokio::test(flavor = "multi_thread")]
async fn a_removed_device_doesnt_come_back_through_a_link() {
    let server = server("").await;
    let alice = Raw::register(&server, "alice").await;
    let lost = alice.link().await;
    let link: Value = lost.post("/v1/link", &json!({ "ephemeral_key": b64(&[7; 32]) })).await.json().await.unwrap();
    let link = link["link_id"].as_str().unwrap().to_owned();
    let approved = lost.post(&format!("/v1/link/{link}/approve"), &json!({ "sealed": b64(b"x") })).await;
    assert!(approved.status().is_success());
    let path = format!("{}/v1/devices/{}", server.url, lost.device_id);
    assert!(alice.http.delete(path).bearer_auth(&alice.token).send().await.unwrap().status().is_success());
    assert!(lost.complete(&link).await.is_err());
    assert_eq!(count(&server, "devices WHERE removed = 0"), 1);
}

/// A phone's token goes into the address of Apple's that it's woken at, so
/// it's looked at. A ticket for another server isn't, as it's only sent there.
#[tokio::test(flavor = "multi_thread")]
async fn a_token_cant_be_passed_off_as_a_ticket() {
    let server = server("").await;
    let alice = Raw::register(&server, "alice").await;
    for tickets in [false, true] {
        let body = json!({ "service": "apns", "token": "../elsewhere", "tickets": tickets });
        assert_eq!(alice.post("/v1/push", &body).await.status(), StatusCode::BAD_REQUEST);
    }
}

/// Six digits are quickly gone through.
#[tokio::test(flavor = "multi_thread")]
async fn link_codes_cant_be_tried_one_after_the_other() {
    let server = server("").await;
    let mallory = Raw::register(&server, "mallory").await;
    let mut refused = 0;
    for code in 0..100 {
        let answer = mallory.post(&format!("/v1/link/{code:06}/approve"), &json!({ "sealed": b64(b"x") })).await;
        refused += u32::from(answer.status() == StatusCode::TOO_MANY_REQUESTS);
        let answer = mallory.get(&format!("/v1/link/{code:06}")).await;
        refused += u32::from(answer.status() == StatusCode::TOO_MANY_REQUESTS);
    }
    assert!(refused >= 100, "{refused}");
}

/// With the disk full, what's there can still be fetched.
#[tokio::test(flavor = "multi_thread")]
async fn messages_can_be_fetched_when_nothing_can_be_written() {
    let server = server("").await;
    let (alice, bob, chat) = friends(&server).await;
    bob.send_text(&chat, "before").await.unwrap();
    let token = session(&server, &alice);
    server.database().execute("UPDATE devices SET last_seen = 1", []).unwrap();
    server.state.db.with(|connection| connection.execute_batch("PRAGMA query_only = ON").map_err(Into::into)).unwrap();
    let ask = |path: &str| reqwest::Client::new().get(format!("{}{path}", server.url)).bearer_auth(&token).send();
    let answer = ask("/v1/inbox").await.unwrap();
    assert_eq!(answer.status(), StatusCode::OK);
    assert!(!answer.json::<proto::InboxPage>().await.unwrap().items.is_empty());
    assert_eq!(ask("/v1/devices").await.unwrap().status(), StatusCode::OK);
}

/// Whoever deletes their account is out on all of its devices, and so is
/// whoever gets banned.
#[tokio::test(flavor = "multi_thread")]
async fn connections_end_with_the_account() {
    let server = server("").await;
    let (alice, bob) = (Raw::register(&server, "alice").await, Raw::register(&server, "bob").await);
    let other = alice.link().await;
    let mut connection = server.state.notifier.subscribe(&other.device_id).seq;
    assert!(alice.post("/v1/account/delete", &json!({ "username": "alice" })).await.status().is_success());
    let ended = timeout(Duration::from_secs(1), connection.changed()).await;
    assert!(matches!(ended, Ok(Err(_))), "her other device is let go: {ended:?}");
    assert!(bob.get("/v1/devices").await.status().is_success());
}

/// One phone is one device: signing in there again (after reinstalling, or
/// with another account) mustn't make it buzz twice, or for the old one.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_gets_pushes_for_one_device_only() {
    let server = server("").await;
    let (before, now) = (Raw::register(&server, "alice").await, Raw::register(&server, "bob").await);
    let register = json!({ "service": "apns", "token": "aabb", "voip_token": "ccdd" });
    assert!(before.post("/v1/push", &register).await.status().is_success());
    assert!(now.post("/v1/push", &register).await.status().is_success());
    let tokens = |device: &Raw| -> (Option<String>, Option<String>) {
        let query = "SELECT push_token, voip_token FROM devices WHERE device_id = ?1";
        server.database().query_row(query, [&device.device_id], |row| Ok((row.get(0)?, row.get(1)?))).unwrap()
    };
    assert_eq!(tokens(&now), (Some("aabb".into()), Some("ccdd".into())));
    assert_eq!(tokens(&before), (None, None));
    // No token is that long.
    let long = json!({ "service": "fcm", "token": "a".repeat(100_000) });
    assert_eq!(now.post("/v1/push", &long).await.status(), StatusCode::BAD_REQUEST);
}

/// Other people's devices have names like "Anna's work laptop". They're for
/// Anna to see.
#[tokio::test(flavor = "multi_thread")]
async fn device_names_are_only_for_their_owner() {
    let server = server("").await;
    let (alice, bob) = (Raw::register(&server, "alice").await, Raw::register(&server, "bob").await);
    let info: proto::UserInfo = bob.get(&format!("/v1/users/{}", alice.user_id)).await.json().await.unwrap();
    assert_eq!(info.devices[0].name, "");
    let info: proto::UserInfo = bob.get("/v1/users/by-name/alice").await.json().await.unwrap();
    assert_eq!(info.devices[0].name, "");
    let info: proto::UserInfo = alice.get(&format!("/v1/users/{}", alice.user_id)).await.json().await.unwrap();
    assert_eq!(info.devices[0].name, "raw");
}

/// Nobody gets to keep the server busy, or fill its disk, by themselves.
#[tokio::test(flavor = "multi_thread")]
async fn a_flood_is_slowed_down() {
    let server = server("").await;
    let (_alice, bob, chat) = friends(&server).await;
    bob.send_text(&chat, "first").await.unwrap();
    let (message, token) = (newest_message(&server), session(&server, &bob));
    let http = reqwest::Client::new();
    let send = || {
        http.post(format!("{}/v1/groups/{chat}/messages", server.url))
            .bearer_auth(&token)
            .json(&json!({ "message": b64(&message) }))
            .send()
    };
    let (mut taken, mut later) = (0, 0);
    for _ in 0..70 {
        let answers = futures_util::future::join_all((0..50).map(|_| send())).await;
        for answer in answers {
            match answer.unwrap().status() {
                StatusCode::OK => taken += 1,
                // Older apps take this for "try again later", not for "no".
                StatusCode::SERVICE_UNAVAILABLE => later += 1,
                status => panic!("{status}"),
            }
        }
    }
    assert!(taken >= 1000, "a lot at once is fine: {taken}");
    assert!(later >= 100, "{taken} taken, {later} put off");
    // Everyone else goes on as before.
    let carol = server.register("carol", "laptop").await;
    carol.start_dm("bob").await.unwrap();
}

#[derive(Clone, Default)]
struct Calls {
    asked: Arc<Mutex<Vec<(String, Value)>>>,
}

/// A call server that says every room made is in use, and writes down what
/// it's asked.
async fn call_server() -> (Calls, String) {
    let calls = Calls::default();
    let writing = calls.clone();
    let answer = move |Path(method): Path<String>, Json(body): Json<Value>| async move {
        let mut asked = writing.asked.lock().unwrap();
        asked.push((method.clone(), body));
        // Asked for once more for everyone who joins.
        let rooms: BTreeSet<&str> = asked
            .iter()
            .filter(|(method, _)| method == "CreateRoom")
            .map(|(_, room)| room["name"].as_str().unwrap())
            .collect();
        let rooms: Vec<Value> = rooms.iter().map(|name| json!({ "name": name, "num_participants": 2 })).collect();
        Json(if method == "ListRooms" { json!({ "rooms": rooms }) } else { json!({}) })
    };
    let router = Router::new().route("/twirp/livekit.RoomService/{method}", post(answer));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });
    let settings = format!(
        "[livekit]\nws_url = \"wss://calls.example\"\napi_url = \"{url}\"\napi_key = \"key\"\napi_secret = \"{}\"\n\
         back_seconds = 2",
        "s".repeat(32)
    );
    (calls, settings)
}

impl Calls {
    fn put_out(&self) -> Vec<(String, String)> {
        let asked = self.asked.lock().unwrap();
        let out = asked.iter().filter(|(method, _)| method == "RemoveParticipant");
        out.map(|(_, body)| (body["room"].as_str().unwrap().to_owned(), body["identity"].as_str().unwrap().to_owned()))
            .collect()
    }
}

/// Whoever is taken out of a group is out of its call too.
#[tokio::test(flavor = "multi_thread")]
async fn removed_people_leave_the_call() {
    let (calls, settings) = call_server().await;
    let server = server(&settings).await;
    let (alice, bob, _) = friends(&server).await;
    let carol = server.register("carol", "laptop").await;
    let dm = carol.start_dm("alice").await.unwrap();
    alice.sync().await.unwrap();
    alice.accept_request(&dm).unwrap();
    let group = alice.create_group("Us", &["bob".into(), "carol".into()]).await.unwrap();
    common::sync_all(&[&alice, &bob, &carol]).await;
    let call = alice.start_call(&group, false).await.unwrap();
    common::sync_all(&[&bob, &carol]).await;
    let join = bob.join_call(&group, &call.call_id).await.unwrap();
    let claims = join.token.split('.').nth(1).unwrap();
    let claims: Value = serde_json::from_slice(&proto::b64::decode(claims).unwrap()).unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let lasts = claims["exp"].as_u64().unwrap() - now;
    assert!((60..=900).contains(&lasts), "good for {lasts} seconds, for joining now");

    // Someone who's put back in right away stays in it.
    alice.remove_member(&group, &bob.account().user_id).await.unwrap();
    alice.add_members(&group, &["bob".into()]).await.unwrap();
    tokio::time::sleep(Duration::from_millis(2_500)).await;
    assert!(calls.put_out().is_empty());

    alice.remove_member(&group, &bob.account().user_id).await.unwrap();
    until("Bob is put out", || !calls.put_out().is_empty()).await;
    assert_eq!(calls.put_out(), [(join.room.clone(), join.identity)]);

    // The same for a device that's signed out.
    let second = server.link(&carol, "phone").await;
    common::sync_all(&[&carol, &second, &alice, &carol, &second]).await;
    let join = second.join_call(&group, &call.call_id).await.unwrap();
    carol.remove_device(&second.account().device_id).await.unwrap();
    until("the phone is put out", || calls.put_out().len() > 1).await;
    assert_eq!(calls.put_out()[1..], [(join.room, join.identity)]);
}

/// An account can't have devices without end.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_has_only_so_many_devices() {
    let server = server("").await;
    let alice = Raw::register(&server, "alice").await;
    for n in 0..48 {
        server
            .database()
            .execute(
                "INSERT INTO devices (device_id, user_id, name, platform, signature_key, certificate, created_at, last_seen)
                 VALUES (?1, ?2, 'x', 'x', ?1, x'', 0, 0)",
                params![format!("device {n}"), alice.user_id],
            )
            .unwrap();
    }
    let last = alice.link().await;
    let link: Value = last.post("/v1/link", &json!({ "ephemeral_key": b64(&[7; 32]) })).await.json().await.unwrap();
    let link = link["link_id"].as_str().unwrap().to_owned();
    assert!(
        last.post(&format!("/v1/link/{link}/approve"), &json!({ "sealed": b64(b"x") })).await.status().is_success()
    );
    assert_eq!(last.complete(&link).await.err(), Some(StatusCode::CONFLICT));
    assert_eq!(count(&server, "devices"), 50);
}

/// What the server accepted is on the disk by then. If a power cut took back
/// a group's last change, the devices in it would be ahead of the server, and
/// nobody could write there ever again.
#[tokio::test(flavor = "multi_thread")]
async fn whats_accepted_survives_a_power_cut() {
    let server = server("").await;
    let pragma = |name: &str| -> String {
        let value: rusqlite::types::Value = server
            .state
            .db
            .with(|connection| Ok(connection.query_row(&format!("PRAGMA {name}"), [], |row| row.get(0))?))
            .unwrap();
        format!("{value:?}")
    };
    assert_eq!(pragma("journal_mode"), "Text(\"wal\")");
    assert_eq!(pragma("synchronous"), "Integer(2)");
}

/// A server that's stopped (for a new version, say) finishes what it's doing.
#[tokio::test(flavor = "multi_thread")]
async fn a_server_thats_stopped_finishes_whats_underway() {
    let server = server("").await;
    let alice = Raw::register(&server, "alice").await;
    let config = tether_server::config::Config::load(&server.dir.path().join("tether.toml")).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let state = tether_server::state(config).unwrap();
    let serving = tokio::spawn(tether_server::serve_until(state, listener, async {
        let _ = stopped.await;
    }));

    let mut socket = TcpStream::connect(address).await.unwrap();
    let head = format!(
        "POST /v1/blobs HTTP/1.1\r\nHost: t\r\nAuthorization: Bearer {}\r\nContent-Length: 10\r\n\r\nhalf ",
        alice.token
    );
    socket.write_all(head.as_bytes()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    stop.send(()).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(TcpStream::connect(address).await.is_err(), "it takes nothing new");
    socket.write_all(b"done.").await.unwrap();
    let mut answer = String::new();
    timeout(Duration::from_secs(5), socket.read_to_string(&mut answer)).await.expect("an answer").unwrap();
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    timeout(Duration::from_secs(5), serving).await.expect("it's done then").unwrap().unwrap();
}
