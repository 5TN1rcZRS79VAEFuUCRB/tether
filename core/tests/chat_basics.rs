//! Reactions, replies, read receipts and typing between real clients.

mod common;

use std::time::Duration;

use common::{server, sync_all};
use tether_core::{Client, Content, ConversationState, Event, MessageBody, NewFile, Reaction};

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
    let one =
        |name: &str, mine| [Reaction { emoji: "👍".into(), custom: None, count: 1, names: vec![name.into()], mine }];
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

    // An app that shows what's sent before it's stored has said which message it'll be.
    let id = "0123456789abcdef0123456789abcdef";
    let named = ben.send_as(Some(id), &dm, "there already", None).await.unwrap();
    assert_eq!(named.id, id);
    sync_all(&[&ana, &ben, &ben_laptop]).await;
    for client in [&ana, &ben, &ben_laptop] {
        let last = client.messages(&dm, None, 10).unwrap().pop().unwrap();
        assert_eq!((last.id.as_str(), last.preview().as_str()), (id, "there already"));
    }
    for taken in [id, "", "0123456789ABCDEF0123456789ABCDEF", "0123456789abcdef0123456789abcde"] {
        assert!(ben.send_as(Some(taken), &dm, "not this one", None).await.is_err(), "{taken}");
    }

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
    server.hears(&ana).await;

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
    let typing = wait_for(&ana, |event| matches!(event, Event::Typing { .. }));
    let (_, sent) = tokio::join!(typing, ben.set_typing(&dm, true));
    sent.unwrap();
    ben.set_typing(&dm, true).await.unwrap();
    let typing = wait_for(&ana, |event| matches!(event, Event::Typing { .. }));
    let (_, sent) = tokio::join!(typing, ben.set_typing(&dm, false));
    sent.unwrap();
    assert!(ana.typing(&dm).is_empty());

    // That's said before what was written is here. Until then it's as if they still were.
    let typing = wait_for(&ana, |event| matches!(event, Event::Typing { .. }));
    let (_, sent) = tokio::join!(typing, ben.set_typing(&dm, true));
    sent.unwrap();
    let over = async {
        wait_for(&ana, |event| matches!(event, Event::Typing { .. })).await;
        ana.messages(&dm, None, 1).unwrap().pop().unwrap().preview()
    };
    let sends = async {
        ben.set_typing(&dm, false).await.unwrap();
        ben.send_text(&dm, "here now").await.unwrap();
    };
    assert_eq!(tokio::join!(over, sends).0, "here now");
    assert!(ana.typing(&dm).is_empty());

    // Without "stopped", it runs out by itself.
    let typing = wait_for(&ana, |event| matches!(event, Event::Typing { .. }));
    let (_, sent) = tokio::join!(typing, ben.set_typing(&dm, true));
    sent.unwrap();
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

#[tokio::test(flavor = "multi_thread")]
async fn pictures_and_recordings_answer_messages_too() {
    let server = server("").await;
    let ana = server.register("ana", "phone").await;
    let ben = server.register("ben", "phone").await;
    let dm = ana.start_dm("ben").await.unwrap();
    let question = ana.send_text(&dm, "how's the view?").await.unwrap();
    ben.sync().await.unwrap();
    ben.accept_request(&dm).unwrap();

    let photo =
        |name: &str| NewFile { name: name.into(), mime: "image/jpeg".into(), content: Content::Bytes(name.into()) };
    ben.send_files(&dm, vec![photo("a"), photo("b")], Some("this"), Some(&question.id)).await.unwrap();
    sync_all(&[&ana, &ben]).await;
    let [first, second] = ana.messages(&dm, None, 2).unwrap().try_into().unwrap();
    let quote = first.reply.expect("the first says it for both");
    assert_eq!((quote.message_id.as_str(), quote.preview.as_str()), (question.id.as_str(), "how's the view?"));
    assert!(quote.picture.is_none() && second.reply.is_none());

    // Of a picture, there's a small one beside the answer.
    ana.send_voice(&dm, b"wow", "audio/ogg", 900, &[], Some(&first.id)).await.unwrap();
    ben.sync().await.unwrap();
    let quote = ben.messages(&dm, None, 1).unwrap().pop().unwrap().reply.expect("a reply");
    let MessageBody::Attachment(file) = &first.body else { panic!("not a picture") };
    assert_eq!((quote.sender_username.as_str(), quote.preview.as_str()), ("You", "📷 Photo"));
    assert_eq!(quote.picture.expect("the picture").file_id(), file.file_id());

    // And none once it's deleted.
    ben.delete_message(&dm, &first.id).await.unwrap();
    let quote = ben.messages(&dm, None, 1).unwrap().pop().unwrap().reply.expect("a reply");
    assert_eq!((quote.preview.as_str(), quote.picture.is_none()), ("Message deleted", true));
}
