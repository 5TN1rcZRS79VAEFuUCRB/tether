mod common;

use common::{BadConnection, fake_livekit, notices, server, sync_all, texts};
use tether_core::{
    Attachment, Client, Content, ConversationKind, ConversationState, Error, Event, MAX_TEXT_SIZE, Message,
    MessageBody, NewFile, pasted_as_file, volume_of,
};

#[tokio::test(flavor = "multi_thread")]
async fn direct_messages_reach_offline_devices() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;

    let dm = alice.start_dm("bob").await.unwrap();
    alice.send_text(&dm, "hi bob").await.unwrap();
    alice.send_text(&dm, "are you there?").await.unwrap();
    assert_eq!(alice.start_dm("@Bob").await.unwrap(), dm, "a second DM reuses the first");

    // Bob was offline the whole time.
    bob.sync().await.unwrap();
    let conversations = bob.conversations().unwrap();
    assert_eq!(conversations.len(), 1);
    let conversation = &conversations[0];
    assert_eq!(conversation.id, dm);
    assert_eq!(conversation.kind, ConversationKind::Dm);
    assert_eq!(conversation.title, "alice");
    assert_eq!(conversation.state, ConversationState::Request, "alice isn't bob's contact yet");
    assert_eq!(conversation.unread, 2);
    assert_eq!(texts(&bob, &dm), ["alice: hi bob", "alice: are you there?"]);

    bob.accept_request(&dm).unwrap();
    assert_eq!(bob.conversation(&dm).unwrap().state, ConversationState::Active);
    assert!(bob.person(&alice.account().user_id).unwrap().contact);
    bob.mark_read(&dm).unwrap();
    assert_eq!(bob.conversation(&dm).unwrap().unread, 0);

    let reply = bob.send_text(&dm, "hey!").await.unwrap();
    alice.sync().await.unwrap();
    assert_eq!(texts(&alice, &dm), ["alice: hi bob", "alice: are you there?", "bob: hey!"]);
    assert_eq!(alice.conversation(&dm).unwrap().title, "bob");

    bob.edit_message(&dm, &reply.id, "hey alice!").await.unwrap();
    alice.sync().await.unwrap();
    let edited = alice.messages(&dm, None, 10).unwrap().pop().unwrap();
    assert!(edited.edited);
    assert_eq!(
        edited.body,
        MessageBody::Text { text: "hey alice!".into(), reply_to: None, link: None, emojis: Vec::new() }
    );

    alice.react(&dm, &reply.id, Some("👍")).await.unwrap();
    bob.sync().await.unwrap();
    bob.delete_message(&dm, &reply.id).await.unwrap();
    alice.sync().await.unwrap();
    for client in [&alice, &bob] {
        let deleted = client.messages(&dm, None, 10).unwrap().pop().unwrap();
        assert_eq!(deleted.body, MessageBody::Deleted);
        assert!(!deleted.edited && deleted.reactions.is_empty());
    }

    // Alice can't edit Bob's message.
    let first = alice.messages(&dm, None, 10).unwrap()[0].id.clone();
    bob.edit_message(&dm, &first, "forged").await.unwrap();
    alice.sync().await.unwrap();
    assert_eq!(texts(&alice, &dm)[0], "alice: hi bob");

    assert_eq!(
        alice.safety_number(&bob.account().user_id).unwrap(),
        bob.safety_number(&alice.account().user_id).unwrap()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn linked_devices_join_every_conversation() {
    let server = server("").await;
    let alice_laptop = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let dm = alice_laptop.start_dm("bob").await.unwrap();
    alice_laptop.send_text(&dm, "before the phone").await.unwrap();

    let alice_phone = server.link(&alice_laptop, "phone").await;
    assert_eq!(alice_phone.account().user_id, alice_laptop.account().user_id);
    assert_ne!(alice_phone.account().device_id, alice_laptop.account().device_id);

    // The laptop learns about the phone and adds it to the DM.
    sync_all(&[&alice_laptop, &bob, &alice_phone]).await;
    let on_phone = alice_phone.conversation(&dm).unwrap();
    assert_eq!(on_phone.kind, ConversationKind::Dm);
    assert_eq!(on_phone.state, ConversationState::Active);
    assert_eq!(on_phone.title, "bob");

    bob.send_text(&dm, "hello both").await.unwrap();
    alice_phone.send_text(&dm, "from my phone").await.unwrap();
    sync_all(&[&alice_laptop, &bob, &alice_phone]).await;
    assert_eq!(texts(&bob, &dm), ["alice: before the phone", "bob: hello both", "alice: from my phone"]);
    assert_eq!(texts(&alice_laptop, &dm), ["alice: before the phone", "bob: hello both", "alice: from my phone"]);
    // The laptop handed its history over when linking.
    assert_eq!(texts(&alice_phone, &dm), ["alice: before the phone", "bob: hello both", "alice: from my phone"]);
    let from_phone = alice_laptop.messages(&dm, None, 10).unwrap().pop().unwrap();
    assert!(from_phone.outgoing, "the laptop shows the phone's message as its own");

    // New conversations include every device of everyone.
    let carol = server.register("carol", "desktop").await;
    let group = carol.create_group("Book club", &["alice".into(), "bob".into()]).await.unwrap();
    carol.send_text(&group, "first meeting friday").await.unwrap();
    sync_all(&[&alice_laptop, &bob, &alice_phone]).await;
    for client in [&alice_laptop, &alice_phone, &bob] {
        assert_eq!(texts(client, &group), ["carol: first meeting friday"]);
        assert_eq!(client.conversation(&group).unwrap().title, "Book club");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn groups_add_remove_and_leave() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "laptop").await;
    let carol = server.register("carol", "phone").await;
    let dave = server.register("dave", "phone").await;
    let everyone = [&alice, &bob, &carol, &dave];

    let group = alice.create_group("Friends", &["bob".into(), "carol".into()]).await.unwrap();
    sync_all(&everyone).await;
    for client in [&bob, &carol] {
        let conversation = client.conversation(&group).unwrap();
        assert_eq!(conversation.kind, ConversationKind::Group);
        assert_eq!(conversation.title, "Friends");
        assert_eq!(conversation.members.len(), 2);
    }
    assert!(dave.conversations().unwrap().is_empty());

    bob.send_text(&group, "hi all").await.unwrap();
    sync_all(&everyone).await;
    assert_eq!(texts(&alice, &group), ["bob: hi all"]);
    assert_eq!(texts(&carol, &group), ["bob: hi all"]);

    alice.add_members(&group, &["dave".into()]).await.unwrap();
    sync_all(&everyone).await;
    assert_eq!(dave.conversation(&group).unwrap().title, "Friends");
    assert!(notices(&bob, &group).contains(&"dave joined.".to_string()));

    // Pasted from somewhere, with a line break in it.
    alice.rename_group(&group, "Old\r\nfriends").await.unwrap();
    sync_all(&everyone).await;
    assert_eq!(carol.conversation(&group).unwrap().title, "Old friends");

    alice.remove_member(&group, &carol.account().user_id).await.unwrap();
    sync_all(&everyone).await;
    assert_eq!(carol.conversation(&group).unwrap().state, ConversationState::Left);
    alice.send_text(&group, "carol can't read this").await.unwrap();
    sync_all(&everyone).await;
    assert_eq!(texts(&bob, &group).last().unwrap(), "alice: carol can't read this");
    assert!(!texts(&carol, &group).iter().any(|text| text.contains("carol can't read this")));
    assert!(carol.send_text(&group, "let me in").await.is_err());

    // Bob leaves; someone else's device commits it.
    let mut events = [alice.events(), dave.events()];
    bob.leave(&group).await.unwrap();
    sync_all(&everyone).await;
    // Whichever that was, what's on screen there is drawn again.
    for events in &mut events {
        let heard: Vec<_> = std::iter::from_fn(|| events.try_recv().ok()).collect();
        assert!(heard.iter().any(|event| matches!(event, tether_core::Event::ConversationsChanged)), "{heard:?}");
    }
    assert_eq!(bob.conversation(&group).unwrap().state, ConversationState::Left);
    let members: Vec<String> =
        alice.conversation(&group).unwrap().members.into_iter().map(|person| person.username).collect();
    assert_eq!(members, ["dave"]);
    assert!(notices(&dave, &group).contains(&"bob left.".to_string()));

    // It stays on his list until he takes it off.
    let listed = |client: &tether_core::Client| client.conversations().unwrap().iter().any(|chat| chat.id == group);
    assert!(listed(&bob));
    bob.forget(&group).unwrap();
    assert!(!listed(&bob) && texts(&bob, &group).is_empty());
    assert!(matches!(alice.forget(&group), Err(Error::Invalid(_))), "only one that was left");
    assert!(listed(&alice));

    // Carol can be added back.
    alice.add_members(&group, &["carol".into()]).await.unwrap();
    alice.send_text(&group, "welcome back").await.unwrap();
    sync_all(&everyone).await;
    assert_ne!(carol.conversation(&group).unwrap().state, ConversationState::Left);
    assert_eq!(texts(&carol, &group).last().unwrap(), "alice: welcome back");
    assert_eq!(notices(&carol, &group).last().unwrap(), "alice added you back.");

    // A DM can't grow into a group.
    let dm = alice.start_dm("dave").await.unwrap();
    assert!(matches!(alice.add_members(&dm, &["bob".into()]).await, Err(Error::Invalid(_))));
}

#[tokio::test(flavor = "multi_thread")]
async fn racing_changes_both_land() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "laptop").await;
    let carol = server.register("carol", "phone").await;
    let dave = server.register("dave", "phone").await;
    let everyone = [&alice, &bob, &carol, &dave];

    let group = alice.create_group("Race", &["bob".into()]).await.unwrap();
    bob.sync().await.unwrap();

    // Both change the group at the same moment; the server takes one first,
    // and the other catches up and tries again.
    let (carol_name, dave_name) = (["carol".to_string()], ["dave".to_string()]);
    let (left, right) = tokio::join!(alice.add_members(&group, &carol_name), bob.add_members(&group, &dave_name));
    left.unwrap();
    right.unwrap();
    // Messages sent at the same moment too.
    let (left, right) = tokio::join!(alice.send_text(&group, "from alice"), bob.send_text(&group, "from bob"));
    left.unwrap();
    right.unwrap();
    sync_all(&everyone).await;

    for client in everyone {
        assert_eq!(client.conversation(&group).unwrap().members.len(), 3, "{}", client.account().username);
    }
    dave.send_text(&group, "dave here").await.unwrap();
    sync_all(&everyone).await;
    for client in [&alice, &bob, &carol] {
        assert!(texts(client, &group).contains(&"dave: dave here".to_string()));
    }
    let alice_texts = texts(&alice, &group);
    assert!(alice_texts.contains(&"bob: from bob".to_string()));
}

#[tokio::test(flavor = "multi_thread")]
async fn leaving_lasts_when_the_group_changes_at_the_same_moment() {
    let server = server("").await;
    let connection = BadConnection::to(&server).await;
    let alice = server.register_over(&connection, "alice", "laptop").await;
    let bob = server.register("bob", "laptop").await;
    let maya = server.register("maya", "phone").await;
    let robin = server.register("robin", "phone").await;
    let everyone = [&alice, &bob, &maya, &robin];
    let group = alice.create_group("Friends", &["bob".into(), "maya".into()]).await.unwrap();
    sync_all(&everyone).await;

    // Maya leaves while Alice's device, which has just looked for news, is
    // adding someone.
    let leaving = std::sync::Mutex::new(Some((maya.clone(), group.clone(), tokio::runtime::Handle::current())));
    connection.set_decide(std::sync::Arc::new(move |path| {
        if path.ends_with("/commit")
            && let Some((maya, group, runtime)) = leaving.lock().unwrap().take()
        {
            tokio::task::block_in_place(|| runtime.block_on(maya.leave(&group))).unwrap();
        }
        None
    }));
    alice.add_members(&group, &["robin".into()]).await.unwrap();
    for _ in 0..3 {
        sync_all(&everyone).await;
    }
    for client in [&alice, &bob, &robin] {
        let members = client.conversation(&group).unwrap().members;
        assert!(members.iter().all(|person| person.username != "maya"), "{members:?}");
        assert_eq!(members.len(), 2, "{members:?}");
    }
    alice.send_text(&group, "just us").await.unwrap();
    sync_all(&everyone).await;
    assert_eq!(texts(&robin, &group), ["alice: just us"]);
    assert!(texts(&maya, &group).is_empty());
    assert_eq!(maya.conversation(&group).unwrap().state, ConversationState::Left);
}

#[tokio::test(flavor = "multi_thread")]
async fn sign_up_rules() {
    let server = server("[signup]\nper_ip_per_day = 2\n").await;
    assert!(matches!(
        tether_core::Client::register(server.client_config("bad"), "9lives", "x", "cli", None).await,
        Err(Error::Invalid(_))
    ));
    server.register("first", "a").await;
    let taken = tether_core::Client::register(server.client_config("dup"), "first", "b", "cli", None).await;
    assert!(matches!(taken, Err(Error::Server { status: 409, .. })), "{taken:?}");
    server.register("second", "a").await;
    let limited = tether_core::Client::register(server.client_config("third"), "third", "a", "cli", None).await;
    assert!(matches!(limited, Err(Error::Server { status: 429, .. })), "{limited:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_server_never_sees_plaintext() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    let group = alice.create_group("Secret Society Of Llamas", &["bob".into()]).await.unwrap();

    alice.send_text(&dm, "purple-elephant-42").await.unwrap();
    let file = b"top-secret-attachment-contents ".repeat(100);
    let sent = alice.send_attachment(&group, &file, "text/plain", "plans.txt", Some("llama-caption")).await.unwrap();
    bob.sync().await.unwrap();
    let MessageBody::Attachment(attachment) = &sent.body else { panic!("not an attachment") };
    let received = bob.messages(&group, None, 10).unwrap().pop().unwrap();
    assert_eq!(received.body, sent.body);
    assert_eq!(bob.download_attachment(attachment).await.unwrap(), file);

    let mut tampered = attachment.clone();
    tampered.sha256[0] ^= 1;
    assert!(bob.download_attachment(&tampered).await.is_err());

    // Leave messages waiting so they're in the server's database.
    alice.send_text(&dm, "purple-elephant-42 again").await.unwrap();
    for entry in walk(&server.data_dir()) {
        let bytes = std::fs::read(&entry).unwrap();
        for secret in ["purple-elephant", "top-secret-attachment", "llama-caption", "Secret Society", "plans.txt"] {
            assert!(
                !bytes.windows(secret.len()).any(|window| window == secret.as_bytes()),
                "{secret:?} is readable in {}",
                entry.display()
            );
        }
    }
    // The device databases are encrypted too.
    for entry in walk(&server.dir.path().join("clients")) {
        let bytes = std::fs::read(&entry).unwrap();
        assert!(!bytes.windows(15).any(|window| window == b"purple-elephant"), "plaintext in {}", entry.display());
    }
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files.extend(walk(&path));
        } else {
            files.push(path);
        }
    }
    files
}

#[tokio::test(flavor = "multi_thread")]
async fn calls_ring_and_share_a_key() {
    let livekit = fake_livekit().await;
    let server = server(&format!(
        "[livekit]\nws_url = \"wss://calls.example\"\napi_url = \"{livekit}\"\napi_key = \"key\"\napi_secret = \"{}\"\n",
        "s".repeat(32)
    ))
    .await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let eve = server.register("eve", "laptop").await;
    let dm = alice.start_dm("bob").await.unwrap();
    bob.sync().await.unwrap();
    bob.accept_request(&dm).unwrap();

    let mut events = bob.events();
    let call = alice.start_call(&dm, true).await.unwrap();
    assert_eq!(call.url, "wss://calls.example");
    assert_eq!(call.room, format!("tether-{dm}-{}", call.call_id));
    bob.sync().await.unwrap();
    let mut rang = false;
    while let Ok(event) = events.try_recv() {
        if let Event::Ring { call_id, video, from_user_id, .. } = event {
            assert_eq!(call_id, call.call_id);
            assert!(video);
            assert_eq!(from_user_id, alice.account().user_id);
            rang = true;
        }
    }
    assert!(rang, "bob's device rang");

    let ongoing =
        |client: &tether_core::Client| client.ongoing_calls().unwrap().get(&dm).map(|call| call.call_id.clone());
    assert_eq!((ongoing(&alice), ongoing(&bob)), (Some(call.call_id.clone()), Some(call.call_id.clone())));

    let joined = bob.join_call(&dm, &call.call_id).await.unwrap();
    assert!(call.started && !joined.started);
    assert_eq!(joined.key, call.key, "both sides derive the same media key");
    assert_eq!(joined.key_index, call.key_index);
    assert_ne!(joined.identity, call.identity);
    let again = bob.start_call(&dm, false).await.unwrap();
    assert_eq!(again.call_id, call.call_id, "calling while a call is going joins it");
    assert!(!again.started, "which isn't Bob's to end if he can't get in");
    assert_ne!(bob.call_key(&dm, &"ab".repeat(16)).unwrap().0, call.key, "each call has its own key");

    // Someone outside the conversation gets no token.
    let refused = eve.join_call(&dm, &call.call_id).await;
    assert!(refused.is_err(), "{refused:?}");

    // When the conversation changes, the key does too.
    let bob_phone_two = server.link(&bob, "tablet").await;
    sync_all(&[&bob, &alice, &bob_phone_two]).await;
    let (new_key, new_index) = alice.call_key(&dm, &call.call_id).unwrap();
    assert_ne!(new_key, call.key);
    assert_ne!(new_index, call.key_index);
    assert_eq!(bob_phone_two.call_key(&dm, &call.call_id).unwrap(), (new_key, new_index));

    let mut events = alice.events();
    bob.end_call(&dm, &call.call_id, true).await.unwrap();
    alice.sync().await.unwrap();
    assert!(
        std::iter::from_fn(|| events.try_recv().ok()).any(
            |event| matches!(event, Event::CallEnded { ref call_id, declined: true, .. } if *call_id == call.call_id)
        ),
        "a decline in a DM tells the caller"
    );

    // An ended call no longer offers to join, on either side.
    let call_ended =
        |client: &tether_core::Client, call_id: &str| {
            client.messages(&dm, None, 50).unwrap().iter().any(
                |message| matches!(&message.body, MessageBody::Call { call_id: id, ended: true, .. } if id == call_id),
            )
        };
    assert!(call_ended(&alice, &call.call_id) && call_ended(&bob, &call.call_id));
    assert_eq!((ongoing(&alice), ongoing(&bob)), (None, None));
    let second = alice.start_call(&dm, false).await.unwrap();
    assert_ne!(second.call_id, call.call_id, "an ended call isn't joined again");
    sync_all(&[&bob, &bob_phone_two]).await;
    assert!(!call_ended(&bob, &second.call_id));
    alice.end_call(&dm, &second.call_id, false).await.unwrap();
    sync_all(&[&bob, &bob_phone_two]).await;
    assert!(call_ended(&alice, &second.call_id) && call_ended(&bob, &second.call_id));
    assert!(call_ended(&bob_phone_two, &second.call_id));
}

#[tokio::test(flavor = "multi_thread")]
async fn blocking_stops_new_conversations() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let mallory = server.register("mallory", "laptop").await;
    let found = alice.find_user("mallory").await.unwrap();
    alice.block(&found.user_id).await.unwrap();
    let attempt = mallory.start_dm("alice").await;
    alice.sync().await.unwrap();
    assert!(alice.conversations().unwrap().is_empty(), "{attempt:?}");
    let blocked: Vec<String> = alice.blocked().unwrap().into_iter().map(|person| person.username).collect();
    assert_eq!(blocked, ["mallory"]);
    alice.unblock(&found.user_id).await.unwrap();
    assert!(alice.blocked().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn someone_blocked_in_a_group_isnt_heard_there() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let mallory = server.register("mallory", "phone").await;
    let group = alice.create_group("Trip", &["mallory".into(), "bob".into()]).await.unwrap();
    bob.sync().await.unwrap();
    mallory.sync().await.unwrap();
    let names = |client: &tether_core::Client| -> Vec<String> {
        client.conversation(&group).unwrap().members.into_iter().map(|person| person.username).collect()
    };
    // By name, whoever was added first.
    assert_eq!(names(&alice), ["bob", "mallory"]);
    assert_eq!(names(&mallory), ["alice", "bob"]);

    let id = alice.find_user("mallory").await.unwrap().user_id;
    alice.block(&id).await.unwrap();
    mallory.send_text(&group, "nobody hears this").await.unwrap();
    bob.send_text(&group, "hello").await.unwrap();
    alice.sync().await.unwrap();
    assert_eq!(texts(&alice, &group), ["bob: hello"]);
    // Nor written to by mistake: what they answer wouldn't be shown.
    let refused = alice.start_dm("mallory").await.unwrap_err().to_string();
    assert!(refused.contains("You blocked mallory"), "{refused}");

    alice.unblock(&id).await.unwrap();
    mallory.send_text(&group, "back").await.unwrap();
    alice.sync().await.unwrap();
    assert_eq!(texts(&alice, &group), ["bob: hello", "mallory: back"]);
    alice.start_dm("mallory").await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn reopening_keeps_everything() {
    let server = server("").await;
    let config = server.client_config("alice-laptop");
    let alice = tether_core::Client::register(config.clone(), "alice", "laptop", "cli", None).await.unwrap();
    let bob = server.register("bob", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    alice.send_text(&dm, "one").await.unwrap();
    drop(alice);

    let alice = tether_core::Client::open(config.clone()).await.unwrap();
    alice.send_text(&dm, "two").await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(texts(&bob, &dm), ["alice: one", "alice: two"]);
    assert_eq!(texts(&alice, &dm), ["alice: one", "alice: two"]);

    // What was being written, too.
    let draft = |text: &str, reply_to: Option<&str>| tether_core::Draft {
        conversation_id: dm.clone(),
        text: text.into(),
        reply_to: reply_to.map(Into::into),
    };
    alice.keep_draft(&draft("thr", None)).unwrap();
    alice.keep_draft(&draft("three", Some("one's id"))).unwrap();
    drop(alice);
    let alice = tether_core::Client::open(config.clone()).await.unwrap();
    assert_eq!(alice.drafts().unwrap(), [draft("three", Some("one's id"))]);
    alice.keep_draft(&draft(" ", None)).unwrap();
    assert_eq!(alice.drafts().unwrap(), []);
    alice.keep_draft(&draft("four", None)).unwrap();
    alice.leave(&dm).await.unwrap();
    assert_eq!(alice.drafts().unwrap(), [], "nothing can be sent there");

    let mut wrong = config;
    wrong.db_key = [9; 32];
    assert!(matches!(tether_core::Client::open(wrong).await, Err(Error::Unreadable)));
}

#[tokio::test(flavor = "multi_thread")]
async fn live_stream_delivers_without_polling() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let stream = bob.spawn_stream();
    let mut events = bob.events();
    let dm = alice.start_dm("bob").await.unwrap();
    alice.send_text(&dm, "live!").await.unwrap();
    let got = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            if let Ok(Event::Message { message, .. }) = events.recv().await
                && message.body
                    == (MessageBody::Text { text: "live!".into(), reply_to: None, link: None, emojis: Vec::new() })
            {
                return message;
            }
        }
    })
    .await
    .expect("the message arrived over the stream");
    assert_eq!(got.sender_username, "alice");
    stream.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn linked_devices_join_live_without_polling() {
    // The existing device hears about the new one over its stream and must
    // add it as soon as it can, with nothing syncing by hand.
    let server = server("").await;
    let laptop = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let dm = laptop.start_dm("bob").await.unwrap();
    let laptop_stream = laptop.spawn_stream();
    let phone = server.link(&laptop, "phone").await;
    let phone_stream = phone.spawn_stream();
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while phone.conversation(&dm).is_err() {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("the phone joined the conversation on its own");
    bob.sync().await.unwrap();
    bob.send_text(&dm, "hi phone").await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while texts(&phone, &dm) != ["bob: hi phone"] {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("the phone got bob's message");
    laptop_stream.abort();
    phone_stream.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn deleted_accounts_leave_their_conversations() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let carol = server.register("carol", "phone").await;
    let group = alice.create_group("Trio", &["bob".into(), "carol".into()]).await.unwrap();
    bob.sync().await.unwrap();
    bob.send_text(&group, "attachment incoming").await.unwrap();
    bob.send_attachment(&group, b"bob's file", "text/plain", "b.txt", None).await.unwrap();
    sync_all(&[&alice, &bob, &carol]).await;

    let deleted = server.state.db.with(|connection| tether_server::admin::delete_account(connection, "bob")).unwrap();
    // Bob's attachment, and his history backup.
    assert_eq!(deleted.map(|deleted| deleted.blobs.len()), Some(2));

    // Alice's and Carol's apps remove Bob's device from the group.
    sync_all(&[&alice, &carol]).await;
    for client in [&alice, &carol] {
        let members: Vec<String> =
            client.conversation(&group).unwrap().members.into_iter().map(|person| person.username).collect();
        assert_eq!(members.len(), 1, "{members:?}");
        assert!(notices(client, &group).contains(&"bob left.".to_string()));
    }
    alice.send_text(&group, "just us now").await.unwrap();
    carol.sync().await.unwrap();
    assert_eq!(texts(&carol, &group).last().unwrap(), "alice: just us now");
    assert!(bob.sync().await.is_err(), "bob's sessions are gone");
}

#[tokio::test(flavor = "multi_thread")]
async fn people_delete_their_own_account_and_report_others() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let chat = bob.start_dm("alice").await.unwrap();
    bob.send_text(&chat, "something nasty").await.unwrap();
    alice.sync().await.unwrap();

    let them = alice.conversation(&chat).unwrap().members[0].user_id.clone();
    alice.report(&them, "Harassment", vec!["something nasty".into()]).await.unwrap();
    assert!(alice.report("nobody", "Spam", vec![]).await.is_err());
    assert!(alice.report(&them, &"x".repeat(40_000), vec![]).await.is_err());
    let reports = || {
        server.state.db.with(|connection| {
            let mut reports =
                connection.prepare("SELECT reporter || ' ' || reported || ' ' || messages FROM reports")?;
            Ok(reports.query_map([], |row| row.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?)
        })
    };
    assert_eq!(reports().unwrap(), [r#"alice bob ["something nasty"]"#]);

    assert!(bob.delete_account("alice").await.is_err(), "only your own");
    alice.sync().await.unwrap();
    bob.delete_account("bob").await.unwrap();
    assert!(bob.sync().await.is_err(), "bob's account is gone");
    alice.sync().await.unwrap();
    assert!(alice.find_user("bob").await.is_err());
    // Deleting an account doesn't make reports about it go away.
    assert_eq!(reports().unwrap().len(), 1);
    alice.delete_account("alice").await.unwrap();
    assert!(reports().unwrap().is_empty(), "what she sent went with her account");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_in_use_keeps_the_others_quiet() {
    let server = server("").await;
    let laptop = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let chat = bob.start_dm("alice").await.unwrap();
    laptop.sync().await.unwrap();
    laptop.accept_request(&chat).unwrap();
    let phone = server.link(&laptop, "phone").await;
    sync_all(&[&laptop, &phone, &bob, &laptop, &phone]).await;

    async fn silent(from: &Client, chat: &str, to: &Client) -> bool {
        let mut events = to.events();
        from.send_text(chat, "hi").await.unwrap();
        to.sync().await.unwrap();
        loop {
            if let Event::Message { silent, .. } = events.try_recv().expect("the message came") {
                return silent;
            }
        }
    }
    let used = async |count: usize| {
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while server.state.in_use.devices().len() != count {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the server heard")
    };
    assert!(!silent(&bob, &chat, &phone).await, "nothing in use");
    laptop.set_in_use(true);
    let stream = laptop.spawn_stream();
    used(1).await;
    assert!(silent(&bob, &chat, &phone).await, "the laptop is in use");
    laptop.set_in_use(false);
    used(0).await;
    assert!(!silent(&bob, &chat, &phone).await, "not any more");
    laptop.set_in_use(true);
    used(1).await;
    assert!(!silent(&laptop, &chat, &bob).await, "only for her own devices");
    stream.abort();
    used(0).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_you_answered_or_declined_isnt_unread() {
    let livekit = fake_livekit().await;
    let server = server(&format!(
        "[livekit]\nws_url = \"wss://calls.example\"\napi_url = \"{livekit}\"\napi_key = \"key\"\napi_secret = \"{}\"\n",
        "s".repeat(32)
    ))
    .await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let dm = bob.start_dm("alice").await.unwrap();
    alice.sync().await.unwrap();
    alice.accept_request(&dm).unwrap();
    let laptop = server.link(&alice, "laptop").await;
    sync_all(&[&alice, &laptop, &bob, &alice, &laptop]).await;
    let unread = |client: &Client| client.conversation(&dm).unwrap().unread;

    for answers in [true, false] {
        for client in [&alice, &laptop] {
            client.mark_read(&dm).unwrap();
        }
        let call = bob.start_call(&dm, false).await.unwrap();
        sync_all(&[&alice, &laptop]).await;
        assert_eq!((unread(&alice), unread(&laptop)), (1, 1), "it rings");
        // What came since still is unread.
        bob.send_text(&dm, "pick up!").await.unwrap();
        sync_all(&[&alice, &laptop]).await;
        for _ in 0..2 {
            if answers {
                alice.join_call(&dm, &call.call_id).await.unwrap();
            } else {
                alice.end_call(&dm, &call.call_id, true).await.unwrap();
            }
            assert_eq!(unread(&alice), 1);
        }
        for _ in 0..50 {
            laptop.sync().await.unwrap();
            if unread(&laptop) == 1 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        assert_eq!(unread(&laptop), 1, "the other device hears of it");
        bob.end_call(&dm, &call.call_id, false).await.unwrap();
    }

    // With something older to read, there's still that, and only that.
    sync_all(&[&alice, &bob]).await;
    alice.mark_read(&dm).unwrap();
    let older = bob.send_text(&dm, "calling you").await.unwrap();
    let call = bob.start_call(&dm, false).await.unwrap();
    alice.sync().await.unwrap();
    assert_eq!(unread(&alice), 2);
    alice.join_call(&dm, &call.call_id).await.unwrap();
    assert_eq!(unread(&alice), 1);
    assert_eq!(alice.first_unread(&dm).unwrap(), Some(older.id));

    // One that nobody answered is news.
    bob.end_call(&dm, &call.call_id, false).await.unwrap();
    alice.sync().await.unwrap();
    alice.mark_read(&dm).unwrap();
    let call = bob.start_call(&dm, false).await.unwrap();
    bob.end_call(&dm, &call.call_id, false).await.unwrap();
    alice.sync().await.unwrap();
    assert_eq!(unread(&alice), 1);
}

/// Calling someone who's calling you joins their call, even if this device
/// hasn't heard of it yet: once it has, it's one you answered.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_can_be_joined_before_hearing_of_it() {
    let livekit = fake_livekit().await;
    let server = server(&format!(
        "[livekit]\nws_url = \"wss://calls.example\"\napi_url = \"{livekit}\"\napi_key = \"key\"\napi_secret = \"{}\"\n",
        "s".repeat(32)
    ))
    .await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let dm = bob.start_dm("alice").await.unwrap();
    alice.sync().await.unwrap();
    alice.accept_request(&dm).unwrap();
    sync_all(&[&alice, &bob, &alice]).await;
    alice.mark_read(&dm).unwrap();

    let call = bob.start_call(&dm, false).await.unwrap();
    common::are_in(&livekit, &[&bob]).await;
    let joined = alice.start_call(&dm, false).await.unwrap();
    assert_eq!((joined.call_id, joined.started), (call.call_id.clone(), false));
    sync_all(&[&alice, &bob]).await;
    bob.end_call(&dm, &call.call_id, false).await.unwrap();
    alice.sync().await.unwrap();
    let messages = alice.messages(&dm, None, 50).unwrap();
    let MessageBody::Call { ended, record, .. } = messages.last().unwrap().body else { panic!() };
    assert!(ended && record.joined && record.answered_at.is_some(), "{record:?}");
    assert_eq!(alice.conversation(&dm).unwrap().unread, 0);
}

/// Also when they hear of an answer and of declining it in a different order.
#[tokio::test(flavor = "multi_thread")]
async fn a_group_call_you_declined_is_declined_on_all_your_devices() {
    let livekit = fake_livekit().await;
    let server = server(&format!(
        "[livekit]\nws_url = \"wss://calls.example\"\napi_url = \"{livekit}\"\napi_key = \"key\"\napi_secret = \"{}\"\n",
        "s".repeat(32)
    ))
    .await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let carol = server.register("carol", "phone").await;
    let laptop = server.link(&alice, "laptop").await;
    let group = bob.create_group("Group", &["alice".into(), "carol".into()]).await.unwrap();
    sync_all(&[&alice, &carol]).await;
    alice.accept_request(&group).unwrap();
    carol.accept_request(&group).unwrap();
    sync_all(&[&alice, &laptop, &carol, &bob, &alice, &laptop]).await;

    let call = bob.start_call(&group, false).await.unwrap();
    sync_all(&[&alice, &carol]).await;
    carol.join_call(&group, &call.call_id).await.unwrap();
    // Her phone doesn't know yet that carol joined.
    alice.end_call(&group, &call.call_id, true).await.unwrap();
    bob.end_call(&group, &call.call_id, false).await.unwrap();
    for _ in 0..3 {
        sync_all(&[&carol, &bob, &alice, &laptop]).await;
    }
    for client in [&alice, &laptop] {
        let messages = client.messages(&group, None, 50).unwrap();
        let call = messages.iter().find(|message| matches!(message.body, MessageBody::Call { .. })).unwrap();
        assert_eq!(call.preview(), "📞 Declined call");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn calling_each_other_at_once_makes_one_call() {
    let livekit = fake_livekit().await;
    let server = server(&format!(
        "[livekit]\nws_url = \"wss://calls.example\"\napi_url = \"{livekit}\"\napi_key = \"key\"\napi_secret = \"{}\"\n",
        "s".repeat(32)
    ))
    .await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let carol = server.register("carol", "phone").await;
    let group = alice.create_group("Friends", &["bob".into(), "carol".into()]).await.unwrap();
    sync_all(&[&bob, &carol]).await;
    for client in [&bob, &carol] {
        client.accept_request(&group).unwrap();
    }
    let calls = |client: &Client| -> Vec<(String, bool)> {
        let messages = client.messages(&group, None, 50).unwrap();
        messages
            .iter()
            .filter_map(|message| match &message.body {
                MessageBody::Call { call_id, ended, .. } => Some((call_id.clone(), *ended)),
                _ => None,
            })
            .collect()
    };
    let mut raced = 0;
    for round in 0..8 {
        let mut events = carol.events();
        let (one, other) = tokio::join!(alice.start_call(&group, false), bob.start_call(&group, true));
        let (one, other) = (one.unwrap(), other.unwrap());
        assert_eq!(one.call_id, other.call_id, "round {round}");
        assert_eq!(one.key, other.key);
        assert!(one.started != other.started, "one of them started it");
        // Whatever the one that isn't there still sends.
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        sync_all(&[&alice, &bob, &carol]).await;
        for client in [&alice, &bob, &carol] {
            let here = calls(client);
            assert_eq!(here.len(), round + 1, "round {round}: {here:?}");
            assert!(here.contains(&(one.call_id.clone(), false)), "round {round}: {here:?}");
        }
        let heard: Vec<Event> = std::iter::from_fn(|| events.try_recv().ok()).collect();
        let told = |event: &&Event| matches!(event, Event::Announced { .. });
        assert_eq!(heard.iter().filter(told).count(), 1, "of one call: {heard:?}");
        assert!(!heard.iter().any(|event| matches!(event, Event::Ring { .. })));
        raced += heard.iter().any(|event| matches!(event, Event::CallEnded { .. })) as usize;
        alice.end_call(&group, &one.call_id, false).await.unwrap();
        sync_all(&[&bob, &carol]).await;
        // Out of the way of the next.
        reqwest::get(format!("{livekit}/everyone-left")).await.unwrap();
    }
    eprintln!("raced {raced} times");
}

#[tokio::test]
async fn apps_hear_of_newer_releases_from_the_server() {
    let server = common::server("").await;
    let ana = server.register("ana", "laptop").await;
    assert_eq!(ana.newer_release("0.1.0").await.unwrap(), None, "nothing known yet");

    server.state.releases.set(Some(tether_core::Release {
        version: "0.2.0".into(),
        page_url: "https://example.org/releases/v0.2.0".into(),
        windows_url: Some("https://example.org/Tether-0.2.0-setup.exe".into()),
        linux_url: None,
        android_url: None,
    }));
    let newer = ana.newer_release("0.1.0").await.unwrap().expect("0.2.0 is newer");
    assert_eq!(newer.version, "0.2.0");
    assert_eq!(ana.newer_release("0.2.0").await.unwrap(), None, "already up to date");
}

#[tokio::test(flavor = "multi_thread")]
async fn photos_go_without_the_place() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    let photo = |place: &str| {
        let about = format!(r#"<x exif:GPSLatitude="{place}" tiff:Make="Pear">"#);
        [b"\xff\xd8\xff\xe1", &(about.len() as u16 + 2).to_be_bytes()[..], about.as_bytes(), b"\xff\xd9"].concat()
    };
    let taken = alice.send_attachment(&dm, &photo("52,31.2N"), "image/jpeg", "lake.jpg", None).await.unwrap();
    let MessageBody::Attachment(taken) = &taken.body else { panic!("not an attachment") };
    assert_eq!(bob.download_attachment(taken).await.unwrap(), photo("        "));
}

/// A log, say: nobody should have to cut it up, or save it somewhere first.
#[tokio::test(flavor = "multi_thread")]
async fn a_text_too_long_for_a_message_goes_as_a_file() {
    fn file(message: &Message) -> &Attachment {
        let MessageBody::Attachment(attachment) = &message.body else { panic!("{:?}", message.body.preview()) };
        attachment
    }
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    let question = alice.send_text(&dm, "what does it say?").await.unwrap();

    // As much as fits is a message, whatever comes after it.
    let most = "x".repeat(MAX_TEXT_SIZE);
    let sent = alice.send_text(&dm, &format!("{most}\n \n")).await.unwrap();
    assert!(matches!(&sent.body, MessageBody::Text { text, .. } if *text == most));
    let log = format!("{}\nthe énd", "18:41:02 [main/INFO]: Loading 212 mods\n".repeat(2000));
    let id = "0123456789abcdef0123456789abcdef";
    let sent = alice.send_as(Some(id), &dm, &format!("{log}\n"), Some(&question.id)).await.unwrap();
    assert_eq!((sent.id.as_str(), file(&sent).reply_to.as_ref()), (id, Some(&question.id)));
    // A box that it's pasted into has it as a file right away.
    assert!(pasted_as_file("", &log) && pasted_as_file(&most, &most[..1001]) && pasted_as_file("x", &most));
    assert!(!pasted_as_file("", &most) && !pasted_as_file(&most, &most[..1000]));
    // Nothing but spaces is still nothing.
    assert!(matches!(alice.send_text(&dm, &" ".repeat(MAX_TEXT_SIZE + 1)).await, Err(Error::Invalid(_))));
    // And a message can't become a file.
    assert!(matches!(alice.edit_message(&dm, &question.id, &log).await, Err(Error::Invalid(_))));
    // With other files it's one of them.
    let picture = || NewFile { name: "a.bin".into(), mime: "a/b".into(), content: Content::Bytes(b"abc".to_vec()) };
    alice.send_files(&dm, vec![picture()], Some(&log), None).await.unwrap();
    alice.send_files(&dm, vec![picture()], Some(&most), None).await.unwrap();

    bob.sync().await.unwrap();
    let messages = bob.messages(&dm, None, 50).unwrap();
    let there: Vec<&Attachment> = messages[2..].iter().map(file).collect();
    let names: Vec<&str> = there.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(names, ["Message.txt", "a.bin", "Message.txt", "a.bin"]);
    for long in [there[0], there[2]] {
        assert_eq!((long.mime.as_str(), &long.caption), ("text/plain", &None));
        assert_eq!(bob.download_attachment(long).await.unwrap(), log.as_bytes());
    }
    assert_eq!(there[1].caption, None);
    assert_eq!(there[1].album.as_ref().map(|album| &album.id), there[2].album.as_ref().map(|album| &album.id));
    assert_eq!(there[3].caption.as_deref(), Some(most.as_str()));
}

#[tokio::test(flavor = "multi_thread")]
async fn devices_keep_files() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    let photo = b"a-very-private-photo ".repeat(50);
    let sent = alice.send_attachment(&dm, &photo, "image/png", "photo.png", None).await.unwrap();
    let MessageBody::Attachment(attachment) = &sent.body else { panic!("not an attachment") };
    bob.sync().await.unwrap();
    let kept = |name: &str| walk(&server.client_config(name).data_dir.join("attachments"));

    // Nothing from strangers; then it's fetched before anyone looks.
    bob.fetch_media(&dm).await.unwrap();
    assert!(!server.client_config("bob-phone").data_dir.join("attachments").exists());
    bob.accept_request(&dm).unwrap();
    bob.fetch_media(&dm).await.unwrap();
    assert_eq!((kept("bob-phone").len(), kept("alice-laptop").len()), (1, 1));
    let file = kept("bob-phone").pop().unwrap();
    assert!(!std::fs::read(&file).unwrap().windows(12).any(|part| part == b"very-private"), "kept encrypted");

    // A damaged copy is fetched again.
    std::fs::write(&file, b"damaged").unwrap();
    assert_eq!(bob.download_attachment(attachment).await.unwrap(), photo);

    // Both still have it when the server doesn't.
    std::fs::remove_file(server.data_dir().join("blobs").join(&attachment.blob_id)).unwrap();
    assert_eq!(bob.download_attachment(attachment).await.unwrap(), photo);
    assert_eq!(alice.download_attachment(attachment).await.unwrap(), photo);

    // A real picture comes with its size.
    let png = [b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\x02\x80\0\0\x01\xe0".as_slice(), &[0; 40]].concat();
    let picture = alice.send_attachment(&dm, &png, "image/png", "real.png", None).await.unwrap();
    bob.sync().await.unwrap();
    let MessageBody::Attachment(picture) = &picture.body else { panic!("not an attachment") };
    assert_eq!(picture.dimensions(), Some((640, 480)));
    // One from an app that didn't say is measured once it's here.
    let mut old = picture.clone();
    (old.width, old.height) = (None, None);
    assert_eq!(bob.media_size(&old), None);
    bob.download_attachment(&old).await.unwrap();
    assert_eq!(bob.media_size(&old), Some((640, 480)));

    // Deleting the message deletes the copies.
    alice.delete_message(&dm, &sent.id).await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!((kept("bob-phone").len(), kept("alice-laptop").len()), (1, 1), "only the other picture is left");
}

#[tokio::test(flavor = "multi_thread")]
async fn link_codes_are_short_and_a_typo_fails_safely() {
    let server = server("").await;
    let laptop = server.register("alice", "laptop").await;

    // Typed with a mistake: the new device refuses, and nothing links.
    let pending = Client::begin_link(server.client_config("alice-phone"), "phone", "cli").await.unwrap();
    let code = pending.code();
    assert_eq!(code.len(), 14, "1234-5678-9012: {code}");
    let mut wrong: Vec<char> = code.chars().collect();
    wrong[13] = if wrong[13] == '0' { '1' } else { '0' };
    let wrong: String = wrong.into_iter().collect();
    let waiting = tokio::spawn(pending.wait());
    laptop.approve_link(&wrong).await.unwrap();
    let Err(error) = waiting.await.unwrap() else { panic!("a mistyped code must not link") };
    assert!(error.to_string().contains("typed wrong"), "{error}");
    assert!(laptop.approve_link("1234-5678").await.is_err(), "too short");

    // Typed with spaces instead of dashes: links.
    let pending = Client::begin_link(server.client_config("alice-phone2"), "phone", "cli").await.unwrap();
    let spaced = pending.code().replace('-', " ");
    let waiting = tokio::spawn(pending.wait());
    laptop.approve_link(&spaced).await.unwrap();
    let phone = waiting.await.unwrap().unwrap();
    assert_eq!(phone.account().username, "alice");
}

#[tokio::test(flavor = "multi_thread")]
async fn usernames_can_change() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let alice_phone = server.link(&alice, "phone").await;
    let bob = server.register("bob", "laptop").await;
    let dm = bob.start_dm("alice").await.unwrap();
    bob.send_text(&dm, "hi").await.unwrap();
    sync_all(&[&alice, &alice_phone, &bob]).await;
    alice.accept_request(&dm).unwrap();
    alice.send_text(&dm, "hello from alice").await.unwrap();
    sync_all(&[&alice, &alice_phone, &bob]).await;

    alice.change_username("@Alicia").await.unwrap();
    assert_eq!(alice.account().username, "alicia");
    sync_all(&[&alice_phone, &bob]).await;
    sync_all(&[&alice_phone, &bob]).await;
    assert_eq!(alice_phone.account().username, "alicia", "her other devices follow");
    assert_eq!(bob.conversation(&dm).unwrap().title, "alicia", "the people she talks to see it");
    let from_her = bob.messages(&dm, None, 10).unwrap().into_iter().find(|m| !m.outgoing).unwrap();
    assert_eq!(from_her.sender_username, "alicia", "her old messages too");
    assert!(bob.find_user("alicia").await.is_ok());
    assert!(bob.find_user("alice").await.is_err(), "the old name no longer finds her");

    // A device that missed the news (no conversation to hear it in) catches
    // up when it next starts.
    let dora = server.register("dora", "laptop").await;
    let dora_phone = server.link(&dora, "phone").await;
    dora.change_username("dorothy").await.unwrap();
    dora_phone.sync().await.unwrap();
    drop(dora_phone);
    let reopened = Client::open(server.client_config("dora-phone")).await.unwrap();
    reopened.sync().await.unwrap();
    assert_eq!(reopened.account().username, "dorothy");

    // The old name stays hers for a while, so nobody can pose as her.
    let taken = Client::register(server.client_config("mallory"), "alice", "x", "cli", None).await;
    assert!(matches!(taken, Err(Error::Server { status: 409, .. })), "{taken:?}");
    let taken = bob.change_username("alice").await;
    assert!(matches!(taken, Err(Error::Server { status: 409, .. })), "{taken:?}");
    // Once a week.
    let again = alice.change_username("alice2").await;
    assert!(matches!(again, Err(Error::Server { status: 429, .. })), "{again:?}");
    assert!(bob.change_username("9lives").await.is_err(), "the usual rules");
}

#[tokio::test(flavor = "multi_thread")]
async fn new_accounts_reach_few_new_people_a_day() {
    let server = server("[signup]\nnew_people_first_day = 2\n").await;
    let spammer = server.register("spammer", "x").await;
    let mut people = Vec::new();
    for name in ["ann", "ben", "cat"] {
        people.push(server.register(name, "x").await);
    }
    let first = spammer.start_dm("ann").await.unwrap();
    spammer.start_dm("ben").await.unwrap();
    let third = spammer.start_dm("cat").await;
    assert!(matches!(third, Err(Error::Server { status: 429, .. })), "{third:?}");
    // People already in a conversation together don't count.
    spammer.send_text(&first, "still fine").await.unwrap();
    let group = spammer.create_group("pals", &["ann".to_owned(), "ben".to_owned()]).await;
    assert!(group.is_ok(), "{group:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn pinned_chats_come_first_and_muting_is_remembered() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let _bob = server.register("bob", "phone").await;
    let _carol = server.register("carol", "phone").await;
    let _dave = server.register("dave", "phone").await;
    let bob = alice.start_dm("bob").await.unwrap();
    alice.send_text(&bob, "first").await.unwrap();
    let carol = alice.start_dm("carol").await.unwrap();
    alice.send_text(&carol, "second").await.unwrap();
    let order = || alice.conversations().unwrap().into_iter().map(|chat| chat.title).collect::<Vec<_>>();
    assert_eq!(order(), ["carol", "bob"]);

    alice.set_pinned(&bob, true).unwrap();
    alice.send_text(&carol, "third").await.unwrap();
    assert_eq!(order(), ["bob", "carol"], "newer messages don't pass a pinned chat");
    assert!(alice.conversation(&bob).unwrap().pinned && !alice.conversation(&carol).unwrap().pinned);

    // In the order they were put in, whatever's new in them.
    alice.set_pinned(&carol, true).unwrap();
    assert_eq!(order(), ["carol", "bob"]);
    alice.order_pinned(&[bob.clone(), carol.clone()]).unwrap();
    alice.send_text(&carol, "fourth").await.unwrap();
    assert_eq!(order(), ["bob", "carol"]);
    let dave = alice.start_dm("dave").await.unwrap();
    alice.send_text(&dave, "fifth").await.unwrap();
    assert_eq!(order(), ["bob", "carol", "dave"], "one that isn't pinned stays under them");
    alice.set_pinned(&dave, true).unwrap();
    assert_eq!(order(), ["bob", "carol", "dave"], "and so does one pinned later");
    alice.set_pinned(&dave, false).unwrap();
    alice.order_pinned(std::slice::from_ref(&dave)).unwrap();
    assert!(!alice.conversation(&dave).unwrap().pinned, "that doesn't pin it");
    alice.set_pinned(&carol, false).unwrap();
    alice.set_pinned(&bob, false).unwrap();
    assert_eq!(order(), ["dave", "carol", "bob"]);

    // What the app keeps for itself is the last thing it said.
    assert_eq!(alice.kept("open").unwrap(), None);
    alice.keep("open", &bob).unwrap();
    alice.keep("open", &carol).unwrap();
    assert_eq!(alice.kept("open").unwrap(), Some(carol.clone()));

    // Whoever was made louder or quieter in a call is so in the next one, too.
    let volumes = || {
        let mut volumes: Vec<_> = alice.volumes().unwrap().into_iter().collect();
        volumes.sort_by(|a, b| a.0.cmp(&b.0));
        volumes
    };
    let (bobs, screen) = (volume_of("bob", false), volume_of("bob", true));
    alice.keep("volumes", "7").unwrap(); // something else
    assert!(volumes().is_empty());
    alice.remember_volume(&bobs, 0.95).unwrap();
    alice.remember_volume(&bobs, 1.55).unwrap();
    alice.remember_volume(&screen, 0.05f32.into()).unwrap();
    alice.remember_volume("100%_", 9.0).unwrap();
    assert_eq!(volumes(), [("100%_".to_owned(), 2.0), (bobs.clone(), 1.55), (screen.clone(), 0.05)]);
    // Those who are heard as they're sent need no note, and nobody stays silent.
    alice.remember_volume(&bobs, 1.0).unwrap();
    assert_eq!(volumes(), [("100%_".to_owned(), 2.0), (screen.clone(), 0.05)]);
    alice.remember_volume(&screen, 0.0).unwrap();
    alice.remember_volume("100%_", f64::NAN).unwrap();
    assert!(volumes().is_empty());
    assert_eq!(alice.kept("open").unwrap(), Some(carol.clone()));

    // Marked as unread, a chat stands out until it's read, without a number.
    let marked = || (alice.conversation(&bob).unwrap().marked_unread, alice.unread_total().unwrap());
    assert_eq!(marked(), (false, 0));
    alice.mark_unread(&bob).unwrap();
    assert_eq!(marked(), (true, 1));
    assert_eq!(alice.conversation(&bob).unwrap().unread, 0);
    assert_eq!(alice.first_unread(&bob).unwrap(), None, "it opens at its end, as before");
    alice.mark_read(&bob).unwrap();
    assert_eq!(marked(), (false, 0));

    alice.set_muted(&carol, true, None).unwrap();
    assert!(alice.conversation(&carol).unwrap().muted && !alice.conversation(&bob).unwrap().muted);
    alice.set_muted(&carol, false, None).unwrap();
    assert!(!alice.conversation(&carol).unwrap().muted);
}

/// Someone coming back after a while reads what happened in the order it did.
#[tokio::test(flavor = "multi_thread")]
async fn who_left_is_written_where_it_happened() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let carol = server.register("carol", "phone").await;
    let group = alice.create_group("Trip", &["bob".into(), "carol".into()]).await.unwrap();
    alice.send_text(&group, "hi").await.unwrap();
    sync_all(&[&alice, &bob, &carol]).await;
    alice.mark_read(&group).unwrap();

    carol.leave(&group).await.unwrap();
    bob.sync().await.unwrap();
    bob.rename_group(&group, "Shorter trip").await.unwrap();
    bob.send_text(&group, "just us two").await.unwrap();

    alice.sync().await.unwrap();
    let shown: Vec<String> = alice
        .messages(&group, None, 10)
        .unwrap()
        .into_iter()
        .filter_map(|message| match message.body {
            MessageBody::Text { text, .. } | MessageBody::Notice { text } => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(shown, ["hi", "carol left.", "bob renamed the group to “Shorter trip”.", "just us two"]);
    assert_eq!(alice.conversation(&group).unwrap().unread, 1, "only the message is to be read");
}
