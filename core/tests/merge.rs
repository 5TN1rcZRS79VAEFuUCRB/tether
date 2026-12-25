mod common;

use common::{fake_livekit, server, sync_all, texts};
use tether_core::{Client, ConversationKind, ConversationState, Event};

fn dms(client: &Client) -> Vec<String> {
    client
        .conversations()
        .unwrap()
        .into_iter()
        .filter(|conversation| conversation.kind == ConversationKind::Dm)
        .map(|conversation| conversation.id)
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_conversation_with_someone_shows_as_one() {
    let livekit = fake_livekit().await;
    let server = server(&format!(
        "[livekit]\nws_url = \"wss://calls.example\"\napi_url = \"{livekit}\"\napi_key = \"key\"\napi_secret = \"{}\"\n",
        "s".repeat(32)
    ))
    .await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;

    // Each starts one before hearing of the other's (as a device with a
    // dead connection could).
    let first = alice.start_dm("bob").await.unwrap();
    let second = bob.start_dm("alice").await.unwrap();
    assert_ne!(first, second);
    alice.send_text(&first, "in the first").await.unwrap();
    bob.send_text(&second, "in the second").await.unwrap();
    sync_all(&[&alice, &bob]).await;
    for client in [&alice, &bob] {
        for id in [&first, &second] {
            if client.conversation(id).unwrap().state == ConversationState::Request {
                client.accept_request(id).unwrap();
            }
        }
    }
    sync_all(&[&alice, &bob]).await;

    // Both keep the same one, with everything in it.
    let (keep, merged) = if first < second { (&first, &second) } else { (&second, &first) };
    for client in [&alice, &bob] {
        assert_eq!(dms(client), std::slice::from_ref(keep));
        let mut shown = texts(client, keep);
        shown.sort();
        assert_eq!(shown, ["alice: in the first", "bob: in the second"]);
    }
    assert_eq!(bob.start_dm("alice").await.unwrap(), *keep, "starting a chat finds it");

    // An older app still writing in the merged one: it shows in the kept one.
    let mut events = alice.events();
    bob.send_text(merged, "from an older app").await.unwrap();
    alice.sync().await.unwrap();
    assert_eq!(texts(&alice, keep).last().unwrap(), "bob: from an older app");
    assert!(
        std::iter::from_fn(|| events.try_recv().ok())
            .any(|event| matches!(event, Event::Message { ref message, .. } if message.conversation_id == *keep)),
        "the app hears about it in the kept conversation"
    );

    // Its calls ring there, and joining uses the call's own group and key.
    let mut events = alice.events();
    let call = bob.start_call(merged, false).await.unwrap();
    alice.sync().await.unwrap();
    let rang = std::iter::from_fn(|| events.try_recv().ok()).find_map(|event| match event {
        Event::Ring { conversation_id, call_id, .. } => Some((conversation_id, call_id)),
        _ => None,
    });
    assert_eq!(rang, Some((keep.clone(), call.call_id.clone())));
    let joined = alice.join_call(keep, &call.call_id).await.unwrap();
    assert_eq!(joined.room, call.room);
    assert_eq!(joined.key, call.key, "the same media key as the caller");
    assert_eq!(alice.call_key(keep, &call.call_id).unwrap().0, call.key);
    alice.end_call(keep, &call.call_id, false).await.unwrap();
    let mut events = bob.events();
    bob.sync().await.unwrap();
    assert!(
        std::iter::from_fn(|| events.try_recv().ok())
            .any(|event| matches!(event, Event::CallEnded { ref call_id, .. } if *call_id == call.call_id)),
        "hanging up reaches the caller in the call's own group"
    );
}

/// A reaction in one of the two to a message in the other, all heard at once.
#[tokio::test(flavor = "multi_thread")]
async fn whats_said_in_one_about_the_other_counts() {
    let server = server("").await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let bobs_laptop = server.link(&bob, "laptop").await;
    sync_all(&[&alice, &bob, &bobs_laptop]).await;

    let mut chats = vec![alice.start_dm("bob").await.unwrap()];
    let hers = alice.send_text(&chats[0], "in the first").await.unwrap();
    chats.push(bob.start_dm("alice").await.unwrap());
    let his = bob.send_text(&chats[1], "in the second").await.unwrap();
    alice.sync().await.unwrap();
    // She's in both, he only in his.
    let shown = dms(&alice);
    assert_eq!(shown.len(), 1);
    for id in [&hers.id, &his.id] {
        alice.react(&shown[0], id, Some("👍")).await.unwrap();
    }
    alice.edit_message(&shown[0], &hers.id, "changed").await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(dms(&bob), shown);
    let messages = bob.messages(&shown[0], None, 50).unwrap();
    for message in messages.iter().filter(|message| message.id == hers.id || message.id == his.id) {
        assert_eq!(message.reactions.len(), 1, "{:?}", message.body);
    }
    let mut said = texts(&bob, &shown[0]);
    said.sort();
    assert_eq!(said, ["alice: changed", "bob: in the second"]);

    // A third, from a computer that hasn't heard of either: still one, with everything.
    chats.push(bobs_laptop.start_dm("alice").await.unwrap());
    bobs_laptop.send_text(&chats[2], "in the third").await.unwrap();
    sync_all(&[&alice, &bob, &bobs_laptop]).await;
    // What's written in any of them from now on shows in it too.
    for (number, id) in chats.iter().enumerate() {
        if number < 2 {
            bob.send_text(id, &format!("later in {number}")).await.unwrap();
        } else {
            bobs_laptop.send_text(id, &format!("later in {number}")).await.unwrap();
        }
    }
    sync_all(&[&alice, &bob, &bobs_laptop]).await;
    let shown = dms(&alice);
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0], *chats.iter().min().unwrap());
    let said = texts(&alice, &shown[0]);
    for text in ["bob: in the third", "bob: later in 0", "bob: later in 1", "bob: later in 2"] {
        assert!(said.iter().any(|one| one == text), "{text} in {said:?}");
    }
}
