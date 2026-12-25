mod common;

use common::{server, sync_all, texts};
use tether_core::{Client, ConversationState, Error};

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
