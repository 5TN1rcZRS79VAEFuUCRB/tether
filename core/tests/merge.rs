mod common;

use std::{sync::Arc, time::Duration};

use common::{BadConnection, TestServer, fake_livekit, server, sync_all, texts, with_calls};
use tether_core::{Client, Content, ConversationKind, Draft, Event, MessageBody, MessageStatus, NewFile};

fn dms(client: &Client) -> Vec<String> {
    client
        .conversations()
        .unwrap()
        .into_iter()
        .filter(|conversation| conversation.kind == ConversationKind::Dm)
        .map(|conversation| conversation.id)
        .collect()
}

/// Two people who each started one with the other before hearing of theirs, as
/// happens when both do it at the same moment: whoever's goes into the other's,
/// then whoever's stays.
async fn both_start(late: &Client, early: &Client) -> [(Client, String); 2] {
    let names = [late, early].map(|client| client.account().username.clone());
    let first = late.start_dm(&names[1]).await.unwrap();
    let second = early.start_dm(&names[0]).await.unwrap();
    assert_ne!(first, second);
    let both = [(late.clone(), first), (early.clone(), second)];
    // Every device keeps the one with the lowest id.
    if both[0].1 > both[1].1 {
        both
    } else {
        let [one, other] = both;
        [other, one]
    }
}

async fn anna_and_ben(server: &TestServer) -> [(Client, String); 2] {
    both_start(&server.register("anna", "laptop").await, &server.register("ben", "phone").await).await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_conversation_with_someone_shows_as_one() {
    let server = server(&with_calls(&fake_livekit().await)).await;
    let [(late, goes), (early, stays)] = anna_and_ben(&server).await;
    late.send_text(&goes, "in the one that goes").await.unwrap();
    early.send_text(&stays, "in the one that stays").await.unwrap();
    let (late_one, early_one) = (late.account().username.clone(), early.account().username.clone());

    // One of them hears of both first; the other still writes in what's now a
    // part of the other one: it shows in that.
    early.sync().await.unwrap();
    assert_eq!(dms(&early), std::slice::from_ref(&stays));
    let mut events = early.events();
    late.send_text(&goes, "still there").await.unwrap();
    early.sync().await.unwrap();
    assert_eq!(texts(&early, &stays).last().unwrap(), &format!("{late_one}: still there"));
    assert!(
        std::iter::from_fn(|| events.try_recv().ok())
            .any(|event| matches!(event, Event::Message { ref message, .. } if message.conversation_id == stays)),
        "the app hears about it in the kept conversation"
    );

    // Its calls ring there, and joining uses the call's own group and key.
    let mut events = early.events();
    let call = late.start_call(&goes, false).await.unwrap();
    early.sync().await.unwrap();
    let rang = std::iter::from_fn(|| events.try_recv().ok()).find_map(|event| match event {
        Event::Ring { conversation_id, call_id, .. } => Some((conversation_id, call_id)),
        _ => None,
    });
    assert_eq!(rang, Some((stays.clone(), call.call_id.clone())));
    let joined = early.join_call(&stays, &call.call_id).await.unwrap();
    assert_eq!(joined.room, call.room);
    assert_eq!(joined.key, call.key, "the same media key as the caller");
    assert_eq!(early.call_key(&stays, &call.call_id).unwrap().0, call.key);
    early.end_call(&stays, &call.call_id, false).await.unwrap();
    let mut events = late.events();
    late.sync().await.unwrap();
    assert!(
        std::iter::from_fn(|| events.try_recv().ok())
            .any(|event| matches!(event, Event::CallEnded { ref call_id, .. } if *call_id == call.call_id)),
        "hanging up reaches the caller in the call's own group"
    );

    // Both keep the same one, with everything in it.
    sync_all(&[&late, &early]).await;
    for client in [&late, &early] {
        assert_eq!(dms(client), std::slice::from_ref(&stays));
        let mut shown = texts(client, &stays);
        shown.sort();
        let mut said = [
            format!("{late_one}: in the one that goes"),
            format!("{late_one}: still there"),
            format!("{early_one}: in the one that stays"),
        ];
        said.sort();
        assert_eq!(shown, said);
    }
    assert_eq!(late.start_dm(&early_one).await.unwrap(), stays, "starting a chat finds it");
}

/// An app that still has the one open that became part of the other: whatever's
/// done there is done in the one that stays.
#[tokio::test(flavor = "multi_thread")]
async fn whoever_has_the_old_one_open_goes_on_in_the_other() {
    let server = server(&with_calls(&fake_livekit().await)).await;
    let [(late, goes), (early, stays)] = anna_and_ben(&server).await;
    let before = late.send_text(&goes, "before").await.unwrap();
    // One the server refuses, as it knows no such conversation for a moment.
    let database = server.database();
    database.execute_batch("PRAGMA foreign_keys = OFF").unwrap();
    let call_it = |from: &str, to: &str| {
        database.execute("UPDATE groups SET group_id = ?2 WHERE group_id = ?1", [from, to]).unwrap();
    };
    call_it(&goes, "gone");
    assert!(late.send_text(&goes, "refused").await.is_err());
    call_it("gone", &goes);
    let refused = late.messages(&goes, None, 1).unwrap().remove(0);
    assert_eq!(refused.status, MessageStatus::Failed);
    sync_all(&[&late, &early]).await;
    let me = late.account().username.clone();

    assert_eq!(late.conversation(&goes).unwrap().id, stays, "that's how the app finds out");
    let mut events = late.events();
    let after = late.send_text(&goes, "after").await.unwrap();
    assert_eq!((after.conversation_id.as_str(), after.status), (stays.as_str(), MessageStatus::Sent));
    assert!(
        std::iter::from_fn(|| events.try_recv().ok()).all(|event| match event {
            Event::Message { message, .. } => message.conversation_id == stays,
            Event::MessageChanged { conversation_id, .. } => conversation_id == stays,
            _ => true,
        }),
        "the list hears of it in the one that's there"
    );
    late.resend(&goes, &refused.id).await.unwrap();
    late.edit_message(&goes, &before.id, "long before").await.unwrap();
    late.react(&goes, &before.id, Some("👍")).await.unwrap();
    let wrong = late.send_text(&goes, "wrong").await.unwrap();
    late.delete_message(&goes, &wrong.id).await.unwrap();
    let file = NewFile { name: "a.txt".into(), mime: "text/plain".into(), content: Content::Bytes(b"words".to_vec()) };
    late.send_files(&goes, vec![file], None, None).await.unwrap();
    let draft = |id: &str, text: &str| Draft { conversation_id: id.to_owned(), text: text.to_owned(), reply_to: None };
    late.keep_draft(&draft(&goes, "half a")).unwrap();
    assert_eq!(late.drafts().unwrap(), [draft(&stays, "half a")]);
    late.keep_draft(&draft(&goes, "")).unwrap();
    assert_eq!(late.drafts().unwrap(), []);
    let call = late.start_call(&goes, false).await.unwrap();
    assert_eq!(call.conversation_id, stays);

    sync_all(&[&late, &early]).await;
    for client in [&late, &early] {
        assert_eq!(texts(client, &stays), ["long before", "after", "refused"].map(|text| format!("{me}: {text}")));
        let messages = client.messages(&stays, None, 50).unwrap();
        let shown: Vec<String> = messages.iter().map(|message| message.preview()).collect();
        assert!(shown.iter().any(|one| one.contains("a.txt")), "{shown:?}");
        assert_eq!(messages.iter().find(|message| message.id == before.id).unwrap().reactions.len(), 1);
        let mine = messages.iter().filter(|message| message.outgoing);
        assert!(mine.map(|message| message.status).all(|status| status == MessageStatus::Sent), "{messages:?}");
    }
}

/// Two whose news take a while to come, so that something can be done in the
/// one that goes just before they do.
async fn slowly_heard(server: &TestServer) -> [(Client, String); 2] {
    let line = [BadConnection::to(server).await, BadConnection::to(server).await];
    let anna = server.register_over(&line[0], "anna", "laptop").await;
    let ben = server.register_over(&line[1], "ben", "phone").await;
    let both = both_start(&anna, &ben).await;
    for line in &line {
        line.set_decide(Arc::new(|path| {
            if path.starts_with("/v1/inbox") {
                std::thread::sleep(Duration::from_millis(400));
            }
            None
        }));
    }
    both
}

/// The chat becomes part of the other just as something's written there.
#[tokio::test(flavor = "multi_thread")]
async fn whats_written_at_that_very_moment_goes_too() {
    let server = server("").await;
    let [(late, goes), (early, stays)] = slowly_heard(&server).await;
    // It's written down while the news is on its way, and can only go after that.
    let (synced, sent) = tokio::join!(late.sync(), async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        late.send_text(&goes, "just now").await
    });
    synced.unwrap();
    let sent = sent.unwrap();
    assert_eq!((sent.conversation_id.as_str(), sent.status), (stays.as_str(), MessageStatus::Sent));
    early.sync().await.unwrap();
    for client in [&late, &early] {
        assert_eq!(texts(client, &stays), [format!("{}: just now", late.account().username)]);
    }
}

/// Or as somebody's called there.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_begun_at_that_very_moment_too() {
    let server = server(&with_calls(&fake_livekit().await)).await;
    let [(late, goes), (early, stays)] = slowly_heard(&server).await;
    let (synced, call) = tokio::join!(late.sync(), async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        late.start_call(&goes, false).await
    });
    synced.unwrap();
    let call = call.unwrap();
    assert_eq!(call.conversation_id, stays);
    let shown = late.messages(&stays, None, 1).unwrap().remove(0);
    assert!(matches!(shown.body, MessageBody::Call { .. }), "{shown:?}");
    assert_eq!(shown.status, MessageStatus::Sent);
    let mut events = early.events();
    early.sync().await.unwrap();
    assert!(
        std::iter::from_fn(|| events.try_recv().ok())
            .any(|event| matches!(event, Event::Ring { ref conversation_id, .. } if *conversation_id == stays))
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
