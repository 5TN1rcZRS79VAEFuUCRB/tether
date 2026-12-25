//! Everyone in a conversation knows what it is and what it's called.

mod common;

use common::*;
use tether_core::ConversationKind;

/// The new name goes to those who are in the group at that moment, and
/// whoever adds someone just then tells them the one it knows.
#[tokio::test(flavor = "multi_thread")]
async fn someone_added_while_a_group_is_renamed_hears_the_new_name() {
    let server = server("").await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let carol = server.register("carol", "phone").await;
    let group = alice.create_group("Trip", &["bob".into()]).await.unwrap();
    sync_all(&[&alice, &bob]).await;

    alice.rename_group(&group, "Road trip").await.unwrap();
    // Bob hears of that only once he has added carol.
    let phone = bob.account().device_id;
    let late = server.database().execute("UPDATE inbox SET device_id = 'late' WHERE device_id = ?1", [&phone]).unwrap();
    assert_eq!(late, 1);
    bob.add_members(&group, &["carol".into()]).await.unwrap();
    server.database().execute("UPDATE inbox SET device_id = ?1 WHERE device_id = 'late'", [&phone]).unwrap();
    sync_all(&[&bob, &alice, &carol]).await;
    for client in [&alice, &bob, &carol] {
        assert_eq!(client.conversation(&group).unwrap().title, "Road trip", "{}", client.account().username);
    }
}

/// A phone can add a laptop just linked to a conversation before it has
/// heard itself what that is.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_doesnt_know_what_a_conversation_is_doesnt_say() {
    let server = server("").await;
    let line = BadConnection::to(&server).await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register_over(&line, "bob", "phone").await;
    // Bob's connection breaks off when he's about to say it.
    line.lose_next("/messages", Lost::Request);
    let group = bob.create_group("Trip", &["alice".into()]).await.unwrap();
    line.lose_next("/messages", Lost::Request);
    assert!(bob.start_dm("alice").await.is_err());
    assert!(line.all_lost());
    alice.sync().await.unwrap();
    assert_eq!(alice.conversation(&group).unwrap().kind, ConversationKind::Pending);

    let laptop = server.link(&alice, "laptop").await;
    for _ in 0..2 {
        sync_all(&[&alice, &laptop, &bob]).await;
    }
    for (client, other) in [(&alice, "bob"), (&laptop, "bob"), (&bob, "alice")] {
        let mut chats: Vec<_> =
            client.conversations().unwrap().into_iter().map(|chat| (chat.title, chat.kind)).collect();
        chats.sort_by(|(one, _), (other, _)| one.cmp(other));
        assert_eq!(chats, [("Trip".into(), ConversationKind::Group), (other.into(), ConversationKind::Dm)]);
    }
}
