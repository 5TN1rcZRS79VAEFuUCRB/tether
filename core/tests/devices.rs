//! The account's devices: listing them, removing one, signing out.

mod common;

use std::time::Duration;

use common::{server, sync_all, texts};
use tether_core::{Client, Error, Event};

async fn told(events: &mut tokio::sync::broadcast::Receiver<Event>, what: impl Fn(&Event) -> bool) {
    tokio::time::timeout(Duration::from_secs(10), async { while !what(&events.recv().await.unwrap()) {} })
        .await
        .expect("never told");
}

/// A lost phone is removed on the laptop: the phone is told at once and for
/// good, gets nothing any more, and the conversations go on without it.
#[tokio::test(flavor = "multi_thread")]
async fn a_lost_device_is_removed() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let phone = server.link(&alice, "phone").await;
    let bob = server.register("bob", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    alice.send_text(&dm, "hello").await.unwrap();
    sync_all(&[&alice, &phone, &bob]).await;
    bob.accept_request(&dm).unwrap();
    sync_all(&[&alice, &phone, &bob]).await;
    assert_eq!(texts(&phone, &dm), ["alice: hello"]);

    let devices = alice.devices().await.unwrap();
    let names: Vec<_> = devices.iter().map(|device| (device.name.as_str(), device.current)).collect();
    assert_eq!(names, [("laptop", true), ("phone", false)]);
    assert!(devices.iter().all(|device| device.platform == "cli" && device.last_used >= device.added_at));

    let mut events = phone.events();
    let connection = phone.spawn_stream();
    // It's connected: this comes by itself.
    bob.send_text(&dm, "are you there?").await.unwrap();
    told(&mut events, |event| matches!(event, Event::Message { .. })).await;
    alice.sync().await.unwrap();
    assert!(!phone.signed_out());

    assert!(alice.remove_device(&alice.account().device_id).await.is_err(), "removed itself");
    assert!(bob.remove_device(&devices[1].id).await.is_err(), "removed someone else's");
    alice.remove_device(&devices[1].id).await.unwrap();
    told(&mut events, |event| *event == Event::SignedOut).await;
    assert!(phone.signed_out());
    assert_eq!(alice.devices().await.unwrap().len(), 1);
    // Removed twice (from two places) isn't there any more.
    assert_eq!(alice.remove_device(&devices[1].id).await.unwrap_err().code(), Some("unknown_device"));

    sync_all(&[&alice, &bob]).await;
    sync_all(&[&alice, &bob]).await;
    bob.send_text(&dm, "is this just you?").await.unwrap();
    alice.send_text(&dm, "just me").await.unwrap();
    sync_all(&[&alice, &bob]).await;
    assert_eq!(texts(&alice, &dm)[2..], ["bob: is this just you?", "alice: just me"]);
    assert_eq!(texts(&bob, &dm), texts(&alice, &dm));
    assert!(phone.sync().await.is_err());
    assert!(phone.send_text(&dm, "still me").await.is_err());
    assert_eq!(texts(&phone, &dm)[0], "alice: hello");

    // The next start knows without asking.
    connection.abort();
    let _ = connection.await;
    drop(events);
    drop(phone);
    let phone = Client::open(server.client_config("alice-phone")).await.unwrap();
    assert!(phone.signed_out());

    // Bob's side doesn't have the phone in the conversation any more: a new
    // one can be linked, and is.
    let tablet = server.link(&alice, "tablet").await;
    sync_all(&[&alice, &bob, &tablet]).await;
    sync_all(&[&alice, &bob, &tablet]).await;
    bob.send_text(&dm, "hi tablet").await.unwrap();
    sync_all(&[&alice, &bob, &tablet]).await;
    assert_eq!(texts(&tablet, &dm).last().unwrap(), "bob: hi tablet");
}

/// Signing out leaves the other devices everything; the last one only goes
/// when the account can be got back.
#[tokio::test(flavor = "multi_thread")]
async fn signing_out_never_loses_the_account() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let phone = server.link(&alice, "phone").await;
    let bob = server.register("bob", "phone").await;
    let dm = phone.start_dm("bob").await.unwrap();
    phone.send_text(&dm, "from the phone").await.unwrap();
    sync_all(&[&alice, &phone, &bob]).await;
    bob.accept_request(&dm).unwrap();

    phone.sign_out().await.unwrap();
    assert!(phone.sync().await.is_err());
    assert_eq!(alice.devices().await.unwrap().len(), 1);
    alice.sync().await.unwrap();
    assert_eq!(texts(&alice, &dm), ["alice: from the phone"]);

    let refused = alice.sign_out().await.unwrap_err();
    assert!(matches!(&refused, Error::Invalid(why) if why.contains("recovery key")), "{refused}");
    alice.sync().await.unwrap();
    let key = alice.set_up_recovery().await.unwrap();
    alice.send_text(&dm, "the last word").await.unwrap();
    alice.sign_out().await.unwrap();
    drop(alice);

    let again = Client::recover(server.client_config("alice-again"), "alice", &key, "again", "cli").await.unwrap();
    assert_eq!(texts(&again, &dm), ["alice: from the phone", "alice: the last word"]);
    sync_all(&[&bob, &again]).await;
    sync_all(&[&bob, &again]).await;
    bob.send_text(&dm, "you're back").await.unwrap();
    again.sync().await.unwrap();
    assert_eq!(texts(&again, &dm).last().unwrap(), "bob: you're back");
}

/// Your other devices would add this one back, if they weren't out as well.
#[tokio::test(flavor = "multi_thread")]
async fn leaving_a_group_counts_for_all_your_devices() {
    let server = server("").await;
    let phone = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let laptop = server.link(&phone, "laptop").await;
    let group = phone.create_group("Trip", &["bob".into()]).await.unwrap();
    sync_all(&[&phone, &bob, &laptop]).await;
    laptop.send_text(&group, "from the laptop").await.unwrap();

    phone.leave(&group).await.unwrap();
    sync_all(&[&bob, &laptop, &phone]).await;
    drop(laptop);
    let laptop = tether_core::Client::open(server.client_config("alice-laptop")).await.unwrap();
    sync_all(&[&laptop, &bob, &phone, &laptop]).await;
    for client in [&phone, &laptop] {
        assert_eq!(client.conversation(&group).unwrap().state, tether_core::ConversationState::Left);
    }
    assert!(bob.conversation(&group).unwrap().members.is_empty());

    bob.add_members(&group, &["alice".into()]).await.unwrap();
    bob.send_text(&group, "both of you").await.unwrap();
    sync_all(&[&phone, &laptop]).await;
    for client in [&phone, &laptop] {
        assert_eq!(client.messages(&group, None, 1).unwrap()[0].sender_username, "bob");
        assert_eq!(client.conversation(&group).unwrap().state, tether_core::ConversationState::Active);
    }
}

/// Whom you talk to on one device, the others don't ask about.
#[tokio::test(flavor = "multi_thread")]
async fn your_devices_agree_on_whom_you_know() {
    let server = server("").await;
    let phone = server.register("alice", "phone").await;
    let laptop = server.link(&phone, "laptop").await;
    let bob = server.register("bob", "phone").await;
    let carol = server.register("carol", "phone").await;
    let dave = server.register("dave", "phone").await;
    let states = || {
        let of = |client: &Client| -> Vec<_> {
            let mut chats: Vec<_> =
                client.conversations().unwrap().into_iter().map(|chat| (chat.title, chat.state)).collect();
            chats.sort_by(|(one, _), (other, _)| one.cmp(other));
            chats
        };
        assert_eq!(of(&phone), of(&laptop));
        of(&phone)
    };
    use tether_core::ConversationState::{Active, Request};

    // Bob is asked first; Carol asks, and gets no answer yet.
    phone.start_dm("bob").await.unwrap();
    carol.start_dm("alice").await.unwrap();
    let group = carol.create_group("Trip", &["alice".into(), "dave".into()]).await.unwrap();
    sync_all(&[&phone, &laptop]).await;
    sync_all(&[&phone, &laptop]).await;
    let expected = [("Trip".to_owned(), Request), ("bob".to_owned(), Active), ("carol".to_owned(), Request)];
    assert_eq!(states(), expected);

    // Someone Alice knows brings her into another one.
    bob.create_group("Bob's", &["alice".into()]).await.unwrap();
    // And it turns out she knows someone in Carol's.
    laptop.start_dm("dave").await.unwrap();
    sync_all(&[&phone, &laptop, &dave]).await;
    sync_all(&[&phone, &laptop]).await;
    let expected = [
        ("Bob's".to_owned(), Active),
        ("Trip".to_owned(), Active),
        ("bob".to_owned(), Active),
        ("carol".to_owned(), Request),
        ("dave".to_owned(), Active),
    ];
    assert_eq!(states(), expected);

    // A device that comes later knows the same.
    let tablet = server.link(&phone, "tablet").await;
    sync_all(&[&phone, &laptop, &tablet]).await;
    sync_all(&[&phone, &laptop, &tablet]).await;
    let mut there: Vec<_> = tablet.conversations().unwrap().into_iter().map(|chat| (chat.title, chat.state)).collect();
    there.sort_by(|(one, _), (other, _)| one.cmp(other));
    assert_eq!(there, expected);
    assert_eq!(tablet.conversation(&group).unwrap().state, Active);
}

/// Someone Alice knows lets a stranger's group in. Reading it on one device
/// isn't accepting the stranger on another, which hears of both at once.
#[tokio::test(flavor = "multi_thread")]
async fn reading_a_group_accepts_no_strangers_in_it() {
    let server = server("").await;
    let phone = server.register("alice", "phone").await;
    let laptop = server.link(&phone, "laptop").await;
    let carol = server.register("carol", "phone").await;
    let dave = server.register("dave", "phone").await;
    let request = carol.start_dm("alice").await.unwrap();
    let group = carol.create_group("Trip", &["alice".into(), "dave".into()]).await.unwrap();
    sync_all(&[&phone, &laptop, &dave]).await;
    // The phone is off meanwhile.
    laptop.start_dm("dave").await.unwrap();
    laptop.sync().await.unwrap();
    carol.send_text(&group, "hello all").await.unwrap();
    laptop.sync().await.unwrap();
    laptop.mark_read(&group).unwrap();
    laptop.send_read_receipt(&group).await.unwrap();
    sync_all(&[&phone, &laptop]).await;
    sync_all(&[&phone, &laptop]).await;
    use tether_core::ConversationState::{Active, Request};
    for client in [&phone, &laptop] {
        assert_eq!(client.conversation(&group).unwrap().state, Active);
        assert_eq!(client.conversation(&request).unwrap().state, Request);
        let known = client.person(&carol.account().user_id).is_ok_and(|person| person.contact);
        assert!(!known, "Alice never accepted Carol");
    }
}
