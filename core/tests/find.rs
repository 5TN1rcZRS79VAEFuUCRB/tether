//! Finding messages, photos, files and links again, sending them on, and
//! what a call says once it's over.

mod common;

use common::{fake_livekit, server, sync_all, texts};
use tether_core::{Client, Hit, MessageBody, SharedKind};

fn shown(hit: &Hit) -> String {
    hit.snippet.iter().map(|piece| if piece.hit { format!("[{}]", piece.text) } else { piece.text.clone() }).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn messages_are_found_by_their_words() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "laptop").await;
    let carol = server.register("carol", "laptop").await;
    let dm = alice.start_dm("bob").await.unwrap();
    let group = alice.create_group("Lake", &["bob".into(), "carol".into()]).await.unwrap();
    sync_all(&[&bob, &carol]).await;

    let first = alice.send_text(&dm, "The **Café** by the lake opens at nine").await.unwrap();
    for number in 0..30 {
        alice.send_text(&dm, &format!("filler {number}")).await.unwrap();
    }
    bob.sync().await.unwrap();
    bob.accept_request(&dm).unwrap();
    let gone = alice.send_text(&dm, "secret lake").await.unwrap();
    alice.delete_message(&dm, &gone.id).await.unwrap();
    alice.send_text(&group, "Lake or pool? https://example.com/pool and https://example.com/lake").await.unwrap();
    alice.send_attachment(&group, b"route", "application/gpx+xml", "lake-loop.gpx", None).await.unwrap();
    alice.send_attachment(&group, b"picture", "image/jpeg", "IMG_1.jpg", Some("Sunset at the lake")).await.unwrap();
    alice.send_voice(&group, b"voice", "audio/ogg", 2000, &[], None).await.unwrap();
    sync_all(&[&bob, &carol]).await;

    let found = bob.search("LAKE", None, 100).unwrap();
    assert_eq!(
        found.iter().map(shown).collect::<Vec<_>>(),
        [
            "Sunset at the [lake]",
            "[lake]-loop.gpx",
            "[Lake] or pool? https://example.com/pool and https://example.com/[lake]",
            "The Café by the [lake] opens at nine",
        ],
        "newest first, without what was deleted"
    );
    assert_eq!(bob.search("lake", Some(&dm), 100).unwrap().len(), 1);
    assert_eq!(bob.search("cafe opens", None, 100).unwrap()[0].message.id, first.id);
    assert_eq!(bob.search("lake", None, 2).unwrap().len(), 2);
    assert!(bob.search("lake mountain", None, 100).unwrap().is_empty());
    assert!(bob.search("  ", None, 100).unwrap().is_empty());
    assert!(bob.search("voice", None, 100).unwrap().is_empty(), "a voice message's file name is nobody's words");

    // Where you left off: your own and the notices in between don't count.
    let unread = |client: &Client, conversation: &str| {
        let messages = client.messages(conversation, None, 100).unwrap();
        let left = client.first_unread(conversation).unwrap()?;
        Some(messages.iter().find(|message| message.id == left).unwrap().body.preview())
    };
    assert_eq!(
        unread(&bob, &group).as_deref(),
        Some("Lake or pool? https://example.com/pool and https://example.com/lake")
    );
    bob.mark_read(&group).unwrap();
    assert_eq!(unread(&bob, &group), None);

    // As far back as it has to be loaded to show it.
    let depth = bob.depth(&dm, &first.id).unwrap().unwrap();
    assert_eq!(bob.messages(&dm, None, depth).unwrap()[0].id, first.id);
    assert_eq!(bob.depth(&dm, "nothing").unwrap(), None);
    // And from there on, towards the newest.
    let from = bob.messages(&dm, None, depth).unwrap()[0].received_at;
    let next = bob.messages_after(&dm, from, 2).unwrap();
    assert_eq!(next, bob.messages(&dm, None, depth).unwrap()[1..3]);

    // What was shared, the newest first.
    let names = |kind| {
        let shared = bob.shared(&group, kind, None, 50).unwrap();
        shared
            .iter()
            .map(|message| match &message.body {
                MessageBody::Attachment(file) => file.name.clone(),
                _ => panic!("not a file"),
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(names(SharedKind::Media), ["IMG_1.jpg"]);
    assert_eq!(names(SharedKind::Files), ["lake-loop.gpx"]);
    let links = bob.shared_links(&group, None, 50).unwrap();
    assert_eq!(
        links.iter().map(|link| link.url.as_str()).collect::<Vec<_>>(),
        ["https://example.com/pool", "https://example.com/lake"]
    );
    assert!(bob.shared_links(&dm, None, 50).unwrap().is_empty());

    // Nobody's that's blocked.
    bob.block(&alice.account().user_id).await.unwrap();
    assert!(bob.search("cafe", None, 100).unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn messages_are_sent_on() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "laptop").await;
    let carol = server.register("carol", "laptop").await;
    let from = alice.start_dm("bob").await.unwrap();
    bob.sync().await.unwrap();
    bob.accept_request(&from).unwrap();
    let text = alice.send_text(&from, "See *you* there").await.unwrap();
    let photos = [
        alice.send_attachment(&from, b"first", "image/png", "1.png", None).await.unwrap(),
        alice.send_attachment(&from, b"second", "image/png", "2.png", Some("Both")).await.unwrap(),
    ];
    let voice =
        alice.send_voice(&from, b"voice", "audio/ogg", 2000, &[0.1, 0.0, 0.1], Some(&photos[0].id)).await.unwrap();
    assert!(voice.reply.is_some());
    bob.sync().await.unwrap();

    let to = bob.start_dm("carol").await.unwrap();
    bob.forward(&from, &[text.id], &to).await.unwrap();
    bob.forward(&from, &photos.map(|photo| photo.id), &to).await.unwrap();
    bob.forward(&from, &[voice.id], &to).await.unwrap();
    carol.sync().await.unwrap();
    assert_eq!(texts(&carol, &to), ["bob: See *you* there"]);
    let mut albums = Vec::new();
    let mut contents = Vec::new();
    for message in carol.messages(&to, None, 50).unwrap() {
        assert_eq!(message.sender_username, "bob");
        assert!(message.reply.is_none(), "what it answered isn't in this chat");
        if let MessageBody::Attachment(file) = message.body {
            contents.push((
                carol.download_attachment(&file).await.unwrap(),
                file.name,
                file.caption,
                file.voice,
                file.duration_ms,
                file.loudness,
            ));
            albums.extend(file.album.map(|album| (album.id, album.index, album.count)));
        }
    }
    assert_eq!(
        contents,
        [
            (b"first".to_vec(), "1.png".into(), None, false, None, vec![]),
            (b"second".to_vec(), "2.png".into(), Some("Both".into()), false, None, vec![]),
            (b"voice".to_vec(), "Voice message.ogg".into(), None, true, Some(2000), vec![255, 0, 255]),
        ]
    );
    assert_eq!(albums.len(), 2, "sent together again");
    assert_eq!((albums[0].1, albums[1].1, albums[0].2), (0, 1, 2));
    assert_eq!(albums[0].0, albums[1].0);
}

/// What the list and the chat say about the newest call.
fn call(client: &Client, conversation_id: &str) -> (String, bool) {
    let listed = client.conversation(conversation_id).unwrap();
    assert_eq!(listed.last_sender, None);
    let message = client.messages(conversation_id, None, 1).unwrap().remove(0);
    let MessageBody::Call { video, ended, record, .. } = message.body else { panic!("not a call") };
    let summary = record.summary(video, ended, message.outgoing);
    assert!(listed.last_message.unwrap().ends_with(&summary.text));
    (summary.text, summary.missed)
}

#[tokio::test(flavor = "multi_thread")]
async fn calls_say_how_they_went() {
    let livekit = fake_livekit().await;
    let server = server(&format!(
        "[livekit]\nws_url = \"wss://calls.example\"\napi_url = \"{livekit}\"\napi_key = \"key\"\napi_secret = \"secret\"\n"
    ))
    .await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "laptop").await;
    let dm = alice.start_dm("bob").await.unwrap();
    bob.sync().await.unwrap();
    bob.accept_request(&dm).unwrap();
    let phone = server.link(&bob, "phone").await;
    sync_all(&[&alice, &bob, &phone]).await;
    let says = |text: &str, missed| (text.to_owned(), missed);

    // Nobody answers.
    let first = alice.start_call(&dm, false).await.unwrap();
    sync_all(&[&bob, &phone]).await;
    assert_eq!(call(&bob, &dm), says("Call", false));
    alice.end_call(&dm, &first.call_id, false).await.unwrap();
    sync_all(&[&bob, &phone]).await;
    assert_eq!(call(&alice, &dm), says("Call, no answer", false));
    assert_eq!(call(&bob, &dm), says("Missed call", true));

    // Declined.
    let second = alice.start_call(&dm, true).await.unwrap();
    sync_all(&[&bob, &phone]).await;
    bob.end_call(&dm, &second.call_id, true).await.unwrap();
    sync_all(&[&alice, &phone]).await;
    assert_eq!(call(&alice, &dm), says("Video call declined", false));
    assert_eq!(call(&bob, &dm), says("Declined video call", false));
    assert_eq!(call(&phone, &dm), says("Declined video call", false));

    // Answered: how long it took, on every device.
    let third = alice.start_call(&dm, false).await.unwrap();
    sync_all(&[&bob, &phone]).await;
    bob.join_call(&dm, &third.call_id).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(700)).await;
    sync_all(&[&alice, &phone]).await;
    tokio::time::sleep(std::time::Duration::from_millis(700)).await;
    bob.end_call(&dm, &third.call_id, false).await.unwrap();
    sync_all(&[&alice, &phone]).await;
    for client in [&alice, &bob, &phone] {
        let (text, missed) = call(client, &dm);
        assert!(text == "Call · 0:01" || text == "Call · 0:02", "{text}");
        assert!(!missed);
    }

    // Alice's battery dies: nobody says it's over, but nobody's in it either.
    let fourth = alice.start_call(&dm, false).await.unwrap();
    sync_all(&[&bob]).await;
    bob.settle_calls(0, i64::MAX).await.unwrap();
    assert_eq!(call(&bob, &dm), says("Call", false), "it's still going");
    reqwest::get(format!("{livekit}/everyone-left")).await.unwrap();
    bob.settle_calls(0, i64::MAX).await.unwrap();
    assert_eq!(call(&bob, &dm), says("Call ended", false));
    // Told after all, it was missed.
    alice.end_call(&dm, &fourth.call_id, false).await.unwrap();
    sync_all(&[&bob]).await;
    assert_eq!(call(&bob, &dm), says("Missed call", true));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_long_history_is_searched_to_its_end() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let _bob = server.register("bob", "laptop").await;
    let dm = alice.start_dm("bob").await.unwrap();
    // Longer than what's looked through at once, with many from the same
    // moment, as when they came together.
    let config = server.client_config("alice-laptop");
    let mut history = rusqlite::Connection::open(config.data_dir.join("tether.db")).unwrap();
    history.execute_batch(&format!("PRAGMA key = \"x'{}'\";", hex::encode(config.db_key))).unwrap();
    let transaction = history.transaction().unwrap();
    for number in 0..3500 {
        let word = if number % 500 == 0 { "needle" } else { "hay" };
        let body =
            MessageBody::Text { text: format!("{word} {number}"), reply_to: None, link: None, emojis: Vec::new() };
        transaction
            .execute(
                "INSERT INTO messages (id, group_id, sender_user_id, sender_device_id, sent_at, received_at, body, status)
                 VALUES (?1, ?2, ?3, '', ?4, ?4, ?5, 'sent')",
                rusqlite::params![
                    format!("{number}"),
                    dm,
                    alice.account().user_id,
                    1000 + number / 1300,
                    serde_json::to_string(&body).unwrap()
                ],
            )
            .unwrap();
    }
    transaction.commit().unwrap();
    for conversation in [None, Some(dm.as_str())] {
        let found: Vec<String> =
            alice.search("needle", conversation, 100).unwrap().into_iter().map(|hit| hit.message.id).collect();
        assert_eq!(found, ["3000", "2500", "2000", "1500", "1000", "500", "0"]);
        assert_eq!(alice.search("needle", conversation, 3).unwrap().len(), 3);
        assert_eq!(alice.search("hay", conversation, 5000).unwrap().len(), 3493);
    }
}
