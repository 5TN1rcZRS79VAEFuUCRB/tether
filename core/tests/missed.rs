//! What was said while an account had no device to hear it (core/src/missed.rs).

mod common;

use common::{TestServer, server, sync_all, texts};
use rusqlite::params;
use tether_core::{Client, Event, MessageBody};

/// What a device keeps.
fn database(server: &TestServer, device: &str) -> rusqlite::Connection {
    let config = server.client_config(device);
    let connection = rusqlite::Connection::open(config.data_dir.join("tether.db")).unwrap();
    connection.execute_batch(&format!("PRAGMA key = \"x'{}'\";", hex::encode(config.db_key))).unwrap();
    connection
}

/// As an app might that wants more than it may have: it asks again, for all
/// there ever was.
fn ask_for_all(server: &TestServer, device: &str, conversation_id: &str) {
    let database = database(server, device);
    database.execute("DELETE FROM asked WHERE group_id = ?1", [conversation_id]).unwrap();
    database
        .execute("INSERT INTO todo (task, group_id, about, detail) VALUES ('missed', ?1, '', '0')", [conversation_id])
        .unwrap();
}

/// Until everybody has heard and done everything.
async fn settle(clients: &[&Client]) {
    for _ in 0..4 {
        sync_all(clients).await;
    }
}

async fn restore(server: &TestServer, username: &str, key: &str, device: &str) -> Client {
    let config = server.client_config(&format!("{username}-{device}"));
    Client::recover(config, username, key, device, "cli").await.unwrap()
}

/// Alice's phone is gone, and it takes a while until she's back on another.
/// What was written to her meanwhile comes after all, and nothing twice.
#[tokio::test(flavor = "multi_thread")]
async fn what_was_written_meanwhile_is_said_again() {
    let server = server("").await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let desk = server.link(&bob, "desk").await;
    let carol = server.register("carol", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    let mine = alice.send_text(&dm, "see you friday").await.unwrap();
    sync_all(&[&bob, &desk]).await;
    bob.accept_request(&dm).unwrap();
    let typo = bob.send_text(&dm, "firday?").await.unwrap();
    let wrong = bob.send_text(&dm, "who's this?").await.unwrap();
    let group = bob.create_group("Trio", &["alice".into(), "carol".into()]).await.unwrap();
    bob.send_text(&group, "hi all").await.unwrap();
    settle(&[&alice, &bob, &desk, &carol]).await;
    alice.mark_read(&dm).unwrap();
    let key = alice.set_up_recovery().await.unwrap();
    assert!(alice.finish_sending().await.unwrap());

    // Nobody hears this on her side.
    bob.edit_message(&dm, &typo.id, "friday?").await.unwrap();
    bob.delete_message(&dm, &wrong.id).await.unwrap();
    bob.react(&dm, &mine.id, Some("🎉")).await.unwrap();
    bob.send_text(&dm, "are you there?").await.unwrap();
    let late = bob.send_reply(&dm, "at eigt", Some(&mine.id)).await.unwrap();
    bob.edit_message(&dm, &late.id, "at eight").await.unwrap();
    bob.send_attachment(&dm, b"where it is", "text/plain", "map.txt", Some("here")).await.unwrap();
    let linked = bob.send_text(&dm, "https://example.org/pier").await.unwrap();
    let gone = bob.send_text(&dm, "never mind").await.unwrap();
    bob.delete_message(&dm, &gone.id).await.unwrap();
    bob.send_text(&group, "who's coming?").await.unwrap();
    settle(&[&bob, &desk, &carol]).await;
    carol.send_text(&group, "me").await.unwrap();
    settle(&[&bob, &desk, &carol]).await;
    let preview = r#"{"url":"https://example.org/pier","title":"The pier"}"#;
    for device in ["bob-phone", "bob-desk"] {
        let with = "UPDATE messages SET body = json_set(body, '$.link', json(?2)) WHERE id = ?1";
        assert_eq!(database(&server, device).execute(with, [&linked.id, preview]).unwrap(), 1);
    }

    let again = restore(&server, "alice", &key, "new").await;
    let mut events = again.events();
    settle(&[&bob, &again, &desk]).await;
    let all = [
        "alice: see you friday",
        "bob: friday?",
        "bob: are you there?",
        "bob: at eight",
        "bob: https://example.org/pier",
    ];
    assert_eq!(texts(&again, &dm), all);
    let messages = again.messages(&dm, None, 50).unwrap();
    assert!(messages.is_sorted_by_key(|message| message.received_at));
    let find = |id: &str| messages.iter().find(|message| message.id == id).unwrap();
    assert!(find(&typo.id).edited && find(&late.id).edited);
    assert_eq!(find(&mine.id).reactions[0].emoji, "🎉");
    assert!(find(&late.id).reply.is_some());
    let MessageBody::Text { link: Some(link), .. } = &find(&linked.id).body else { panic!("no preview") };
    assert_eq!(link.title.as_deref(), Some("The pier"));
    let map = messages.iter().find_map(|message| match &message.body {
        MessageBody::Attachment(map) => Some(map),
        _ => None,
    });
    assert_eq!(again.download_attachment(map.unwrap()).await.unwrap(), b"where it is");
    // She has to read it still, but her phone doesn't ring for each.
    assert_eq!(again.conversation(&dm).unwrap().unread, 4);
    while let Ok(event) = events.try_recv() {
        assert!(!matches!(event, Event::Announced { .. }), "{event:?}");
    }

    // Carol looks in a day later.
    assert_eq!(texts(&again, &group), ["bob: hi all", "bob: who's coming?"]);
    settle(&[&carol, &again]).await;
    assert_eq!(texts(&again, &group), ["bob: hi all", "bob: who's coming?", "carol: me"]);

    // And it goes on from there, with nothing twice.
    again.send_text(&dm, "on my way").await.unwrap();
    bob.send_text(&dm, "great").await.unwrap();
    settle(&[&bob, &desk, &carol, &again]).await;
    for client in [&again, &bob, &desk] {
        assert_eq!(texts(client, &dm)[5..], ["alice: on my way", "bob: great"]);
    }
    assert_eq!(texts(&again, &dm)[..5], all);
}

/// Carol answers before Bob does, and Bob does something to what he said again
/// before Alice's phone has got it.
#[tokio::test(flavor = "multi_thread")]
async fn whats_about_a_message_waits_for_it() {
    let server = server("").await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let carol = server.register("carol", "phone").await;
    let group = alice.create_group("Trio", &["bob".into(), "carol".into()]).await.unwrap();
    settle(&[&alice, &bob, &carol]).await;
    bob.accept_request(&group).unwrap();
    carol.accept_request(&group).unwrap();
    let key = alice.set_up_recovery().await.unwrap();
    let one = bob.send_text(&group, "one").await.unwrap();
    let two = bob.send_text(&group, "two").await.unwrap();
    let three = bob.send_text(&group, "three").await.unwrap();
    settle(&[&bob, &carol]).await;
    carol.react(&group, &one.id, Some("❤️")).await.unwrap();
    carol.send_text(&group, "four").await.unwrap();

    let again = restore(&server, "alice", &key, "new").await;
    settle(&[&carol, &again]).await;
    assert_eq!(texts(&again, &group), ["carol: four"]);
    again.mark_read(&group).unwrap();
    again.send_read_receipt(&group).await.unwrap();
    bob.sync().await.unwrap();
    bob.delete_message(&group, &two.id).await.unwrap();
    bob.edit_message(&group, &three.id, "3").await.unwrap();
    carol.sync().await.unwrap();
    carol.react(&group, &three.id, Some("👍")).await.unwrap();
    settle(&[&again, &bob, &carol]).await;

    assert_eq!(texts(&again, &group), ["bob: one", "bob: 3", "carol: four"]);
    // Alice has read on from there.
    assert_eq!(again.conversation(&group).unwrap().unread, 0);
    let messages = again.messages(&group, None, 50).unwrap();
    let signs = |id: &str| {
        let message = messages.iter().find(|message| message.id == id).unwrap();
        message.reactions.iter().map(|reaction| reaction.emoji.clone()).collect::<Vec<_>>()
    };
    assert_eq!((signs(&one.id), signs(&three.id)), (vec!["❤️".to_owned()], vec!["👍".to_owned()]));
    let early: i64 =
        database(&server, "alice-new").query_row("SELECT COUNT(*) FROM early", [], |row| row.get(0)).unwrap();
    assert_eq!(early, 0);
}

/// The next phone is gone as well, before Bob could say anything again. But
/// something was said on it, hours after what's still missing, and that's in
/// the backup.
#[tokio::test(flavor = "multi_thread")]
async fn it_works_again_for_the_next_phone() {
    let server = server("").await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    alice.send_text(&dm, "hi").await.unwrap();
    bob.sync().await.unwrap();
    bob.accept_request(&dm).unwrap();
    // That was in the morning.
    for device in ["alice-phone", "bob-phone"] {
        let database = database(&server, device);
        database.execute("UPDATE messages SET received_at = received_at - 36000000", []).unwrap();
        database.execute("UPDATE came SET at = at - 36000000", []).unwrap();
    }
    let key = alice.set_up_recovery().await.unwrap();
    let new = bob.send_text(&dm, "what's new?").await.unwrap();
    database(&server, "bob-phone")
        .execute("UPDATE messages SET received_at = received_at - 18000000 WHERE id = ?1", [&new.id])
        .unwrap();

    let second = restore(&server, "alice", &key, "second").await;
    settle(&[&second]).await;
    bob.sync().await.unwrap();
    second.sync().await.unwrap();
    assert_eq!(texts(&second, &dm), ["alice: hi"]);
    second.send_text(&dm, "my new phone").await.unwrap();
    assert!(second.finish_sending().await.unwrap());

    let third = restore(&server, "alice", &key, "third").await;
    assert_eq!(texts(&third, &dm), ["alice: hi", "alice: my new phone"]);
    settle(&[&bob, &third]).await;
    let all = ["alice: hi", "bob: what's new?", "alice: my new phone"];
    assert_eq!(texts(&third, &dm), all);
    // It's in the backup then, though it's from before the last one.
    assert!(third.finish_sending().await.unwrap());
    let fourth = restore(&server, "alice", &key, "fourth").await;
    assert_eq!(texts(&fourth, &dm), all);
}

/// It's for those who could have read it all along: not what was said before
/// they came, nor while they were out.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_hears_more_than_they_could_have() {
    let server = server("").await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let carol = server.register("carol", "phone").await;
    let dave = server.register("dave", "phone").await;
    let everybody = [&alice, &bob, &carol, &dave];
    let group = alice.create_group("Plans", &["bob".into(), "carol".into()]).await.unwrap();
    settle(&everybody).await;
    alice.send_text(&group, "a surprise for dave").await.unwrap();
    bob.send_text(&group, "what kind?").await.unwrap();
    settle(&everybody).await;
    alice.add_members(&group, &["dave".into()]).await.unwrap();
    settle(&everybody).await;
    alice.send_text(&group, "hi dave").await.unwrap();
    settle(&everybody).await;
    dave.accept_request(&group).unwrap();

    // Dave is there, and has missed nothing.
    ask_for_all(&server, "dave-phone", &group);
    settle(&everybody).await;
    assert_eq!(texts(&dave, &group), ["alice: hi dave"]);

    let key = dave.set_up_recovery().await.unwrap();
    bob.send_text(&group, "welcome").await.unwrap();
    settle(&[&alice, &bob, &carol]).await;
    let again = restore(&server, "dave", &key, "new").await;
    let everybody = [&alice, &bob, &carol, &again];
    settle(&everybody).await;
    assert_eq!(texts(&again, &group), ["alice: hi dave", "bob: welcome"]);
    ask_for_all(&server, "dave-new", &group);
    settle(&everybody).await;
    assert_eq!(texts(&again, &group), ["alice: hi dave", "bob: welcome"]);

    // He's taken out, and comes back another day.
    alice.remove_member(&group, &again.account().user_id).await.unwrap();
    settle(&everybody).await;
    alice.send_text(&group, "another surprise").await.unwrap();
    bob.send_text(&group, "he won't guess").await.unwrap();
    settle(&everybody).await;
    alice.add_members(&group, &["dave".into()]).await.unwrap();
    settle(&everybody).await;
    ask_for_all(&server, "dave-new", &group);
    alice.send_text(&group, "hi again").await.unwrap();
    settle(&everybody).await;
    assert_eq!(texts(&again, &group), ["alice: hi dave", "bob: welcome", "alice: hi again"]);
}

/// Somebody who came into a group meanwhile sees that something is said
/// again, but can't read it.
#[tokio::test(flavor = "multi_thread")]
async fn only_who_asked_can_read_it() {
    let server = server("").await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let carol = server.register("carol", "phone").await;
    let group = bob.create_group("Plans", &["alice".into(), "carol".into()]).await.unwrap();
    settle(&[&alice, &bob, &carol]).await;
    alice.accept_request(&group).unwrap();
    let key = alice.set_up_recovery().await.unwrap();
    bob.send_text(&group, "before dave").await.unwrap();
    settle(&[&bob, &carol]).await;
    let dave = server.register("dave", "phone").await;
    bob.add_members(&group, &["dave".into()]).await.unwrap();
    settle(&[&bob, &carol, &dave]).await;
    dave.accept_request(&group).unwrap();

    let again = restore(&server, "alice", &key, "new").await;
    settle(&[&bob, &carol, &dave, &again]).await;
    assert_eq!(texts(&again, &group), ["bob: before dave"]);
    assert_eq!(texts(&dave, &group), Vec::<String>::new());
    let blobs: i64 = server.database().query_row("SELECT COUNT(*) FROM blobs", [], |row| row.get(0)).unwrap();
    assert!(blobs >= 2, "her backup and what Bob said again: {blobs}");
    // Nor does he have what opens it, were he to look for it.
    let asked: i64 =
        database(&server, "dave-phone").query_row("SELECT COUNT(*) FROM asked", params![], |row| row.get(0)).unwrap();
    assert_eq!(asked, 0);
}

/// Who wrote for the first time meanwhile is a stranger: what they said comes
/// once they're accepted.
#[tokio::test(flavor = "multi_thread")]
async fn a_strangers_first_words_come_once_theyre_accepted() {
    let server = server("").await;
    let alice = server.register("alice", "phone").await;
    let sam = server.register("sam", "phone").await;
    let key = alice.set_up_recovery().await.unwrap();
    let dm = sam.start_dm("alice").await.unwrap();
    sam.send_text(&dm, "hi, it's sam from work").await.unwrap();
    // If it were up to Sam's phone, that would stay the newest for a year.
    let database = database(&server, "sam-phone");
    database.execute("UPDATE messages SET received_at = received_at + 31536000000", []).unwrap();

    let again = restore(&server, "alice", &key, "new").await;
    settle(&[&sam, &again]).await;
    assert_eq!(texts(&again, &dm), Vec::<String>::new());
    again.accept_request(&dm).unwrap();
    settle(&[&again, &sam, &again]).await;
    assert_eq!(texts(&again, &dm), ["sam: hi, it's sam from work"]);
    again.send_text(&dm, "hi!").await.unwrap();
    assert_eq!(texts(&again, &dm), ["sam: hi, it's sam from work", "alice: hi!"]);
}
