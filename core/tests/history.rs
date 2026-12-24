mod common;

use common::{server, sync_all};
use tether_core::{Client, ConversationState, MessageBody};

fn texts(client: &Client, conversation: &str) -> Vec<String> {
    client
        .messages(conversation, None, 500)
        .unwrap()
        .into_iter()
        .filter_map(|message| match message.body {
            MessageBody::Text { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

/// A newly linked device starts with the conversations so far, then carries
/// on in them.
#[tokio::test(flavor = "multi_thread")]
async fn linked_devices_get_the_history() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let carol = server.register("carol", "phone").await;
    let bob_id = bob.account().user_id.clone();

    let dm = alice.start_dm("bob").await.unwrap();
    alice.send_text(&dm, "hi bob").await.unwrap();
    bob.sync().await.unwrap();
    bob.accept_request(&dm).unwrap();
    let reply = bob.send_text(&dm, "hi alice").await.unwrap();
    alice.sync().await.unwrap();
    alice.react(&dm, &reply.id, Some("👍")).await.unwrap();
    let picture = b"bob's face".to_vec();
    bob.set_picture(Some(&picture), "image/png").await.unwrap();
    alice.sync().await.unwrap();
    assert_eq!(alice.picture(&bob_id).unwrap().as_deref(), Some(picture.as_slice()));

    let group = alice.create_group("pals", &["bob".into(), "carol".into()]).await.unwrap();
    sync_all(&[&alice, &bob, &carol]).await;
    carol.accept_request(&group).unwrap();
    carol.send_text(&group, "hello pals").await.unwrap();
    sync_all(&[&alice, &bob, &carol]).await;

    // Linking brings it all over.
    let phone = server.link(&alice, "phone").await;
    assert_eq!(texts(&phone, &dm), vec!["hi bob", "hi alice"]);
    assert_eq!(texts(&phone, &group), vec!["hello pals"]);
    let on_phone = phone.messages(&dm, None, 10).unwrap();
    assert_eq!(on_phone[1].reactions.len(), 1, "the reaction came too");
    assert_eq!(phone.picture(&bob_id).unwrap().as_deref(), Some(picture.as_slice()), "and bob's picture");
    let names: Vec<String> = phone.conversations().unwrap().into_iter().map(|c| c.title).collect();
    assert!(names.contains(&"pals".to_string()) && names.contains(&"bob".to_string()), "{names:?}");

    // Before it's in them, starting a conversation with bob finds the old
    // one rather than making a second, and sending there says to wait.
    assert_eq!(phone.start_dm("bob").await.unwrap(), dm);
    let early = phone.send_text(&dm, "too soon").await.unwrap_err().to_string();
    assert!(early.contains("isn't in this conversation yet"), "{early}");

    // The laptop adds the phone to both conversations; it carries on there.
    sync_all(&[&alice, &phone, &bob, &carol]).await;
    phone.send_text(&dm, "from my phone").await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(texts(&bob, &dm).last().unwrap(), "from my phone");
    bob.send_text(&group, "and in the group").await.unwrap();
    phone.sync().await.unwrap();
    assert_eq!(texts(&phone, &group), vec!["hello pals", "and in the group"]);
    // Nothing doubled up when the conversations joined.
    assert_eq!(texts(&phone, &dm), vec!["hi bob", "hi alice", "from my phone"]);
}

/// A request nobody answered yet is still one on a device linked later, and
/// accepting it there counts on them all.
#[tokio::test(flavor = "multi_thread")]
async fn requests_stay_requests_on_a_linked_device() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    alice.send_text(&dm, "hi, it's me").await.unwrap();
    bob.sync().await.unwrap();
    let state = |client: &Client| client.conversation(&dm).unwrap().state;
    assert_eq!(state(&bob), ConversationState::Request);

    let tablet = server.link(&bob, "tablet").await;
    sync_all(&[&bob, &tablet, &alice]).await;
    sync_all(&[&bob, &tablet, &alice]).await;
    assert_eq!(state(&tablet), ConversationState::Request);
    assert_eq!(texts(&tablet, &dm), vec!["hi, it's me"]);

    tablet.accept_request(&dm).unwrap();
    sync_all(&[&tablet, &bob, &alice]).await;
    assert_eq!(state(&tablet), ConversationState::Active);
    assert_eq!(state(&bob), ConversationState::Active, "accepted on the tablet, so on the phone too");
    tablet.send_text(&dm, "hello!").await.unwrap();
    alice.sync().await.unwrap();
    assert_eq!(texts(&alice, &dm), vec!["hi, it's me", "hello!"]);
}
