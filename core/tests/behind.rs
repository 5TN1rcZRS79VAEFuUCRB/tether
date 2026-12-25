//! A device that missed a change to a group gets back in (see behind.rs).

mod common;

use common::*;
use tether_core::{Client, ConversationState, MessageStatus};

/// The next changes to a group never get to a device: it lost them, say
/// while its disk was full.
fn lose_changes(server: &TestServer, client: &Client) {
    let lost = server
        .database()
        .execute("DELETE FROM inbox WHERE kind = 'commit' AND device_id = ?1", [&client.account().device_id])
        .unwrap();
    assert!(lost > 0, "there was one to lose");
}

fn warned(client: &Client, conversation: &str) -> bool {
    client.conversation(conversation).unwrap().warning.is_some_and(|warning| warning.contains("missed something"))
}

/// Who it says came or went.
fn news(client: &Client, conversation: &str) -> Vec<String> {
    notices(client, conversation)
        .into_iter()
        .filter(|text| text.ends_with("left.") || text.ends_with("joined.") || text.contains("longer"))
        .collect()
}

async fn settle(clients: &[&Client]) {
    for _ in 0..3 {
        sync_all(clients).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_missed_a_change_gets_back_into_the_group() {
    let server = server("").await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let carol = server.register("carol", "phone").await;
    let dave = server.register("dave", "phone").await;
    let group = alice.create_group("Trip", &["bob".into(), "carol".into()]).await.unwrap();
    sync_all(&[&bob, &carol]).await;
    bob.accept_request(&group).unwrap();
    carol.accept_request(&group).unwrap();
    settle(&[&alice, &bob, &carol]).await;

    alice.add_members(&group, &["dave".into()]).await.unwrap();
    lose_changes(&server, &carol);
    bob.sync().await.unwrap();
    bob.send_text(&group, "who's driving?").await.unwrap();
    // What she writes waits, rather than being lost.
    let hers = carol.send_text(&group, "I can").await.unwrap();
    assert_eq!(hers.status, MessageStatus::Sending);
    carol.sync().await.unwrap();
    assert!(warned(&carol, &group), "she's told");
    assert!(!carol.anything_to_send().unwrap(), "nothing that can go now");
    carol.rename_group(&group, "Road trip").await.unwrap();

    settle(&[&carol, &alice, &bob, &dave]).await;
    assert!(!warned(&carol, &group));
    assert_eq!(texts(&bob, &group), ["bob: who's driving?", "carol: I can"]);
    for client in [&alice, &bob, &carol] {
        assert_eq!(client.conversation(&group).unwrap().title, "Road trip", "{}", client.account().username);
        assert_eq!(client.conversation(&group).unwrap().members.len(), 3);
    }
    bob.send_text(&group, "great").await.unwrap();
    dave.sync().await.unwrap();
    dave.accept_request(&group).unwrap();
    dave.send_text(&group, "hi all").await.unwrap();
    settle(&[&carol, &alice, &bob, &dave]).await;
    assert_eq!(texts(&carol, &group), ["carol: I can", "bob: great", "dave: hi all"]);
    // For the others nobody came or went but dave.
    for client in [&alice, &bob] {
        assert_eq!(news(client, &group), ["dave joined."]);
    }
    assert_eq!(notices(&carol, &group), ["Some messages from before this may be missing on this device."]);
    // The conversation to ask in shows only once somebody writes there.
    for client in [&alice, &bob, &carol] {
        assert_eq!(client.conversations().unwrap().len(), 1);
    }

    // It's news again when she really goes.
    carol.leave(&group).await.unwrap();
    settle(&[&alice, &bob]).await;
    assert_eq!(news(&bob, &group), ["dave joined.", "carol left."]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_direct_conversation_recovers_as_well() {
    let server = server("").await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    bob.sync().await.unwrap();
    bob.accept_request(&dm).unwrap();
    settle(&[&alice, &bob]).await;
    bob.send_text(&dm, "before").await.unwrap();
    alice.sync().await.unwrap();

    // Bob gets a second device, which alice's never hears of.
    let laptop = server.link(&bob, "laptop").await;
    settle(&[&bob, &laptop]).await;
    lose_changes(&server, &alice);
    bob.send_text(&dm, "one").await.unwrap();
    alice.sync().await.unwrap();
    assert!(warned(&alice, &dm));
    settle(&[&alice, &bob, &laptop]).await;
    let here = alice.conversations().unwrap();
    assert_eq!(here.len(), 1, "one conversation with bob");
    let here = &here[0].id;
    let there = bob.conversations().unwrap();
    assert_eq!((there.len(), &there[0].id), (1, here), "the same one for both");
    assert!(!warned(&alice, here));
    bob.send_text(here, "two").await.unwrap();
    laptop.sync().await.unwrap();
    laptop.send_text(here, "three").await.unwrap();
    alice.sync().await.unwrap();
    alice.send_text(here, "four").await.unwrap();
    settle(&[&alice, &bob, &laptop]).await;
    assert_eq!(texts(&alice, here), ["bob: before", "bob: two", "bob: three", "alice: four"]);
    assert_eq!(texts(&bob, here), ["bob: before", "bob: one", "bob: two", "bob: three", "alice: four"]);
    assert_eq!(texts(&laptop, here), texts(&bob, here));
    assert_eq!(news(&bob, here), Vec::<String>::new());
}

/// Your other device does it, also when nobody else is around, and has what
/// was missed.
#[tokio::test(flavor = "multi_thread")]
async fn your_other_device_puts_it_back() {
    let server = server("").await;
    let alice = server.register("alice", "phone").await;
    let laptop = server.link(&alice, "laptop").await;
    let bob = server.register("bob", "phone").await;
    let _carol = server.register("carol", "phone").await;
    let group = alice.create_group("Trip", &["bob".into()]).await.unwrap();
    let other = alice.create_group("Work", &["bob".into()]).await.unwrap();
    settle(&[&alice, &laptop, &bob]).await;
    bob.accept_request(&group).unwrap();
    bob.accept_request(&other).unwrap();
    settle(&[&bob, &alice, &laptop]).await;

    alice.add_members(&group, &["carol".into()]).await.unwrap();
    lose_changes(&server, &laptop);
    alice.send_text(&group, "welcome").await.unwrap();
    laptop.sync().await.unwrap();
    assert!(warned(&laptop, &group));
    assert!(!warned(&laptop, &other));
    settle(&[&alice, &laptop]).await;
    assert!(!warned(&laptop, &group));
    laptop.send_text(&group, "from my laptop").await.unwrap();
    alice.share_history_now(true).await.unwrap();
    laptop.share_history_now(false).await.unwrap();
    assert_eq!(texts(&laptop, &group), ["alice: welcome", "alice: from my laptop"]);
    bob.sync().await.unwrap();
    assert_eq!(texts(&bob, &group), ["alice: welcome", "alice: from my laptop"]);
    assert_eq!(news(&bob, &group), ["carol joined."]);
}

/// What's written in other chats goes also when it only turns out on sending
/// that this device lost track of some.
#[tokio::test(flavor = "multi_thread")]
async fn other_chats_dont_wait_for_it() {
    let server = server("").await;
    let line = BadConnection::to(&server).await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register_over(&line, "bob", "phone").await;
    let carol = server.register("carol", "phone").await;
    let mut groups = Vec::new();
    for name in ["Trip", "Work", "Family"] {
        groups.push(alice.create_group(name, &["bob".into(), "carol".into()]).await.unwrap());
    }
    settle(&[&alice, &bob]).await;
    for group in &groups {
        bob.accept_request(group).unwrap();
    }
    settle(&[&bob, &alice]).await;

    line.set_offline(true);
    for group in &groups {
        bob.send_text(group, "hi").await.unwrap();
    }
    for group in &groups[..2] {
        alice.remove_member(group, &carol.account().user_id).await.unwrap();
    }
    lose_changes(&server, &bob);
    line.set_offline(false);
    bob.finish_sending().await.unwrap();
    alice.sync().await.unwrap();
    assert_eq!(texts(&alice, &groups[2]), ["bob: hi"]);
    settle(&[&bob, &alice]).await;
    for group in &groups {
        assert_eq!(texts(&alice, group), ["bob: hi"]);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_group_can_be_left_also_after_missing_a_change() {
    let server = server("").await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let _carol = server.register("carol", "phone").await;
    let group = alice.create_group("Trip", &["bob".into()]).await.unwrap();
    bob.sync().await.unwrap();
    bob.accept_request(&group).unwrap();
    settle(&[&alice, &bob]).await;
    alice.add_members(&group, &["carol".into()]).await.unwrap();
    lose_changes(&server, &bob);
    bob.leave(&group).await.unwrap();
    assert_eq!(bob.conversation(&group).unwrap().state, ConversationState::Left);
    settle(&[&bob, &alice]).await;
    settle(&[&bob, &alice]).await;
    assert_eq!(bob.conversation(&group).unwrap().state, ConversationState::Left);
    let there: Vec<String> =
        alice.conversation(&group).unwrap().members.into_iter().map(|person| person.username).collect();
    assert_eq!(there, ["carol"]);
}

/// Someone who isn't in a group can't get in by asking.
#[tokio::test(flavor = "multi_thread")]
async fn a_member_who_was_taken_out_stays_out() {
    let server = server("").await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let _carol = server.register("carol", "phone").await;
    let group = alice.create_group("Trip", &["bob".into()]).await.unwrap();
    let dm = alice.start_dm("bob").await.unwrap();
    bob.sync().await.unwrap();
    bob.accept_request(&group).unwrap();
    bob.accept_request(&dm).unwrap();
    settle(&[&alice, &bob]).await;
    alice.add_members(&group, &["carol".into()]).await.unwrap();
    lose_changes(&server, &bob);
    alice.remove_member(&group, &bob.account().user_id).await.unwrap();
    alice.send_text(&dm, "sorry").await.unwrap();
    settle(&[&bob, &alice, &bob]).await;
    assert_eq!(bob.conversation(&group).unwrap().state, ConversationState::Left);
    assert_eq!(news(&bob, &group), ["You're no longer in this conversation."]);
    assert_eq!(alice.conversation(&group).unwrap().members.len(), 1);
    assert_eq!(texts(&bob, &dm), ["alice: sorry"]);
}

/// The conversation it was asked in is an ordinary one once somebody writes
/// there, also for a device that came later.
#[tokio::test(flavor = "multi_thread")]
async fn writing_where_it_was_asked_works_like_anywhere() {
    let server = server("").await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let _carol = server.register("carol", "phone").await;
    let group = alice.create_group("Trip", &["bob".into()]).await.unwrap();
    bob.sync().await.unwrap();
    bob.accept_request(&group).unwrap();
    settle(&[&alice, &bob]).await;
    alice.add_members(&group, &["carol".into()]).await.unwrap();
    lose_changes(&server, &bob);
    alice.send_text(&group, "hi").await.unwrap();
    settle(&[&bob, &alice]).await;
    assert!(!warned(&bob, &group));
    let laptop = server.link(&alice, "laptop").await;
    settle(&[&alice, &laptop, &bob]).await;
    for client in [&alice, &bob, &laptop] {
        assert_eq!(client.conversations().unwrap().len(), 1, "{}", client.account().username);
    }

    let dm = bob.start_dm("alice").await.unwrap();
    bob.send_text(&dm, "just us").await.unwrap();
    settle(&[&alice, &laptop, &bob]).await;
    laptop.send_text(&dm, "yes?").await.unwrap();
    settle(&[&alice, &laptop, &bob]).await;
    for client in [&alice, &bob] {
        assert_eq!(client.conversations().unwrap().len(), 2);
        assert_eq!(texts(client, &dm), ["bob: just us", "alice: yes?"]);
    }
}

/// The answer to a change of its own got lost, and so did the change of
/// someone else's that was made instead: then it thinks its own was made, and
/// goes on in a group that only it is in.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_went_its_own_way_gets_back() {
    let server = server("").await;
    let line = BadConnection::to(&server).await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register_over(&line, "bob", "phone").await;
    let _carol = server.register("carol", "phone").await;
    let _dave = server.register("dave", "phone").await;
    let group = alice.create_group("Trip", &["bob".into()]).await.unwrap();
    bob.sync().await.unwrap();
    bob.accept_request(&group).unwrap();
    settle(&[&alice, &bob]).await;

    line.lose_next(&format!("/v1/groups/{group}/commit"), Lost::Request);
    bob.add_members(&group, &["carol".into()]).await.ok();
    assert!(line.all_lost());
    alice.add_members(&group, &["dave".into()]).await.unwrap();
    lose_changes(&server, &bob);
    bob.sync().await.unwrap();
    // It's just as far, but in other company.
    settle(&[&bob, &alice]).await;
    settle(&[&bob, &alice]).await;
    let people = |client: &Client| -> Vec<String> {
        let members = client.conversation(&group).unwrap().members;
        members.into_iter().map(|person| person.username).filter(|name| name != "alice" && name != "bob").collect()
    };
    assert_eq!(people(&bob), people(&alice));
    alice.send_text(&group, "hello?").await.unwrap();
    bob.send_text(&group, "here").await.unwrap();
    settle(&[&bob, &alice]).await;
    assert_eq!(texts(&alice, &group), ["alice: hello?", "bob: here"]);
    assert_eq!(texts(&bob, &group), ["alice: hello?", "bob: here"]);
}

/// Taken out while it couldn't hear so.
#[tokio::test(flavor = "multi_thread")]
async fn someone_taken_out_unheard_finds_out_on_writing() {
    let server = server("").await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let group = alice.create_group("Trip", &["bob".into()]).await.unwrap();
    bob.sync().await.unwrap();
    bob.accept_request(&group).unwrap();
    settle(&[&alice, &bob]).await;
    alice.remove_member(&group, &bob.account().user_id).await.unwrap();
    lose_changes(&server, &bob);
    let message = bob.send_text(&group, "hello?").await.unwrap();
    settle(&[&bob]).await;
    assert_eq!(bob.conversation(&group).unwrap().state, ConversationState::Left);
    assert_eq!(bob.message(&group, &message.id).unwrap().unwrap().status, MessageStatus::Failed);
    assert_eq!(news(&bob, &group), ["You're no longer in this conversation."]);
}

/// It asks everybody who may be there to do it, in as many conversations as
/// it takes: whoever hears of it late lets it be.
#[tokio::test(flavor = "multi_thread")]
async fn it_is_put_back_once() {
    let server = server("").await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let carol = server.register("carol", "phone").await;
    let dave = server.register("dave", "phone").await;
    let group = alice.create_group("Trip", &["bob".into(), "carol".into()]).await.unwrap();
    let other = alice.create_group("Work", &["bob".into(), "carol".into()]).await.unwrap();
    settle(&[&alice, &bob, &carol]).await;
    for client in [&bob, &carol] {
        client.accept_request(&group).unwrap();
        client.accept_request(&other).unwrap();
    }
    settle(&[&alice, &bob, &carol]).await;

    alice.add_members(&group, &["dave".into()]).await.unwrap();
    lose_changes(&server, &bob);
    alice.send_text(&group, "hi").await.unwrap();
    bob.sync().await.unwrap();
    assert!(warned(&bob, &group));
    // Carol hears of the change, but not that bob asks, until alice has put him back.
    let to_carol = "device_id = ?1 AND kind = 'message' AND group_id = ?2";
    let ids = [&carol.account().device_id, &other];
    let there = server.database();
    let asked: i64 =
        there.query_row(&format!("SELECT COUNT(*) FROM inbox WHERE {to_carol}"), ids, |row| row.get(0)).unwrap();
    assert_eq!(asked, 1);
    alice.sync().await.unwrap();
    there.execute(&format!("UPDATE inbox SET seq = (SELECT MAX(seq) + 1 FROM inbox) WHERE {to_carol}"), ids).unwrap();
    // Numbers aren't given twice.
    there.execute("UPDATE sqlite_sequence SET seq = seq + 1 WHERE name = 'inbox'", []).unwrap();
    drop(there);
    let epoch = || -> i64 {
        server.database().query_row("SELECT epoch FROM groups WHERE group_id = ?1", [&group], |row| row.get(0)).unwrap()
    };
    let before = epoch();
    bob.sync().await.unwrap();
    assert!(!warned(&bob, &group));
    settle(&[&carol, &bob, &alice]).await;
    assert_eq!(epoch(), before, "nobody took him out again");
    bob.send_text(&group, "back").await.unwrap();
    settle(&[&carol, &alice]).await;
    assert_eq!(texts(&carol, &group), ["alice: hi", "bob: back"]);

    // When it happens again he's put back again.
    alice.remove_member(&group, &dave.account().user_id).await.unwrap();
    lose_changes(&server, &bob);
    alice.send_text(&group, "just us").await.unwrap();
    bob.sync().await.unwrap();
    assert!(warned(&bob, &group));
    settle(&[&carol, &alice, &bob]).await;
    assert!(!warned(&bob, &group));
}

/// Both of someone's devices missed the same, and the only one they talk to
/// elsewhere has left the group since.
#[tokio::test(flavor = "multi_thread")]
async fn it_asks_someone_who_is_still_there() {
    let server = server("").await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let laptop = server.link(&bob, "laptop").await;
    let carol = server.register("carol", "phone").await;
    let dm = bob.start_dm("carol").await.unwrap();
    bob.send_text(&dm, "hi carol").await.unwrap();
    let group = alice.create_group("Trip", &["bob".into(), "carol".into()]).await.unwrap();
    settle(&[&alice, &bob, &laptop, &carol]).await;
    bob.accept_request(&group).unwrap();
    carol.accept_request(&dm).unwrap();
    settle(&[&alice, &bob, &laptop, &carol]).await;

    alice.remove_member(&group, &carol.account().user_id).await.unwrap();
    for client in [&bob, &laptop] {
        lose_changes(&server, client);
    }
    alice.send_text(&group, "just the two of us").await.unwrap();
    for client in [&bob, &laptop] {
        client.sync().await.unwrap();
        assert!(warned(client, &group));
    }
    settle(&[&carol, &alice, &bob, &laptop]).await;
    for client in [&bob, &laptop] {
        assert!(!warned(client, &group));
        assert_eq!(client.conversations().unwrap().len(), 2);
    }
    laptop.send_text(&group, "so it is").await.unwrap();
    settle(&[&alice, &bob]).await;
    assert_eq!(texts(&alice, &group), ["alice: just the two of us", "bob: so it is"]);
    assert_eq!(texts(&bob, &group), ["bob: so it is"]);
}
