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
