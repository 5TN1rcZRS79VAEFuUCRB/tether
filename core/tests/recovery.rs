mod common;

use common::{BadConnection, Lost, notices, server, sync_all, texts};
use tether_core::{Client, ConversationState, Error, MessageBody};

/// Every device lost: the recovery key restores the account on a new one,
/// with its history, and the people in its conversations add it back.
#[tokio::test(flavor = "multi_thread")]
async fn a_recovery_key_restores_the_account() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let phone = server.link(&alice, "phone").await;
    let bob = server.register("bob", "phone").await;
    let carol = server.register("carol", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    alice.send_text(&dm, "before losing everything").await.unwrap();
    let group = alice.create_group("Trio", &["bob".into(), "carol".into()]).await.unwrap();
    sync_all(&[&alice, &phone, &bob, &carol]).await;
    bob.accept_request(&dm).unwrap();
    bob.send_text(&dm, "noted").await.unwrap();
    carol.send_text(&group, "hi all").await.unwrap();
    sync_all(&[&alice, &phone, &bob, &carol]).await;

    assert!(!alice.recovery_enabled().await.unwrap());
    let key = alice.set_up_recovery().await.unwrap();
    assert!(alice.recovery_enabled().await.unwrap());
    assert_eq!(key.len(), 39);

    // Wrong guesses get one answer and change nothing.
    let other_key = alice.set_up_recovery().await.unwrap();
    for (username, key) in [("alice", key.as_str()), ("bob", other_key.as_str()), ("nobody", other_key.as_str())] {
        let error = Client::recover(server.client_config(&format!("wrong-{username}")), username, key, "x", "cli")
            .await
            .expect_err("refused");
        assert!(matches!(error, Error::Server { status: 403, .. }), "{username}: {error}");
    }
    let key = other_key; // The newer key replaced the first.
    alice.sync().await.unwrap();

    let tablet = Client::recover(server.client_config("alice-tablet"), "@Alice", &key, "tablet", "cli").await.unwrap();
    assert_eq!(tablet.account().username, "alice");
    // The history came back from the backup.
    assert_eq!(texts(&tablet, &dm), ["alice: before losing everything", "bob: noted"]);
    assert_eq!(texts(&tablet, &group), ["carol: hi all"]);
    // The old devices are signed out.
    for old in [&alice, &phone] {
        assert!(old.sync().await.is_err(), "an old device still works");
    }

    // Bob and Carol add the new device back, and it can talk again.
    sync_all(&[&bob, &carol, &tablet]).await;
    sync_all(&[&bob, &carol, &tablet]).await;
    tablet.send_text(&dm, "back again").await.unwrap();
    tablet.send_text(&group, "me too").await.unwrap();
    bob.send_text(&dm, "welcome back").await.unwrap();
    sync_all(&[&bob, &carol, &tablet]).await;
    assert_eq!(texts(&bob, &dm)[2..], ["alice: back again", "bob: welcome back"]);
    assert_eq!(texts(&carol, &group).last().unwrap(), "alice: me too");
    assert_eq!(texts(&tablet, &dm).last().unwrap(), "bob: welcome back");

    // Turned off, the key no longer works.
    tablet.turn_off_recovery().await.unwrap();
    assert!(!tablet.recovery_enabled().await.unwrap());
    assert!(Client::recover(server.client_config("alice-again"), "alice", &key, "again", "cli").await.is_err());
}

/// Alice's device lets Carol's new one back into a group. That's not
/// accepting Carol, on any of Alice's devices.
#[tokio::test(flavor = "multi_thread")]
async fn letting_someone_back_in_isnt_accepting_them() {
    let server = server("").await;
    let phone = server.register("alice", "phone").await;
    let laptop = server.link(&phone, "laptop").await;
    let bob = server.register("bob", "phone").await;
    let carol = server.register("carol", "phone").await;
    phone.start_dm("bob").await.unwrap();
    sync_all(&[&phone, &laptop, &bob]).await;
    let group = bob.create_group("Trip", &["alice".into(), "carol".into()]).await.unwrap();
    sync_all(&[&phone, &laptop, &carol, &bob]).await;
    carol.accept_request(&group).unwrap();
    let request = carol.start_dm("alice").await.unwrap();
    carol.send_text(&request, "may I?").await.unwrap();
    sync_all(&[&phone, &laptop, &carol, &bob]).await;
    let id = carol.account().user_id.clone();
    let known = |client: &Client| client.person(&id).is_ok_and(|person| person.contact);
    for client in [&phone, &laptop] {
        assert_eq!(client.conversation(&group).unwrap().state, ConversationState::Active);
        assert_eq!(client.conversation(&request).unwrap().state, ConversationState::Request);
        assert!(!known(client));
    }

    let key = carol.set_up_recovery().await.unwrap();
    carol.sync().await.unwrap();
    let again = Client::recover(server.client_config("carol-new"), "carol", &key, "new", "cli").await.unwrap();
    for _ in 0..3 {
        // The laptop is the first to hear of it.
        sync_all(&[&laptop, &phone, &bob, &again]).await;
    }
    again.send_text(&group, "back").await.unwrap();
    sync_all(&[&laptop, &phone]).await;
    for client in [&phone, &laptop] {
        assert_eq!(texts(client, &group), ["carol: back"]);
        assert!(!known(client), "Alice never accepted Carol");
    }
}

/// Whoever restores their account hasn't left anything, so nobody reads that
/// they did, also if it takes a while until their new device is let in. Only
/// when they leave, are taken out or delete their account.
#[tokio::test(flavor = "multi_thread")]
async fn being_back_on_a_new_phone_is_no_news() {
    let server = server("").await;
    let (line, other) = (BadConnection::to(&server).await, BadConnection::to(&server).await);
    let alice = server.register("alice", "phone").await;
    let bob = server.register_over(&line, "bob", "phone").await;
    let desk = server.link(&bob, "desk").await;
    let carol = server.register_over(&other, "carol", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    alice.send_text(&dm, "hi").await.unwrap();
    let group = alice.create_group("Trio", &["bob".into(), "carol".into()]).await.unwrap();
    sync_all(&[&alice, &bob, &desk, &carol]).await;
    for chat in [&dm, &group] {
        bob.accept_request(chat).unwrap();
    }
    carol.accept_request(&group).unwrap();
    sync_all(&[&alice, &bob, &desk, &carol]).await;

    let key = alice.set_up_recovery().await.unwrap();
    let again = Client::recover(server.client_config("alice-new"), "alice", &key, "new", "cli").await.unwrap();
    // Bob's phone takes the old one out, but can't let the new one in yet, nor
    // can Carol's.
    for line in [&line, &line, &other] {
        line.lose_next("/claim", Lost::Request);
    }
    let _ = bob.sync().await;
    let _ = carol.sync().await;
    assert!(line.all_lost() && other.all_lost());
    for client in [&bob, &carol] {
        assert!(client.conversation(&group).unwrap().members.iter().all(|person| person.username != "alice"));
    }
    let none: [&str; 0] = [];
    let news = |client: &Client, chat: &str| {
        let mut all = notices(client, chat);
        all.retain(|text| text.ends_with("left.") || text.ends_with("joined."));
        all
    };
    for (client, chat) in [(&bob, &dm), (&bob, &group), (&carol, &group)] {
        assert_eq!(news(client, chat), none);
    }
    for _ in 0..3 {
        sync_all(&[&desk, &bob, &carol, &again]).await;
    }
    again.send_text(&group, "new phone").await.unwrap();
    again.send_text(&dm, "it's me").await.unwrap();
    sync_all(&[&desk, &bob, &carol]).await;
    for client in [&bob, &desk] {
        assert_eq!(texts(client, &dm), ["alice: hi", "alice: it's me"]);
        assert_eq!(news(client, &dm), none);
    }
    for client in [&bob, &desk, &carol] {
        assert_eq!(texts(client, &group), ["alice: new phone"]);
        assert_eq!(news(client, &group), none);
    }

    again.leave(&group).await.unwrap();
    sync_all(&[&bob, &desk, &carol]).await;
    bob.add_members(&group, &["alice".into()]).await.unwrap();
    bob.remove_member(&group, &again.account().user_id).await.unwrap();
    let told = ["alice left.", "alice joined.", "alice left."];
    assert_eq!(news(&bob, &group), told);
    sync_all(&[&again, &desk, &carol]).await;
    again.delete_account("alice").await.unwrap();
    sync_all(&[&bob, &desk, &carol]).await;
    for client in [&bob, &desk, &carol] {
        assert_eq!(news(client, &group), told);
    }
    for client in [&bob, &desk] {
        assert_eq!(news(client, &dm), ["alice left."]);
    }
}

/// What was said and done since the whole backup is saved when the app is
/// left: even if it's deleted right then, all of it comes back.
#[tokio::test(flavor = "multi_thread")]
async fn what_was_said_last_comes_back_too() {
    let server = server("").await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    let plan = alice.send_text(&dm, "friday?").await.unwrap();
    let typo = alice.send_text(&dm, "see yuo").await.unwrap();
    sync_all(&[&alice, &bob]).await;
    bob.accept_request(&dm).unwrap();
    let key = alice.set_up_recovery().await.unwrap();
    assert!(!alice.anything_to_send().unwrap(), "all of it is backed up");

    let reply = bob.send_text(&dm, "sure, when?").await.unwrap();
    alice.sync_messages().await.unwrap();
    assert!(alice.anything_to_send().unwrap(), "that isn't backed up yet");
    assert!(alice.finish_sending().await.unwrap());
    assert!(!alice.anything_to_send().unwrap());
    alice.edit_message(&dm, &typo.id, "see you").await.unwrap();
    alice.react(&dm, &reply.id, Some("🎉")).await.unwrap();
    alice.delete_message(&dm, &plan.id).await.unwrap();
    let group = alice.create_group("Friday", &["bob".into()]).await.unwrap();
    alice.send_text(&group, "who else?").await.unwrap();
    alice.send_text(&dm, "at eight").await.unwrap();
    assert!(alice.finish_sending().await.unwrap());
    assert!(!alice.anything_to_send().unwrap());

    let again = Client::recover(server.client_config("alice-new"), "alice", &key, "new", "cli").await.unwrap();
    assert_eq!(texts(&again, &dm), ["alice: see you", "bob: sure, when?", "alice: at eight"]);
    assert_eq!(texts(&again, &group), ["alice: who else?"]);
    assert_eq!(again.conversation(&group).unwrap().title, "Friday");
    assert_eq!(again.message(&dm, &reply.id).unwrap().unwrap().reactions[0].emoji, "🎉");
    let deleted = again.message(&dm, &plan.id).unwrap().unwrap();
    assert!(matches!(deleted.body, MessageBody::Deleted), "{:?}", deleted.body);
}

/// What was deleted since isn't brought back by a small backup from before
/// the whole one.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_small_backup_brings_nothing_back() {
    let server = server("").await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let key = alice.set_up_recovery().await.unwrap();
    let group = alice.create_group("Surprise", &["bob".into()]).await.unwrap();
    alice.send_text(&group, "he mustn't know").await.unwrap();
    alice.finish_sending().await.unwrap();
    alice.leave(&group).await.unwrap();
    sync_all(&[&bob, &alice]).await;
    alice.forget(&group).unwrap();
    alice.share_history_now(true).await.unwrap();

    let again = Client::recover(server.client_config("alice-new"), "alice", &key, "new", "cli").await.unwrap();
    assert!(texts(&again, &group).is_empty());
}
