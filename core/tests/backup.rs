mod common;

use common::{BadConnection, TestServer, fake_livekit, server, sync_all, texts};
use tether_core::{Client, MessageBody};

/// A device that joined a conversation late (so MLS never gave it the
/// earlier messages) fills them in from the history another device of the
/// same account backed up; the server only ever holds ciphertext.
#[tokio::test(flavor = "multi_thread")]
async fn own_devices_fill_in_missing_history() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    alice.send_text(&dm, "the secret plan").await.unwrap();
    sync_all(&[&alice, &bob]).await;
    bob.accept_request(&dm).unwrap();
    bob.send_text(&dm, "sounds good").await.unwrap();
    sync_all(&[&alice, &bob]).await;

    let desk = server.link(&alice, "desk").await;
    sync_all(&[&alice, &bob, &desk]).await;
    desk.forget_messages(&dm).unwrap();
    assert!(texts(&desk, &dm).is_empty());

    alice.share_history_now(true).await.unwrap();
    // Nothing readable on the server.
    let blobs: Vec<_> = std::fs::read_dir(server.data_dir().join("blobs")).unwrap().collect();
    assert!(!blobs.is_empty());
    for file in blobs {
        let bytes = std::fs::read(file.unwrap().path()).unwrap();
        assert!(!bytes.windows(15).any(|window| window == b"the secret plan"));
    }
    desk.share_history_now(false).await.unwrap();
    assert_eq!(texts(&desk, &dm), ["alice: the secret plan", "bob: sounds good"]);

    // Another account's backup is its own: bob's doesn't reach alice's devices.
    bob.share_history_now(true).await.unwrap();
    desk.forget_messages(&dm).unwrap();
    desk.share_history_now(false).await.unwrap();
    assert!(texts(&desk, &dm).is_empty(), "nothing new since it last looked");

    // A device uploading takes in the backup first, so nothing is lost: the
    // desk (still missing the messages) uploads, the laptop forgets them too,
    // and the laptop gets them back from the desk's upload.
    alice.share_history_now(true).await.unwrap();
    desk.share_history_now(true).await.unwrap();
    assert_eq!(texts(&desk, &dm).len(), 2, "took in the laptop's before uploading");
    alice.forget_messages(&dm).unwrap();
    alice.share_history_now(false).await.unwrap();
    assert_eq!(texts(&alice, &dm), ["alice: the secret plan", "bob: sounds good"]);
}

/// A chat taken off the list stays off it, though another device still has
/// what was in it.
#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_chat_stays_deleted() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let desk = server.link(&alice, "desk").await;
    let group = alice.create_group("Trip", &["bob".into()]).await.unwrap();
    sync_all(&[&alice, &bob, &desk]).await;
    alice.send_text(&group, "who's driving?").await.unwrap();
    sync_all(&[&alice, &bob, &desk]).await;
    alice.leave(&group).await.unwrap();
    sync_all(&[&bob, &alice, &desk, &bob, &alice, &desk]).await;
    alice.forget(&group).unwrap();
    assert!(alice.conversations().unwrap().is_empty());

    desk.share_history_now(true).await.unwrap();
    alice.share_history_now(false).await.unwrap();
    assert!(alice.conversations().unwrap().is_empty(), "it came back: {:?}", texts(&alice, &group));
}

/// What was taken back here isn't brought back by another device's history
/// from before that, and the other device follows.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_history_undoes_nothing() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let desk = server.link(&alice, "desk").await;
    let dm = alice.start_dm("bob").await.unwrap();
    let message = alice.send_text(&dm, "pizza?").await.unwrap();
    sync_all(&[&alice, &bob, &desk]).await;
    let bob_id = bob.account().user_id.clone();
    let person = |client: &Client| client.person(&bob_id).unwrap();

    alice.block(&bob_id).await.unwrap();
    alice.set_verified(&bob_id, true).unwrap();
    // Not only in a few hours.
    alice.share_history_now(false).await.unwrap();
    desk.share_history_now(false).await.unwrap();
    assert!(person(&desk).blocked && person(&desk).verified);

    alice.unblock(&bob_id).await.unwrap();
    alice.set_verified(&bob_id, false).unwrap();
    desk.share_history_now(true).await.unwrap();
    alice.share_history_now(false).await.unwrap();
    assert!(!person(&alice).blocked && !person(&alice).verified, "undone by the older history");
    desk.share_history_now(false).await.unwrap();
    assert!(!person(&desk).blocked && !person(&desk).verified);

    // The desk packs up its history before it hears that the reaction is
    // gone.
    alice.react(&dm, &message.id, Some("🍕")).await.unwrap();
    desk.sync().await.unwrap();
    alice.react(&dm, &message.id, None).await.unwrap();
    desk.share_history_now(true).await.unwrap();
    alice.share_history_now(false).await.unwrap();
    desk.sync().await.unwrap();
    for client in [&alice, &desk] {
        assert!(client.message(&dm, &message.id).unwrap().unwrap().reactions.is_empty());
    }
    // And another one can still follow.
    alice.react(&dm, &message.id, Some("👍")).await.unwrap();
    desk.sync().await.unwrap();
    for client in [&alice, &desk] {
        assert_eq!(client.message(&dm, &message.id).unwrap().unwrap().reactions[0].emoji, "👍");
    }
}

/// Uploaded when there's something new in it, and compressed once all of the
/// account's devices have said that they read that.
#[tokio::test(flavor = "multi_thread")]
async fn backups_are_small_and_few() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let _bob = server.register("bob", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    for number in 0..40 {
        alice.send_text(&dm, &format!("message number {number}")).await.unwrap();
    }
    let desk = server.link(&alice, "desk").await;
    sync_all(&[&alice, &desk]).await;
    let newest = || {
        let blobs = std::fs::read_dir(server.data_dir().join("blobs")).unwrap().map(|file| file.unwrap());
        let newest = blobs.max_by_key(|file| file.metadata().unwrap().modified().unwrap()).unwrap();
        (newest.file_name(), newest.metadata().unwrap().len())
    };

    // Each has said by now that it reads compressed ones: some 15 kB if not.
    for client in [&desk, &alice, &desk] {
        client.share_history_now(false).await.unwrap();
    }
    alice.share_history_now(true).await.unwrap();
    desk.share_history_now(false).await.unwrap();
    let (backup, size) = newest();
    assert!(size < 5000, "{size}");
    // Nobody has anything to add.
    for client in [&alice, &desk] {
        client.backup_soon().unwrap();
        client.share_history_now(false).await.unwrap();
        assert_eq!(newest().0, backup);
    }
    alice.send_text(&dm, "one more").await.unwrap();
    alice.backup_soon().unwrap();
    alice.share_history_now(false).await.unwrap();
    assert_ne!(newest().0, backup);
    desk.forget_messages(&dm).unwrap();
    desk.share_history_now(false).await.unwrap();
    assert_eq!(texts(&desk, &dm).len(), 41);
}

/// What became of a call and what was read, though this device never heard.
#[tokio::test(flavor = "multi_thread")]
async fn it_tells_what_became_of_calls_and_what_was_read() {
    let livekit = fake_livekit().await;
    let server = server(&format!(
        "[livekit]\nws_url = \"wss://calls.example\"\napi_url = \"{livekit}\"\napi_key = \"key\"\napi_secret = \"{}\"\n",
        "s".repeat(32)
    ))
    .await;
    let alice = server.register("alice", "phone").await;
    let laptop = server.link(&alice, "laptop").await;
    let bob = server.register("bob", "phone").await;
    let dm = bob.start_dm("alice").await.unwrap();
    bob.send_text(&dm, "pick up").await.unwrap();
    let call = bob.start_call(&dm, false).await.unwrap();
    bob.send_text(&dm, "hello?").await.unwrap();
    sync_all(&[&alice, &laptop]).await;
    alice.accept_request(&dm).unwrap();
    sync_all(&[&alice, &laptop, &bob]).await;
    bob.send_text(&dm, "I'm waiting").await.unwrap();
    sync_all(&[&alice, &laptop]).await;
    let on = |client: &Client| {
        let calls = client.messages(&dm, None, 50).unwrap().into_iter().find_map(|message| match message.body {
            MessageBody::Call { ended, record, .. } => Some((ended, record)),
            _ => None,
        });
        (calls.unwrap(), client.conversation(&dm).unwrap().unread)
    };
    assert_eq!(on(&laptop).1, 1);

    alice.join_call(&dm, &call.call_id).await.unwrap();
    alice.end_call(&dm, &call.call_id, false).await.unwrap();
    alice.mark_read(&dm).unwrap();
    alice.send_read_receipt(&dm).await.unwrap();
    alice.finish_sending().await.unwrap();
    server.database().execute("DELETE FROM inbox WHERE device_id = ?1", [&laptop.account().device_id]).unwrap();
    laptop.sync().await.unwrap();
    assert!(!on(&laptop).0.0, "it goes on, as far as the laptop knows");
    alice.share_history_now(true).await.unwrap();
    laptop.share_history_now(false).await.unwrap();
    let ((ended, record), unread) = on(&laptop);
    assert!(ended && record.joined && record.answered_at.is_some() && record.ended_at.is_some(), "{record:?}");
    assert_eq!(unread, 0);
    // And nothing it knows better is undone by an older one.
    bob.send_text(&dm, "talk later").await.unwrap();
    laptop.sync().await.unwrap();
    alice.share_history_now(true).await.unwrap();
    laptop.share_history_now(false).await.unwrap();
    assert_eq!(on(&laptop).1, 1);
}

/// Which small backup there is, and how long it is.
fn small(server: &TestServer, username: &str) -> Option<(String, i64)> {
    let connection = server.database();
    let blob = "SELECT blob_id, size FROM blobs JOIN users ON blob_id = backup_since_blob_id WHERE username = ?1";
    connection.query_row(blob, [username], |row| Ok((row.get(0)?, row.get(1)?))).ok()
}

/// With a recovery key, there's a small backup beside the whole one, with
/// only what came since: for a new device, and for the account's others.
#[tokio::test(flavor = "multi_thread")]
async fn what_came_since_is_small() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    for number in 0..300 {
        alice.send_text(&dm, &format!("number {number}: {}", uuid::Uuid::new_v4())).await.unwrap();
    }
    let desk = server.link(&alice, "desk").await;
    sync_all(&[&alice, &bob, &desk]).await;
    bob.accept_request(&dm).unwrap();

    // Without a key, nobody could get at it once the last device is gone.
    bob.send_text(&dm, "still there?").await.unwrap();
    alice.sync().await.unwrap();
    assert!(!alice.anything_to_send().unwrap());
    alice.finish_sending().await.unwrap();
    assert_eq!(small(&server, "alice"), None);

    // As if all that was hours ago.
    for device in ["alice-laptop", "alice-desk"] {
        let hours_ago = "UPDATE messages SET received_at = received_at - 7200000";
        database(&server, device).execute(hours_ago, []).unwrap();
    }
    alice.set_up_recovery().await.unwrap();
    desk.share_history_now(false).await.unwrap();
    bob.send_text(&dm, "hello?").await.unwrap();
    sync_all(&[&alice, &desk]).await;
    for client in [&alice, &desk] {
        assert!(client.finish_sending().await.unwrap());
    }
    let (first, size) = small(&server, "alice").unwrap();
    assert!(size < 3000, "{size}");
    // The other one had nothing to add to it, nor has this one now.
    alice.finish_sending().await.unwrap();
    alice.share_history_now(false).await.unwrap();
    assert_eq!(small(&server, "alice").unwrap().0, first);

    // One that missed it gets it from there.
    desk.forget_messages(&dm).unwrap();
    alice.send_text(&dm, "here I am").await.unwrap();
    alice.finish_sending().await.unwrap();
    assert_ne!(small(&server, "alice").unwrap().0, first);
    desk.share_history_now(false).await.unwrap();
    assert_eq!(texts(&desk, &dm), ["bob: hello?", "alice: here I am"]);
    // And the one before it is gone.
    assert!(!server.data_dir().join("blobs").join(&first).exists());
    let kept: i64 = server
        .database()
        .query_row("SELECT COUNT(*) FROM blobs WHERE blob_id = ?1", [&first], |row| row.get(0))
        .unwrap();
    assert_eq!(kept, 0);
}

/// What a device keeps.
fn database(server: &TestServer, device: &str) -> rusqlite::Connection {
    let config = server.client_config(device);
    let connection = rusqlite::Connection::open(config.data_dir.join("tether.db")).unwrap();
    connection.execute_batch(&format!("PRAGMA key = \"x'{}'\";", hex::encode(config.db_key))).unwrap();
    connection
}

/// A server from before that keeps only the whole one.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_server_keeps_no_small_one() {
    let server = server("").await;
    let line = BadConnection::to(&server).await;
    line.set_older_server();
    let alice = server.register_over(&line, "alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    alice.set_up_recovery().await.unwrap();
    alice.send_text(&dm, "hi").await.unwrap();
    assert!(!alice.anything_to_send().unwrap());
    assert!(alice.finish_sending().await.unwrap());
    alice.share_history_now(false).await.unwrap();
    assert!(!line.take_asked().iter().any(|path| path.ends_with("/since")));
    bob.sync().await.unwrap();
    assert_eq!(texts(&bob, &dm), ["alice: hi"]);
}
