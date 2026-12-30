//! Nothing gets lost, doubled or stuck when requests or their answers do.

mod common;

use std::time::Duration;

use common::{BadConnection, Lost, TestServer, fake_livekit, notices, server, sync_all, texts};
use tether_core::{
    AnnouncementKind, Client, ClientConfig, Content, ConversationState, Error, Event, Message, MessageBody,
    MessageStatus, NewFile,
};

#[tokio::test(flavor = "multi_thread")]
async fn a_change_whose_answer_got_lost_still_counts() {
    let server = server("").await;
    let line = BadConnection::to(&server).await;
    let alice = server.register_over(&line, "alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let carol = server.register("carol", "phone").await;
    let group = alice.create_group("Friends", &["bob".into()]).await.unwrap();
    sync_all(&[&bob, &alice]).await;

    // The server adds Carol, but Alice never hears that it did.
    line.lose_next("/commit", Lost::Reply);
    let added = alice.add_members(&group, &["carol".into()]).await;
    assert!(line.all_lost(), "{added:?}");
    alice.send_text(&group, "still here").await.unwrap();
    sync_all(&[&bob, &carol, &alice]).await;
    assert_eq!(texts(&bob, &group), ["alice: still here"]);
    assert_eq!(texts(&carol, &group), ["alice: still here"]);
    bob.send_text(&group, "so am I").await.unwrap();
    carol.send_text(&group, "me too").await.unwrap();
    sync_all(&[&alice]).await;
    assert_eq!(texts(&alice, &group), ["alice: still here", "bob: so am I", "carol: me too"]);
    assert_eq!(carol.conversation(&group).unwrap().title, "Friends");
}

#[tokio::test(flavor = "multi_thread")]
async fn others_may_change_the_group_before_the_answer_is_missed() {
    let server = server("").await;
    let line = BadConnection::to(&server).await;
    let alice = server.register_over(&line, "alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let carol = server.register("carol", "phone").await;
    let dave = server.register("dave", "phone").await;
    let group = alice.create_group("Friends", &["bob".into()]).await.unwrap();
    sync_all(&[&bob, &alice]).await;

    line.lose_next("/commit", Lost::Reply);
    let _ = alice.add_members(&group, &["carol".into()]).await;
    assert!(line.all_lost());
    // Bob's change comes on top of Alice's, which she doesn't know went through.
    bob.add_members(&group, &["dave".into()]).await.unwrap();
    bob.send_text(&group, "welcome dave").await.unwrap();
    sync_all(&[&alice, &carol, &dave]).await;
    assert_eq!(texts(&alice, &group), ["bob: welcome dave"]);
    alice.send_text(&group, "hi all").await.unwrap();
    sync_all(&[&bob, &carol, &dave]).await;
    for client in [&bob, &carol, &dave] {
        assert_eq!(texts(client, &group), ["bob: welcome dave", "alice: hi all"]);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_first_message_isnt_split_over_two_conversations() {
    let server = server("[signup]\nper_ip_per_day = 100\n").await;
    for (path, what) in [
        ("/v1/groups", Lost::Reply),
        ("/claim", Lost::Request),
        ("/commit", Lost::Request),
        ("/commit", Lost::Reply),
        ("/messages", Lost::Request),
        ("/messages", Lost::Reply),
    ] {
        let line = BadConnection::to(&server).await;
        let tag = format!("{}{}", path.rsplit('/').next().unwrap(), if what == Lost::Reply { 1 } else { 2 });
        let (ann, ben) = (format!("ann.{tag}"), format!("ben.{tag}"));
        let alice = server.register_over(&line, &ann, "laptop").await;
        let bob = server.register(&ben, "phone").await;
        line.lose_next(path, what);
        let first = alice.start_dm(&ben).await;
        assert!(line.all_lost(), "{path} {what:?}: {first:?}");
        let dm = alice.start_dm(&ben).await.unwrap();
        alice.send_text(&dm, "hi").await.unwrap();
        bob.sync().await.unwrap();
        let there: Vec<String> = bob.conversations().unwrap().into_iter().map(|chat| chat.title).collect();
        assert_eq!(there, std::slice::from_ref(&ann), "{path} {what:?}");
        assert_eq!(texts(&bob, &dm), [format!("{ann}: hi")], "{path} {what:?}");
        let here: Vec<String> = alice.conversations().unwrap().into_iter().map(|chat| chat.title).collect();
        assert_eq!(here, [ben], "{path} {what:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_nobody_could_get_isnt_shown_as_sent() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    // Bob's keys haven't reached the server yet.
    server.database().execute("DELETE FROM key_packages", []).unwrap();
    let first = alice.start_dm("bob").await;
    assert!(first.is_err(), "{first:?}");
    // They come with his next sync, and Alice's next try gets through.
    let bob = {
        let config = server.client_config("bob-phone");
        drop(bob);
        tether_core::Client::open(config).await.unwrap()
    };
    bob.sync().await.unwrap();
    let dm = alice.start_dm("bob").await.unwrap();
    alice.send_text(&dm, "hi bob").await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(texts(&bob, &dm), ["alice: hi bob"]);
    assert_eq!(alice.conversations().unwrap().len(), 1);
}

/// Alice on a bad connection, Bob on a good one, and their conversation.
async fn alice_and_bob(server: &TestServer) -> (BadConnection, Client, Client, String) {
    let line = BadConnection::to(server).await;
    let alice = server.register_over(&line, "alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    bob.sync().await.unwrap();
    bob.accept_request(&dm).unwrap();
    sync_all(&[&bob, &alice]).await;
    (line, alice, bob, dm)
}

fn newest(client: &Client, conversation: &str) -> Message {
    client.messages(conversation, None, 1).unwrap().pop().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn messages_wait_for_the_connection() {
    let server = server("").await;
    let (line, alice, bob, dm) = alice_and_bob(&server).await;
    line.set_offline(true);
    let first = alice.send_text(&dm, "one").await.unwrap();
    assert_eq!(first.status, MessageStatus::Sending);
    let picture =
        alice.send_attachment(&dm, b"not really a picture", "image/png", "a.png", Some("look")).await.unwrap();
    assert_eq!(picture.status, MessageStatus::Sending);
    let MessageBody::Attachment(file) = &picture.body else { panic!("{picture:?}") };
    assert_eq!(alice.download_attachment(file).await.unwrap(), b"not really a picture", "it shows meanwhile");
    alice.send_text(&dm, "two").await.unwrap();
    assert!(alice.send_waiting().await.is_err());
    assert!(alice.start_call(&dm, false).await.is_err(), "a call doesn't ring later");

    line.set_offline(false);
    alice.send_waiting().await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(texts(&bob, &dm), ["alice: one", "alice: two"]);
    assert_eq!(texts(&alice, &dm), ["alice: one", "alice: two"]);
    let got = newest(&bob, &dm);
    let MessageBody::Attachment(file) = &got.body else { panic!("{got:?}") };
    assert_eq!(file.caption.as_deref(), Some("look"));
    assert_eq!(bob.download_attachment(file).await.unwrap(), b"not really a picture");
    let waiting = |message: &Message| message.status == MessageStatus::Sending;
    assert!(!alice.messages(&dm, None, 10).unwrap().iter().any(waiting));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lost_answer_doesnt_send_twice() {
    let server = server("").await;
    let (line, alice, bob, dm) = alice_and_bob(&server).await;
    line.lose_next("/messages", Lost::Reply);
    assert_eq!(alice.send_text(&dm, "just once").await.unwrap().status, MessageStatus::Sending);
    // The next message takes the one before it along, in order.
    assert_eq!(alice.send_text(&dm, "then this").await.unwrap().status, MessageStatus::Sent);
    bob.sync().await.unwrap();
    assert_eq!(texts(&bob, &dm), ["alice: just once", "alice: then this"]);
    assert_eq!(bob.conversation(&dm).unwrap().unread, 2);
    assert_eq!(texts(&alice, &dm), ["alice: just once", "alice: then this"]);

    line.lose_next("/v1/blobs", Lost::Reply);
    alice.send_attachment(&dm, b"abc", "text/plain", "a.txt", None).await.unwrap();
    alice.send_waiting().await.unwrap();
    bob.sync().await.unwrap();
    let MessageBody::Attachment(file) = newest(&bob, &dm).body else { panic!() };
    assert_eq!(bob.download_attachment(&file).await.unwrap(), b"abc");
}

#[tokio::test(flavor = "multi_thread")]
async fn waiting_messages_go_by_themselves_also_after_a_restart() {
    let server = server("").await;
    let (line, alice, bob, dm) = alice_and_bob(&server).await;
    let config = ClientConfig { server_url: line.url.clone(), ..server.client_config("alice-laptop") };
    line.set_offline(true);
    alice.send_text(&dm, "before the restart").await.unwrap();
    drop(alice);
    let alice = Client::open(config).await.unwrap();
    let stream = alice.spawn_stream();
    alice.send_text(&dm, "after it").await.unwrap();
    line.set_offline(false);
    let arrived = tokio::time::timeout(Duration::from_secs(20), async {
        while texts(&bob, &dm).len() < 2 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            bob.sync().await.unwrap();
        }
    })
    .await;
    stream.abort();
    assert!(arrived.is_ok());
    assert_eq!(texts(&bob, &dm), ["alice: before the restart", "alice: after it"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_waiting_message_can_be_changed_or_deleted() {
    let server = server("").await;
    let (line, alice, bob, dm) = alice_and_bob(&server).await;
    // These two got through, though Alice's device doesn't know.
    line.lose_next("/messages", Lost::Reply);
    let typo = alice.send_text(&dm, "helo").await.unwrap();
    line.set_offline(true);
    alice.edit_message(&dm, &typo.id, "hello").await.unwrap();
    let regret = alice.send_text(&dm, "never mind this").await.unwrap();
    alice.delete_message(&dm, &regret.id).await.unwrap();
    line.set_offline(false);
    line.lose_next("/messages", Lost::Reply);
    let _ = alice.send_waiting().await;
    let gone = alice.send_text(&dm, "bye").await.unwrap();
    assert_eq!(gone.status, MessageStatus::Sent);
    bob.sync().await.unwrap();
    assert_eq!(texts(&bob, &dm), ["alice: hello", "alice: bye"]);
    assert_eq!(texts(&alice, &dm), ["alice: hello", "alice: bye"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_message_can_be_tried_again() {
    let server = server("").await;
    let (_line, alice, bob, dm) = alice_and_bob(&server).await;
    // The server refuses while it knows no such conversation.
    let database = server.database();
    database.execute_batch("PRAGMA foreign_keys = OFF").unwrap();
    let call_it = |from: &str, to: &str| {
        database.execute("UPDATE groups SET group_id = ?2 WHERE group_id = ?1", [from, to]).unwrap();
    };
    call_it(&dm, "gone");
    assert!(alice.send_text(&dm, "first").await.is_err());
    assert!(alice.send_attachment(&dm, b"file", "text/plain", "f.txt", None).await.is_err());
    assert!(alice.send_text(&dm, "unwanted").await.is_err());
    let refused = alice.messages(&dm, None, 3).unwrap();
    assert!(refused.iter().all(|message| message.status == MessageStatus::Failed), "{refused:?}");
    assert!(alice.conversation(&dm).unwrap().last_unsent);
    // Refused ones don't go by themselves.
    call_it("gone", &dm);
    alice.send_waiting().await.unwrap();
    bob.sync().await.unwrap();
    assert!(texts(&bob, &dm).is_empty());

    alice.resend(&dm, &refused[0].id).await.unwrap();
    alice.resend(&dm, &refused[1].id).await.unwrap();
    alice.delete_message(&dm, &refused[2].id).await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(texts(&bob, &dm), ["alice: first"]);
    let MessageBody::Attachment(file) = newest(&bob, &dm).body else { panic!() };
    assert_eq!(bob.download_attachment(&file).await.unwrap(), b"file");
    assert_eq!(texts(&alice, &dm), ["alice: first"]);
    assert_eq!(newest(&alice, &dm).status, MessageStatus::Sent);
}

#[tokio::test(flavor = "multi_thread")]
async fn one_chat_doesnt_wait_for_whats_waiting_in_another() {
    let server = server("").await;
    let (line, alice, bob, with_bob) = alice_and_bob(&server).await;
    let _carol = server.register("carol", "phone").await;
    let with_carol = alice.start_dm("carol").await.unwrap();
    // Nothing gets through to the server for one of them.
    let stuck = with_bob.clone();
    line.set_decide(std::sync::Arc::new(move |path| path.contains(&stuck).then_some(Lost::Request)));
    assert_eq!(alice.send_text(&with_bob, "hi bob").await.unwrap().status, MessageStatus::Sending);
    assert_eq!(alice.send_text(&with_carol, "hi carol").await.unwrap().status, MessageStatus::Sent);
    line.set_decide(std::sync::Arc::new(|_| None));
    // In the same one it goes first, though.
    alice.send_text(&with_bob, "how are you?").await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(texts(&bob, &with_bob), ["alice: hi bob", "alice: how are you?"]);
}

/// What's announced of messages that weren't sent.
fn unsent(events: &mut tokio::sync::broadcast::Receiver<Event>) -> Vec<(String, String)> {
    std::iter::from_fn(|| events.try_recv().ok())
        .filter_map(|event| match event {
            Event::Announced { announcement } if announcement.kind == AnnouncementKind::NotSent => {
                Some((announcement.title, announcement.text))
            }
            _ => None,
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_wrote_it_hears_that_a_waiting_message_wasnt_sent() {
    let server = server("").await;
    let (line, alice, bob, dm) = alice_and_bob(&server).await;
    let mut events = alice.events();
    line.set_offline(true);
    alice.send_text(&dm, "see you at eight").await.unwrap();
    alice.send_attachment(&dm, b"gone", "text/plain", "gone.txt", None).await.unwrap();
    alice.send_attachment(&dm, b"here", "text/plain", "here.txt", None).await.unwrap();
    let waiting = alice.messages(&dm, None, 3).unwrap();
    assert!(!alice.conversation(&dm).unwrap().last_unsent);
    assert!(alice.send_waiting().await.is_err());
    assert_eq!(unsent(&mut events), []);

    // One of the files is gone, which doesn't keep the other from going.
    let MessageBody::Attachment(gone) = &waiting[1].body else { panic!() };
    let name: String = gone.sha256.iter().map(|byte| format!("{byte:02x}")).collect();
    std::fs::remove_file(server.client_config("alice-laptop").data_dir.join("attachments").join(name)).unwrap();
    line.set_offline(false);
    alice.send_waiting().await.unwrap();
    assert_eq!(unsent(&mut events), [("Not sent to bob".to_owned(), "📎 gone.txt".to_owned())]);
    bob.sync().await.unwrap();
    assert_eq!(texts(&bob, &dm), ["alice: see you at eight"]);
    let MessageBody::Attachment(here) = newest(&bob, &dm).body else { panic!() };
    assert_eq!(here.name, "here.txt");
}

#[tokio::test(flavor = "multi_thread")]
async fn another_device_doesnt_send_whats_waiting_here() {
    let server = server("").await;
    let (line, alice, bob, dm) = alice_and_bob(&server).await;
    alice.send_text(&dm, "sent").await.unwrap();
    line.lose_next("/messages", Lost::Request);
    alice.send_text(&dm, "waiting").await.unwrap();
    let phone = server.link(&alice, "phone").await;
    phone.sync().await.unwrap();
    phone.send_waiting().await.unwrap();
    sync_all(&[&alice, &phone, &bob]).await;
    alice.send_waiting().await.unwrap();
    sync_all(&[&phone, &bob]).await;
    for client in [&alice, &bob, &phone] {
        assert_eq!(texts(client, &dm), ["alice: sent", "alice: waiting"]);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn someone_new_gets_their_name_also_after_a_restart() {
    let server = server("").await;
    let line = BadConnection::to(&server).await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register_over(&line, "bob", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    alice.send_text(&dm, "hi").await.unwrap();
    // Her message comes, but not who she is, and then the app closes.
    // For what the notification says, and again after.
    line.lose_next(&format!("/v1/users/{}", alice.account().user_id), Lost::Request);
    line.lose_next(&format!("/v1/users/{}", alice.account().user_id), Lost::Request);
    let _ = bob.sync().await;
    assert!(line.all_lost());
    assert_eq!(bob.conversation(&dm).unwrap().title, "…");
    let config = ClientConfig { server_url: line.url.clone(), ..server.client_config("bob-phone") };
    drop(bob);
    let bob = Client::open(config).await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(bob.conversation(&dm).unwrap().title, "alice");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_news_calls_for_is_done_also_after_a_restart() {
    let server = server("").await;
    let (line, alice, bob, dm) = alice_and_bob(&server).await;
    let carol = server.register("carol", "phone").await;
    let group = bob.create_group("pals", &["alice".into()]).await.unwrap();
    sync_all(&[&alice, &bob]).await;
    alice.accept_request(&group).ok();
    alice.set_picture(Some(b"alice's picture"), "image/png").await.unwrap();
    sync_all(&[&alice, &bob]).await;

    // Bob gets a picture and adds Carol. Alice hears of it, but her
    // connection is gone before she has looked at either, and then the app
    // closes.
    bob.set_picture(Some(b"bob's picture"), "image/png").await.unwrap();
    bob.add_members(&group, &["carol".into()]).await.unwrap();
    line.lose_next("/v1/blobs/", Lost::Request);
    for _ in 0..3 {
        line.lose_next(&format!("/v1/users/{}", carol.account().user_id), Lost::Request);
    }
    let _ = alice.sync().await;
    let bob_id = bob.account().user_id.clone();
    assert_eq!(alice.picture(&bob_id).unwrap(), None);
    let config = ClientConfig { server_url: line.url.clone(), ..server.client_config("alice-laptop") };
    drop(alice);

    let alice = Client::open(config).await.unwrap();
    while !line.all_lost() {
        let _ = alice.sync().await;
    }
    sync_all(&[&alice]).await;
    assert_eq!(alice.picture(&bob_id).unwrap().as_deref(), Some(&b"bob's picture"[..]));
    assert_eq!(notices(&alice, &group).iter().filter(|notice| *notice == "carol joined.").count(), 1);
    // Carol, who is new there, gets Alice's picture though nobody writes.
    carol.sync().await.unwrap();
    carol.accept_request(&group).ok();
    sync_all(&[&carol]).await;
    assert_eq!(carol.picture(&alice.account().user_id).unwrap().as_deref(), Some(&b"alice's picture"[..]));
    assert_eq!(texts(&alice, &dm), Vec::<String>::new());
}

fn reactions(client: &Client, conversation: &str, message: &str) -> Vec<String> {
    let messages = client.messages(conversation, None, 50).unwrap();
    let found = messages.iter().find(|found| found.id == message).unwrap();
    found.reactions.iter().map(|reaction| reaction.emoji.clone()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn what_you_do_to_messages_shows_at_once_and_goes_later() {
    let server = server("").await;
    let (line, alice, bob, dm) = alice_and_bob(&server).await;
    let config = ClientConfig { server_url: line.url.clone(), ..server.client_config("alice-laptop") };
    let typo = alice.send_text(&dm, "helo").await.unwrap().id;
    let regretted = alice.send_text(&dm, "never mind").await.unwrap().id;
    let from_bob = bob.send_text(&dm, "a joke").await.unwrap().id;
    sync_all(&[&bob, &alice]).await;

    line.set_offline(true);
    alice.react(&dm, &from_bob, Some("👍")).await.unwrap();
    alice.react(&dm, &from_bob, Some("😂")).await.unwrap();
    alice.edit_message(&dm, &typo, "hello").await.unwrap();
    alice.react(&dm, &regretted, Some("👎")).await.unwrap();
    alice.delete_message(&dm, &regretted).await.unwrap();
    alice.send_read_receipt(&dm).await.unwrap();
    assert_eq!(reactions(&alice, &dm, &from_bob), ["😂"]);
    assert_eq!(texts(&alice, &dm), ["alice: hello", "bob: a joke"]);
    // To one that hasn't gone itself, too.
    let waiting = alice.send_text(&dm, "still here?").await.unwrap().id;
    alice.react(&dm, &waiting, Some("🤔")).await.unwrap();

    assert!(alice.anything_to_send().unwrap());

    // The app is closed before there's a connection again, which then drops
    // once more halfway.
    drop(alice);
    let alice = Client::open(config).await.unwrap();
    line.set_offline(false);
    line.lose_next(&format!("/v1/groups/{dm}/messages"), Lost::Request);
    let _ = alice.sync().await;
    assert!(line.all_lost());
    sync_all(&[&alice, &bob, &alice]).await;
    assert_eq!(reactions(&bob, &dm, &from_bob), ["😂"]);
    assert_eq!(reactions(&bob, &dm, &waiting), ["🤔"]);
    assert_eq!(texts(&bob, &dm), ["alice: hello", "bob: a joke", "alice: still here?"]);
    let messages = bob.messages(&dm, None, 50).unwrap();
    assert!(messages.iter().any(|message| message.id == regretted && message.body == MessageBody::Deleted));
    assert_eq!(messages.iter().find(|message| message.id == from_bob).unwrap().seen_by, 1);

    // It's all been said: nothing goes twice.
    assert!(!alice.anything_to_send().unwrap());
    line.take_asked();
    alice.sync().await.unwrap();
    assert!(!line.take_asked().iter().any(|path| path.ends_with("/messages")));
}

#[tokio::test(flavor = "multi_thread")]
async fn whats_read_stays_read_when_another_device_says_so_late() {
    let server = server("").await;
    let (line, alice, bob, dm) = alice_and_bob(&server).await;
    let tablet = server.link(&alice, "tablet").await;
    bob.send_text(&dm, "one").await.unwrap();
    sync_all(&[&alice, &tablet]).await;

    // Her laptop reads the first, and can't tell for now.
    line.set_offline(true);
    alice.mark_read(&dm).unwrap();
    alice.send_read_receipt(&dm).await.unwrap();
    bob.send_text(&dm, "two").await.unwrap();
    tablet.sync().await.unwrap();
    tablet.mark_read(&dm).unwrap();
    tablet.send_read_receipt(&dm).await.unwrap();
    tablet.mark_unread(&dm).unwrap();

    line.set_offline(false);
    sync_all(&[&alice, &tablet, &alice]).await;
    assert!(!alice.anything_to_send().unwrap());
    let there = tablet.conversation(&dm).unwrap();
    assert_eq!(there.unread, 0, "nothing's new again");
    assert!(there.marked_unread, "what she marked later stays so");
    assert_eq!(alice.conversation(&dm).unwrap().unread, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn whats_done_to_a_message_goes_by_itself_once_theres_a_connection() {
    let server = server("").await;
    let (line, alice, bob, dm) = alice_and_bob(&server).await;
    let from_bob = bob.send_text(&dm, "a joke").await.unwrap().id;
    let stream = alice.spawn_stream();
    alice.sync().await.unwrap();
    // One request goes missing; the live connection never drops.
    line.lose_next(&format!("/v1/groups/{dm}/messages"), Lost::Request);
    alice.react(&dm, &from_bob, Some("👍")).await.unwrap();
    let arrived = tokio::time::timeout(Duration::from_secs(10), async {
        while reactions(&bob, &dm, &from_bob).is_empty() {
            tokio::time::sleep(Duration::from_millis(100)).await;
            bob.sync().await.unwrap();
        }
    })
    .await;
    stream.abort();
    assert!(arrived.is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_group_made_on_a_bad_connection_gets_everyone_later() {
    let server = server("").await;
    let (line, alice, bob, _) = alice_and_bob(&server).await;
    let carol = server.register("carol", "phone").await;

    // The group is made, but nobody can be added to it yet.
    line.lose_next("/v1/keypackages/claim", Lost::Request);
    let group = alice.create_group("Friends", &["bob".into(), "carol".into()]).await.unwrap();
    assert!(line.all_lost());
    assert_eq!(notices(&alice, &group), ["bob, carol will be added once there's a connection."]);
    // What's written meanwhile is for them too.
    line.set_offline(true);
    alice.send_text(&group, "welcome").await.unwrap();
    alice.rename_group(&group, "Best friends").await.unwrap();
    assert_eq!(alice.conversation(&group).unwrap().title, "Best friends");
    line.set_offline(false);
    sync_all(&[&alice, &bob, &carol]).await;
    for client in [&bob, &carol] {
        assert_eq!(texts(client, &group), ["alice: welcome"]);
        assert_eq!(client.conversation(&group).unwrap().title, "Best friends");
    }

    // Dave is added, but what the group is gets lost on the way.
    let dave = server.register("dave", "phone").await;
    line.lose_next(&format!("/v1/groups/{group}/messages"), Lost::Request);
    alice.add_members(&group, &["dave".into()]).await.unwrap();
    assert!(line.all_lost());
    sync_all(&[&alice, &dave]).await;
    assert_eq!(dave.conversation(&group).unwrap().title, "Best friends");
}

#[tokio::test(flavor = "multi_thread")]
async fn opening_the_app_doesnt_ask_about_every_conversation() {
    let server = server("").await;
    let (line, alice, _bob, _) = alice_and_bob(&server).await;
    for number in 0..5 {
        alice.create_group(&format!("Group {number}"), &["bob".into()]).await.unwrap();
    }
    alice.sync().await.unwrap();
    drop(alice);
    line.take_asked();
    let config = ClientConfig { server_url: line.url.clone(), ..server.client_config("alice-laptop") };
    let alice = Client::open(config).await.unwrap();
    alice.sync().await.unwrap();
    let asked = line.take_asked();
    assert!(asked.iter().filter(|path| path.starts_with("/v1/users/")).count() <= 2, "{asked:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_big_file_says_how_far_it_is_and_can_be_stopped() {
    let server = server("").await;
    let (line, alice, bob, dm) = alice_and_bob(&server).await;
    line.set_slow(true);
    let video = vec![7; 8_000_000];
    let sending = {
        let (alice, dm, video) = (alice.clone(), dm.clone(), video.clone());
        tokio::spawn(async move { alice.send_attachment(&dm, &video, "video/mp4", "v.mp4", None).await })
    };
    let mut seen = Vec::new();
    while !sending.is_finished() {
        tokio::time::sleep(Duration::from_millis(50)).await;
        if let Some(message) = alice.messages(&dm, None, 1).unwrap().pop()
            && let Some(percent) = message.uploaded
        {
            assert_eq!(message.status, MessageStatus::Sending);
            seen.push(percent);
        }
    }
    seen.dedup();
    assert!(seen.len() > 1 && seen.is_sorted() && seen.iter().all(|percent| *percent < 100), "{seen:?}");
    assert_eq!(sending.await.unwrap().unwrap().status, MessageStatus::Sent);
    assert_eq!(newest(&alice, &dm).uploaded, None);
    bob.sync().await.unwrap();
    let MessageBody::Attachment(file) = newest(&bob, &dm).body else { panic!() };
    assert_eq!(bob.download_attachment(&file).await.unwrap(), video);

    // Another one, deleted while it's on its way: the rest isn't sent.
    let sending = {
        let (alice, dm) = (alice.clone(), dm.clone());
        tokio::spawn(async move { alice.send_attachment(&dm, &vec![8; 24_000_000], "video/mp4", "w.mp4", None).await })
    };
    let message = loop {
        tokio::time::sleep(Duration::from_millis(50)).await;
        let message = newest(&alice, &dm);
        if message.uploaded.is_some() {
            break message;
        }
    };
    alice.delete_message(&dm, &message.id).await.unwrap();
    let start = std::time::Instant::now();
    let _ = sending.await.unwrap();
    assert!(start.elapsed() < Duration::from_secs(4), "{:?}", start.elapsed());
    assert_eq!(newest(&alice, &dm).uploaded, None);
    line.set_slow(false);
    alice.send_waiting().await.unwrap();
    bob.sync().await.unwrap();
    let files = |client: &Client| {
        let messages = client.messages(&dm, None, 10).unwrap();
        messages.iter().filter(|message| matches!(message.body, MessageBody::Attachment(_))).count()
    };
    assert_eq!((files(&alice), files(&bob)), (1, 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_download_goes_on_where_it_broke_off() {
    let server = server("").await;
    let (line, alice, bob, dm) = alice_and_bob(&server).await;
    let video = vec![7; 6_000_000];
    bob.send_attachment(&dm, &video, "video/mp4", "v.mp4", None).await.unwrap();
    alice.sync().await.unwrap();
    let MessageBody::Attachment(file) = newest(&alice, &dm).body else { panic!() };
    for _ in 0..3 {
        line.lose_next(&file.blob_id, Lost::Rest);
    }
    assert_eq!(alice.downloaded(&file), None);
    let before = line.sent();
    let getting = {
        let (alice, file) = (alice.clone(), file.clone());
        tokio::spawn(async move { alice.download_attachment(&file).await })
    };
    let mut seen = Vec::new();
    while !getting.is_finished() {
        seen.extend(alice.downloaded(&file));
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(getting.await.unwrap().unwrap(), video);
    assert!(line.all_lost());
    let came = line.sent() - before;
    assert!(came < 6_100_000, "nothing came twice: {came}");
    seen.dedup();
    assert!(seen.is_sorted() && seen.len() >= 4, "{seen:?}");
    assert_eq!(alice.downloaded(&file), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn waiting_messages_stay_in_order_while_they_go() {
    let server = server("").await;
    let (line, alice, _bob, dm) = alice_and_bob(&server).await;
    line.set_offline(true);
    let texts: Vec<String> = (0..12).map(|number| format!("number {number}")).collect();
    for text in &texts {
        alice.send_text(&dm, text).await.unwrap();
    }
    line.set_offline(false);
    let going = {
        let alice = alice.clone();
        tokio::spawn(async move { alice.send_waiting().await })
    };
    let mut halfway = 0;
    while !going.is_finished() {
        let shown = alice.messages(&dm, None, 12).unwrap();
        assert_eq!(shown.iter().map(|message| message.body.preview()).collect::<Vec<_>>(), texts);
        halfway += usize::from(!shown.iter().map(|message| message.status).is_sorted_by(|one, other| one == other));
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    going.await.unwrap().unwrap();
    assert!(halfway > 0, "looked while they went");
    assert_eq!(newest(&alice, &dm).status, MessageStatus::Sent);
}

#[tokio::test(flavor = "multi_thread")]
async fn files_sent_together_all_wait_and_all_go() {
    let server = server("").await;
    let (line, alice, bob, dm) = alice_and_bob(&server).await;
    let config = ClientConfig { server_url: line.url.clone(), ..server.client_config("alice-laptop") };
    let file =
        |name: &str| NewFile { name: name.into(), mime: "image/png".into(), content: Content::Bytes(name.into()) };
    line.set_offline(true);
    // All of them are there as soon as the first is,
    let mut events = alice.events();
    let at_once = tokio::spawn({
        let (alice, dm) = (alice.clone(), dm.clone());
        async move {
            while !matches!(events.recv().await.unwrap(), Event::Message { .. }) {}
            alice.messages(&dm, None, 10).unwrap().len()
        }
    });
    alice.send_files(&dm, vec![file("1.png"), file("2.png"), file("3.png")], Some("The lake"), None).await.unwrap();
    assert_eq!(at_once.await.unwrap(), 3);
    // and still are when the app was closed meanwhile.
    drop(alice);
    let alice = Client::open(config).await.unwrap();
    let shown = |client: &Client| {
        let messages = client.messages(&dm, None, 10).unwrap().into_iter();
        let files: Vec<_> = messages
            .map(|message| match message.body {
                MessageBody::Attachment(file) => {
                    let (index, count) = file.album.map_or((0, 1), |album| (album.index, album.count));
                    (file.name, index, count, file.caption, message.status)
                }
                body => panic!("{body:?}"),
            })
            .collect();
        files
    };
    let expected = |status| {
        [
            ("1.png".to_owned(), 0, 3, None, status),
            ("2.png".to_owned(), 1, 3, None, status),
            ("3.png".to_owned(), 2, 3, Some("The lake".to_owned()), status),
        ]
    };
    assert_eq!(shown(&alice), expected(MessageStatus::Sending));
    line.set_offline(false);
    alice.send_waiting().await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(shown(&alice), expected(MessageStatus::Sent));
    assert_eq!(shown(&bob), expected(MessageStatus::Received));

    // One that's too big doesn't keep the others from going.
    let big = NewFile { content: Content::Bytes(vec![0; 101 * 1024 * 1024]), ..file("big.png") };
    let refused = alice.send_files(&dm, vec![file("4.png"), big], None, None).await.unwrap_err();
    assert!(refused.to_string().contains("big.png is too big"), "{refused}");
    bob.sync().await.unwrap();
    let MessageBody::Attachment(last) = newest(&bob, &dm).body else { panic!() };
    assert_eq!((last.name.as_str(), last.album), ("4.png", None));

    // Copies made for this are gone after, sent or not.
    let copy = |name: &str, size: u64| {
        let path = server.data_dir().join(name);
        std::fs::File::create(&path).unwrap().set_len(size).unwrap();
        NewFile { content: Content::Copy(path), ..file(name) }
    };
    let files = vec![copy("5.mp4", 5_000), copy("film.mp4", 101 * 1024 * 1024)];
    let refused = alice.send_files(&dm, files, None, None).await.unwrap_err();
    assert!(refused.to_string().contains("film.mp4 is too big"), "{refused}");
    assert!(["5.mp4", "film.mp4"].iter().all(|name| !server.data_dir().join(name).exists()));
    bob.sync().await.unwrap();
    let MessageBody::Attachment(last) = newest(&bob, &dm).body else { panic!() };
    assert_eq!((last.name.as_str(), last.size), ("5.mp4", 5_000));

    // Nor does one that can't be read.
    let gone = NewFile { content: Content::Copy(server.data_dir().join("gone")), ..file("gone.png") };
    let ids = ["6", "0", "7"].map(|digit| digit.repeat(32));
    let files = vec![file("6.png"), gone, file("7.png")];
    let refused = alice.send_files_as(&ids, &dm, files, Some("Two"), None).await.unwrap_err();
    assert!(refused.to_string().contains("Couldn't read gone.png"), "{refused}");
    bob.sync().await.unwrap();
    let there = shown(&bob).split_off(5);
    let caption = Some("Two".to_owned());
    let received = MessageStatus::Received;
    assert_eq!(there, [("6.png".to_owned(), 0, 2, None, received), ("7.png".to_owned(), 1, 2, caption, received)]);
    // Both are known by the ids they were to have.
    let last: Vec<_> = bob.messages(&dm, None, 2).unwrap().into_iter().map(|message| message.id).collect();
    assert_eq!(last, [ids[0].clone(), ids[2].clone()]);
    assert!(alice.send_files_as(&["8".into()], &dm, vec![file("8.png")], None, None).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_that_couldnt_start_isnt_there_to_join() {
    let livekit = fake_livekit().await;
    let server = server(&format!(
        "[livekit]\nws_url = \"wss://calls.example\"\napi_url = \"{livekit}\"\napi_key = \"key\"\napi_secret = \"{}\"\n",
        "s".repeat(32)
    ))
    .await;
    let line = BadConnection::to(&server).await;
    let alice = server.register_over(&line, "alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    sync_all(&[&bob]).await;
    bob.accept_request(&dm).unwrap();
    let calls = |client: &Client| -> Vec<bool> {
        let messages = client.messages(&dm, None, 50).unwrap();
        messages
            .iter()
            .filter_map(|message| match &message.body {
                MessageBody::Call { ended, .. } => Some(*ended),
                _ => None,
            })
            .collect()
    };
    // What rings Bob doesn't get out; its answer doesn't get back, though he
    // rings; he rings, but Alice doesn't get into the room.
    for (path, what, rings) in
        [("/messages", Lost::Request, 0), ("/messages", Lost::Reply, 1), ("/v1/calls/token", Lost::Request, 1)]
    {
        // Once makes no difference.
        for times in [1, 50] {
            let before = (calls(&alice).len(), calls(&bob).len());
            let mut events = bob.events();
            (0..times).for_each(|_| line.lose_next(path, what));
            let started = alice.start_call(&dm, false).await;
            let rings = if times == 1 {
                assert!(line.all_lost());
                bob.sync().await.unwrap();
                alice.end_call(&dm, &started.unwrap().call_id, false).await.unwrap();
                1
            } else {
                assert!(started.is_err(), "{path} {what:?}: {started:?}");
                bob.sync().await.unwrap();
                line.lose_no_more();
                rings
            };
            let here = calls(&alice);
            assert!(here.len() == before.0 + 1 && here.iter().all(|ended| *ended), "{path} {what:?}: {here:?}");
            alice.sync().await.unwrap();
            // Bob's phone stops ringing.
            let (mut rang, mut stopped) = (0, 0);
            for _ in 0..50 {
                bob.sync().await.unwrap();
                while let Ok(event) = events.try_recv() {
                    rang += matches!(event, Event::Ring { .. }) as usize;
                    stopped += matches!(event, Event::CallEnded { .. }) as usize;
                }
                if stopped > 0 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            assert!(rang == rings && stopped > 0, "{path} {what:?} {times}: {rang} {stopped}");
            let there = calls(&bob);
            assert!(there.len() == before.1 + rings && there.iter().all(|ended| *ended), "{path} {what:?}: {there:?}");
        }
    }
}

/// Hanging up or answering on a dead line is told once there's a connection.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_ended_without_a_connection_ends_for_everyone() {
    let livekit = fake_livekit().await;
    let server = server(&format!(
        "[livekit]\nws_url = \"wss://calls.example\"\napi_url = \"{livekit}\"\napi_key = \"key\"\napi_secret = \"{}\"\n",
        "s".repeat(32)
    ))
    .await;
    let line = BadConnection::to(&server).await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register_over(&line, "bob", "phone").await;
    let tablet = server.link(&bob, "tablet").await;
    let dm = alice.start_dm("bob").await.unwrap();
    sync_all(&[&bob, &tablet]).await;
    bob.accept_request(&dm).unwrap();
    sync_all(&[&bob, &tablet]).await;

    let call = alice.start_call(&dm, false).await.unwrap().call_id;
    sync_all(&[&bob, &tablet]).await;
    let (mut hers, mut theirs) = (alice.events(), tablet.events());
    line.set_offline(true);
    bob.end_call(&dm, &call, true).await.unwrap();
    line.set_offline(false);
    sync_all(&[&bob, &alice, &tablet]).await;
    let told = |events: &mut tokio::sync::broadcast::Receiver<Event>, wanted: fn(&Event) -> bool| {
        std::iter::from_fn(|| events.try_recv().ok()).any(|event| wanted(&event))
    };
    assert!(told(&mut hers, |event| matches!(event, Event::CallEnded { declined: true, .. })));
    assert!(told(&mut theirs, |event| matches!(event, Event::CallHandled { .. })));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_group_can_be_left_without_a_connection() {
    let server = server("[signup]\nper_ip_per_day = 100\n").await;
    for lost in [Lost::Request, Lost::Reply] {
        let line = BadConnection::to(&server).await;
        let tag = if lost == Lost::Request { "one" } else { "two" };
        let (ann, ben, cat) = (format!("ann.{tag}"), format!("ben.{tag}"), format!("cat.{tag}"));
        let alice = server.register_over(&line, &ann, "laptop").await;
        let bob = server.register(&ben, "phone").await;
        let carol = server.register(&cat, "phone").await;
        let group = alice.create_group("Friends", &[ben.clone(), cat]).await.unwrap();
        sync_all(&[&bob, &carol, &alice]).await;

        line.lose_next("/proposals", lost);
        alice.leave(&group).await.unwrap();
        assert!(line.all_lost());
        assert_eq!(alice.conversation(&group).unwrap().state, ConversationState::Left);
        assert!(alice.send_text(&group, "still here?").await.is_err());
        sync_all(&[&alice, &bob, &carol, &bob, &alice]).await;
        assert!(!alice.anything_to_send().unwrap());
        for client in [&bob, &carol] {
            assert_eq!(client.conversation(&group).unwrap().members.len(), 1, "{lost:?}");
            assert_eq!(notices(client, &group).iter().filter(|text| text.ends_with("left.")).count(), 1, "{lost:?}");
        }
        // The others go on without her, and can ask her back.
        bob.send_text(&group, "bye ann").await.unwrap();
        bob.add_members(&group, std::slice::from_ref(&ann)).await.unwrap();
        bob.send_text(&group, "that was quick").await.unwrap();
        sync_all(&[&alice, &carol]).await;
        assert_eq!(texts(&alice, &group), [format!("{ben}: that was quick")]);
        alice.send_text(&group, "back").await.unwrap();
    }
}

/// A change to a group that can't be stored now is one for later: without it,
/// nothing that's said there afterwards could be read.
#[tokio::test(flavor = "multi_thread")]
async fn a_busy_database_skips_nothing() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let _carol = server.register("carol", "phone").await;
    let group = alice.create_group("Trip", &["bob".into()]).await.unwrap();
    sync_all(&[&alice, &bob]).await;
    alice.add_members(&group, &["carol".into()]).await.unwrap();
    alice.send_text(&group, "all here").await.unwrap();

    // As another process does: on iPhones, what shows the notifications.
    let config = server.client_config("bob-phone");
    let other = rusqlite::Connection::open(config.data_dir.join("tether.db")).unwrap();
    other.execute_batch(&format!("PRAGMA key = \"x'{}'\"; BEGIN IMMEDIATE", hex::encode(config.db_key))).unwrap();
    let busy = bob.sync().await.unwrap_err();
    assert!(matches!(busy, Error::StorageUnavailable(_)) && busy.is_temporary(), "{busy:?}");
    other.execute_batch("ROLLBACK").unwrap();

    bob.sync().await.unwrap();
    assert_eq!(texts(&bob, &group), ["alice: all here"]);
    assert_eq!(bob.conversation(&group).unwrap().members.len(), 2);
}

async fn call_server() -> TestServer {
    let livekit = fake_livekit().await;
    server(&format!(
        "[livekit]\nws_url = \"wss://calls.example\"\napi_url = \"{livekit}\"\napi_key = \"key\"\napi_secret = \"{}\"\n",
        "s".repeat(32)
    ))
    .await
}

fn rings(events: &mut tokio::sync::broadcast::Receiver<Event>) -> usize {
    std::iter::from_fn(|| events.try_recv().ok()).filter(|event| matches!(event, Event::Ring { .. })).count()
}

/// Bob answers on his tablet. His phone just lost its connection and rings
/// on, so he declines there: that mustn't end the call he's in.
#[tokio::test(flavor = "multi_thread")]
async fn silencing_a_phone_doesnt_end_the_call_answered_elsewhere() {
    let server = call_server().await;
    let line = BadConnection::to(&server).await;
    let alice = server.register("alice", "laptop").await;
    let phone = server.register_over(&line, "bob", "phone").await;
    let tablet = server.link(&phone, "tablet").await;
    let dm = alice.start_dm("bob").await.unwrap();
    sync_all(&[&phone, &tablet]).await;
    phone.accept_request(&dm).unwrap();
    sync_all(&[&phone, &tablet, &alice]).await;

    let call = alice.start_call(&dm, false).await.unwrap().call_id;
    sync_all(&[&phone, &tablet]).await;
    line.set_offline(true);
    tablet.join_call(&dm, &call).await.unwrap();
    tablet.sync().await.unwrap();
    phone.end_call(&dm, &call, true).await.unwrap();
    line.set_offline(false);
    sync_all(&[&phone, &tablet, &alice]).await;
    assert!(!phone.anything_to_send().unwrap());
    let call_there = |client: &Client| match newest(client, &dm).body {
        MessageBody::Call { ended, record, .. } => (ended, record),
        other => panic!("{other:?}"),
    };
    for client in [&alice, &tablet, &phone] {
        assert!(!call_there(client).0, "{}", client.account().device_id);
    }
    // And his devices agree on what became of it.
    alice.end_call(&dm, &call, false).await.unwrap();
    sync_all(&[&phone, &tablet]).await;
    let ((over, on_phone), (_, on_tablet)) = (call_there(&phone), call_there(&tablet));
    assert!(over && on_phone.joined && !on_phone.declined, "{on_phone:?}");
    assert_eq!(on_phone.ended_at, on_tablet.ended_at);
}

/// A call whose answer got lost is sent again, and older servers pass that
/// on. It doesn't ring again: Bob declined it.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_sent_twice_rings_once() {
    let server = call_server().await;
    let (line, alice, bob, dm) = alice_and_bob(&server).await;
    line.set_older_server();
    let mut events = bob.events();
    line.lose_next("/messages", Lost::Reply);
    let (caller, chat) = (alice.clone(), dm.clone());
    let starting = tokio::spawn(async move { caller.start_call(&chat, false).await });
    let call = loop {
        bob.sync().await.unwrap();
        if let Some(MessageBody::Call { call_id, .. }) =
            bob.messages(&dm, None, 1).unwrap().pop().map(|message| message.body)
        {
            break call_id;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    bob.end_call(&dm, &call, true).await.unwrap();
    assert_eq!(starting.await.unwrap().unwrap().call_id, call);
    assert!(line.all_lost());
    sync_all(&[&bob, &alice, &bob]).await;
    assert_eq!(rings(&mut events), 1);
}

/// Setting up allows for a clock that's minutes off, so calls have to.
#[tokio::test(flavor = "multi_thread")]
async fn calls_ring_where_the_clock_is_ahead() {
    let server = call_server().await;
    let (line, alice, bob, dm) = alice_and_bob(&server).await;
    let mut events = alice.events();
    line.set_clock_ahead(90);
    bob.start_call(&dm, false).await.unwrap();
    let changed = server
        .database()
        .execute(
            "UPDATE inbox SET server_time = server_time - 90000 WHERE device_id = ?1",
            [&alice.account().device_id],
        )
        .unwrap();
    assert!(changed > 0);
    alice.sync().await.unwrap();
    assert_eq!(rings(&mut events), 1);
}

/// Accepting a request tells that it was read. Without a connection that's
/// told later: not about what was said since then.
#[tokio::test(flavor = "multi_thread")]
async fn accepting_a_request_offline_reads_only_what_was_there() {
    let server = server("").await;
    let line = BadConnection::to(&server).await;
    let phone = server.register_over(&line, "alice", "phone").await;
    let laptop = server.link(&phone, "laptop").await;
    let bob = server.register("bob", "phone").await;
    let dm = bob.start_dm("alice").await.unwrap();
    let one = bob.send_text(&dm, "one").await.unwrap();
    sync_all(&[&phone, &laptop, &bob]).await;
    line.set_offline(true);
    phone.accept_request(&dm).unwrap();
    phone.mark_read(&dm).unwrap();
    assert!(phone.sync().await.is_err());
    let two = bob.send_text(&dm, "two").await.unwrap();
    laptop.sync().await.unwrap();
    line.set_offline(false);
    sync_all(&[&phone, &laptop, &bob]).await;
    let seen = |message: &Message| bob.message(&dm, &message.id).unwrap().unwrap().seen_by;
    assert_eq!((seen(&one), seen(&two)), (1, 0));
    for client in [&phone, &laptop] {
        assert_eq!(client.conversation(&dm).unwrap().state, ConversationState::Active);
        assert_eq!(client.conversation(&dm).unwrap().unread, 1);
    }
}

/// Until something is so, for as long as somebody would wait.
async fn soon(what: impl Fn() -> bool) -> bool {
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        if what() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    false
}

/// On a slow line somebody's new picture takes its time, and so does the
/// history that an account's devices share.
#[tokio::test(flavor = "multi_thread")]
async fn messages_dont_wait_for_pictures_or_the_history() {
    let server = server("").await;
    let (line, alice, bob, dm) = alice_and_bob(&server).await;
    let has = |alice: &Client, text: &str| texts(alice, &dm).contains(&format!("bob: {text}"));
    let asked = |path: &str| line.take_asked().iter().any(|asked| asked.starts_with(path));

    let stream = alice.spawn_stream();
    line.hold("/v1/blobs/");
    bob.set_picture(Some(b"bob's picture"), "image/png").await.unwrap();
    assert!(soon(|| asked("/v1/blobs/")).await);
    bob.send_text(&dm, "how do I look?").await.unwrap();
    assert!(soon(|| has(&alice, "how do I look?")).await, "it waits for the picture");
    assert_eq!(alice.picture(&bob.account().user_id).unwrap(), None);
    line.let_go();
    assert!(soon(|| alice.picture(&bob.account().user_id).unwrap().is_some()).await);
    stream.abort();
    drop(alice);

    let config = ClientConfig { server_url: line.url.clone(), ..server.client_config("alice-laptop") };
    let alice = Client::open(config).await.unwrap();
    line.take_asked();
    line.hold("/v1/account/backup");
    let stream = alice.spawn_stream();
    bob.send_text(&dm, "are you there?").await.unwrap();
    assert!(soon(|| asked("/v1/account/backup")).await);
    bob.send_text(&dm, "hello?").await.unwrap();
    assert!(soon(|| has(&alice, "hello?")).await, "it waits for the history");
    line.let_go();
    stream.abort();
}

/// Nor does what's still to be sent when an app is left, or a notification.
#[tokio::test(flavor = "multi_thread")]
async fn pictures_and_the_history_are_not_waited_for_in_the_background() {
    let server = server("").await;
    let (line, alice, bob, dm) = alice_and_bob(&server).await;
    drop(alice);
    let config = || ClientConfig { server_url: line.url.clone(), ..server.client_config("alice-laptop") };
    let alice = Client::open(config()).await.unwrap();
    line.set_offline(true);
    alice.send_text(&dm, "see you there").await.unwrap();
    bob.set_picture(Some(b"bob's picture"), "image/png").await.unwrap();
    bob.send_text(&dm, "how do I look?").await.unwrap();
    line.set_offline(false);
    line.hold("/v1/blobs/");
    let sent = tokio::time::timeout(Duration::from_secs(5), alice.finish_sending()).await;
    assert!(sent.expect("it waits for the picture").unwrap());
    bob.sync().await.unwrap();
    assert!(texts(&bob, &dm).contains(&"alice: see you there".to_owned()));
    assert!(texts(&alice, &dm).contains(&"bob: how do I look?".to_owned()));
    drop(alice);

    // A notification waits for the picture, but not for long.
    let alice = Client::open(config()).await.unwrap();
    bob.send_text(&dm, "well?").await.unwrap();
    line.take_asked();
    tokio::time::timeout(Duration::from_secs(5), alice.sync_for_notifications()).await.expect("too long").unwrap();
    assert!(texts(&alice, &dm).contains(&"bob: well?".to_owned()));
    let asked = line.take_asked();
    assert!(asked.iter().any(|path| path.starts_with("/v1/blobs/")), "{asked:?}");
    line.let_go();
    alice.sync_for_notifications().await.unwrap();
    assert!(alice.picture(&bob.account().user_id).unwrap().is_some());
    let asked = [asked, line.take_asked()].concat();
    assert!(!asked.iter().any(|path| path.starts_with("/v1/account/backup")), "{asked:?}");
    // The app does that.
    alice.sync().await.unwrap();
    assert!(line.take_asked().iter().any(|path| path.starts_with("/v1/account/backup")));
}
