//! Reactions, replies, read receipts and typing between real clients.

mod common;

use std::time::Duration;

use common::{server, sync_all};
use tether_core::{Client, ConversationState, Event, Reaction};

async fn wait_for(client: &Client, mut test: impl FnMut(&Event) -> bool) {
    let mut events = client.events();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(event) = events.recv().await
                && test(&event)
            {
                return;
            }
        }
    })
    .await
    .expect("the event never came");
}

#[tokio::test(flavor = "multi_thread")]
async fn reactions_replies_and_read_receipts() {
    let server = server("").await;
    let ana = server.register("ana", "laptop").await;
    let ben = server.register("ben", "phone").await;
    let ben_laptop = server.link(&ben, "laptop").await;

    let dm = ana.start_dm("ben").await.unwrap();
    let hello = ana.send_text(&dm, "hello").await.unwrap();
    sync_all(&[&ana, &ben, &ben_laptop]).await;
    ben.accept_request(&dm).unwrap();

    // Reactions: one per person, replaced by the next, then taken back.
    ben.react(&dm, &hello.id, Some("👍")).await.unwrap();
    ana.sync().await.unwrap();
    let reactions = |client: &Client| client.messages(&dm, None, 10).unwrap()[0].reactions.clone();
    let one = |name: &str, mine| [Reaction { emoji: "👍".into(), count: 1, names: vec![name.into()], mine }];
    assert_eq!(reactions(&ana), one("ben", false));
    assert_eq!(reactions(&ben), one("You", true));
    ana.react(&dm, &hello.id, Some("👍")).await.unwrap();
    ben.react(&dm, &hello.id, Some("❤️")).await.unwrap();
    sync_all(&[&ana, &ben, &ben_laptop]).await;
    for client in [&ana, &ben, &ben_laptop] {
        let mut emoji: Vec<(String, u32)> =
            reactions(client).into_iter().map(|reaction| (reaction.emoji, reaction.count)).collect();
        emoji.sort();
        assert_eq!(emoji, [("❤️".to_owned(), 1), ("👍".to_owned(), 1)]);
    }
    ben.react(&dm, &hello.id, None).await.unwrap();
    ana.sync().await.unwrap();
    assert_eq!(reactions(&ana), one("You", true));
    assert_eq!(reactions(&ben), one("ana", false));
    assert!(ana.react(&dm, &hello.id, Some("not an emoji")).await.is_err());

    // Replies carry what they answer.
    ben.send_reply(&dm, "hi ana", Some(&hello.id)).await.unwrap();
    sync_all(&[&ana, &ben, &ben_laptop]).await;
    let reply = ana.messages(&dm, None, 10).unwrap().pop().unwrap();
    let quote = reply.reply.expect("a reply");
    assert_eq!((quote.sender_username.as_str(), quote.preview.as_str()), ("You", "hello"));
    let quote = ben_laptop.messages(&dm, None, 10).unwrap().pop().unwrap().reply.unwrap();
    assert_eq!(quote.sender_username, "ana");

    // Read receipts: Ana's message shows as seen once Ben has read it, and
    // his laptop stops counting it as unread.
    let question = ana.send_text(&dm, "coffee?").await.unwrap();
    sync_all(&[&ben, &ben_laptop]).await;
    // Accepting on the phone read "hello" everywhere.
    assert_eq!(ben_laptop.conversation(&dm).unwrap().unread, 1, "coffee?");
    let seen = |client: &Client, id: &str| {
        client.messages(&dm, None, 20).unwrap().into_iter().find(|message| message.id == id).unwrap().seen_by
    };
    assert_eq!(seen(&ana, &question.id), 0);
    ben.mark_read(&dm).unwrap();
    ben.send_read_receipt(&dm).await.unwrap();
    ben.send_read_receipt(&dm).await.unwrap(); // nothing new: sends nothing
    sync_all(&[&ana, &ben_laptop]).await;
    assert_eq!(seen(&ana, &question.id), 1);
    assert_eq!(seen(&ana, &hello.id), 1);
    // Who saw it, to show their picture.
    let readers =
        ana.messages(&dm, None, 20).unwrap().into_iter().find(|message| message.id == question.id).unwrap().readers;
    assert_eq!(readers.iter().map(|reader| reader.username.as_str()).collect::<Vec<_>>(), ["ben"]);
    assert_eq!(ben_laptop.conversation(&dm).unwrap().unread, 0);
    // Ben's own messages aren't "seen" by his own reading.
    let ben_reply = ben.messages(&dm, None, 20).unwrap().into_iter().find(|message| message.outgoing).unwrap();
    assert_eq!(ben_reply.seen_by, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn typing_reaches_connected_devices_only_while_it_lasts() {
    let server = server("").await;
    let ana = server.register("ana", "laptop").await;
    let ben = server.register("ben", "phone").await;
    let dm = ana.start_dm("ben").await.unwrap();
    ana.send_text(&dm, "hello").await.unwrap();
    sync_all(&[&ana, &ben]).await;
    ben.accept_request(&dm).unwrap();

    let _stream = ana.spawn_stream();
    tokio::time::sleep(Duration::from_millis(500)).await;

    let typing = wait_for(&ana, |event| matches!(event, Event::Typing { .. }));
    let (_, sent) = tokio::join!(typing, ben.set_typing(&dm, true));
    sent.unwrap();
    assert_eq!(ana.typing(&dm), ["ben"]);

    // A message ends it.
    let typing = wait_for(&ana, |event| matches!(event, Event::Typing { .. }));
    let (_, sent) = tokio::join!(typing, ben.send_text(&dm, "on my way"));
    sent.unwrap();
    assert!(ana.typing(&dm).is_empty());

    // Saying it again within a few seconds sends nothing; "stopped" clears it.
    ben.set_typing(&dm, true).await.unwrap();
    wait_for(&ana, |event| matches!(event, Event::Typing { .. })).await;
    ben.set_typing(&dm, true).await.unwrap();
    let typing = wait_for(&ana, |event| matches!(event, Event::Typing { .. }));
    let (_, sent) = tokio::join!(typing, ben.set_typing(&dm, false));
    sent.unwrap();
    assert!(ana.typing(&dm).is_empty());

    // Without "stopped", it runs out by itself.
    ben.set_typing(&dm, true).await.unwrap();
    wait_for(&ana, |event| matches!(event, Event::Typing { .. })).await;
    assert_eq!(ana.typing(&dm), ["ben"]);
    wait_for(&ana, |event| matches!(event, Event::Typing { .. })).await;
    assert!(ana.typing(&dm).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn accepting_on_one_device_accepts_on_all() {
    let server = server("").await;
    let laptop = server.register("alice", "laptop").await;
    let phone = server.link(&laptop, "phone").await;
    let bob = server.register("bob", "laptop").await;
    for client in [&laptop, &phone, &bob] {
        client.sync().await.unwrap();
    }
    let dm = bob.start_dm("alice").await.unwrap();
    bob.send_text(&dm, "hi").await.unwrap();
    laptop.sync().await.unwrap();
    phone.sync().await.unwrap();
    assert_eq!(phone.conversation(&dm).unwrap().state, ConversationState::Request);

    laptop.accept_request(&dm).unwrap();
    laptop.sync().await.unwrap();
    phone.sync().await.unwrap();
    assert_eq!(phone.conversation(&dm).unwrap().state, ConversationState::Active, "accepted on the phone too");
}
