//! A device that missed a change to a group gets back in (see behind.rs).

mod common;

use std::{collections::BTreeSet, time::Duration};

use common::*;
use tether_core::{Client, ConversationState, MessageStatus};

/// What's waiting for a device of some kind never gets to it.
fn lose(server: &TestServer, client: &Client, kind: &str) {
    let lost = server
        .database()
        .execute("DELETE FROM inbox WHERE kind = ?1 AND device_id = ?2", [kind, &client.account().device_id])
        .unwrap();
    assert!(lost > 0, "there was one to lose");
}

/// The next changes to a group never get to a device: it lost them, say
/// while its disk was full.
fn lose_changes(server: &TestServer, client: &Client) {
    lose(server, client, "commit");
}

fn warned(client: &Client, conversation: &str) -> bool {
    client.conversation(conversation).unwrap().warning.is_some_and(|warning| warning.contains("missed something"))
}

fn people(client: &Client, conversation: &str) -> Vec<String> {
    let members = client.conversation(conversation).unwrap().members;
    let mut names: Vec<String> = members.into_iter().map(|person| person.username).collect();
    names.sort();
    names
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

/// She asks in a new one, and the two become one. Which of them that is, is up
/// to their ids: both are to be tried.
#[tokio::test(flavor = "multi_thread")]
async fn a_direct_conversation_recovers_as_well() {
    let mut kept = BTreeSet::new();
    for _ in 0..12 {
        if kept.len() < 2 {
            kept.insert(a_direct_conversation_recovers().await);
        }
    }
}

/// Returns whether they go on in the one they had.
async fn a_direct_conversation_recovers() -> bool {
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
    let kept = alice.conversation(&dm).unwrap().id == dm;
    assert_eq!(warned(&alice, &dm), kept, "she's told, unless she can write already");
    settle(&[&alice, &bob, &laptop]).await;
    let here = alice.conversations().unwrap();
    assert_eq!(here.len(), 1, "one conversation with bob");
    let here = &here[0].id;
    assert_eq!(here == &dm, kept);
    assert_eq!(notices(&alice, here), ["Some messages from before this may be missing on this device."]);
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
    kept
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

/// alice, bob and carol are in "Trip" and in "Work".
async fn two_groups(server: &TestServer) -> (Client, Client, Client, String) {
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let carol = server.register("carol", "phone").await;
    let group = alice.create_group("Trip", &["bob".into(), "carol".into()]).await.unwrap();
    let other = alice.create_group("Work", &["bob".into(), "carol".into()]).await.unwrap();
    settle(&[&alice, &bob, &carol]).await;
    for client in [&bob, &carol] {
        client.accept_request(&group).unwrap();
        client.accept_request(&other).unwrap();
    }
    settle(&[&alice, &bob, &carol]).await;
    (alice, bob, carol, group)
}

/// He's taken out on purpose before her device hears that he asks to be put
/// back. Another one hears of both at once, later.
#[tokio::test(flavor = "multi_thread")]
async fn someone_taken_out_while_asking_stays_out() {
    let server = server("").await;
    let (alice, bob, carol, group) = two_groups(&server).await;
    server.register("dave", "phone").await;
    alice.add_members(&group, &["dave".into()]).await.unwrap();
    lose_changes(&server, &bob);
    alice.send_text(&group, "hi").await.unwrap();
    bob.sync().await.unwrap();
    assert!(warned(&bob, &group), "he asked");
    alice.remove_member(&group, &bob.account().user_id).await.unwrap();
    assert_eq!(people(&alice, &group), ["carol", "dave"]);
    settle(&[&carol]).await;
    settle(&[&alice, &bob, &carol]).await;
    assert_eq!(people(&alice, &group), ["carol", "dave"]);
    assert_eq!(people(&carol, &group), ["alice", "dave"]);
}

/// He was put back, and goes for good later on, one way or the other. A phone
/// that was off all the while hears of all of it at once.
#[tokio::test(flavor = "multi_thread")]
async fn someone_who_goes_after_being_put_back_stays_out() {
    for by_himself in [false, true] {
        let server = server("").await;
        let (alice, bob, carol, group) = two_groups(&server).await;
        let dave = server.register("dave", "phone").await;
        alice.add_members(&group, &["dave".into()]).await.unwrap();
        lose_changes(&server, &bob);
        alice.send_text(&group, "hi").await.unwrap();
        settle(&[&bob, &alice, &dave]).await;
        assert!(!warned(&bob, &group), "he's back");
        bob.send_text(&group, "I'm back").await.unwrap();
        settle(&[&bob, &alice, &dave]).await;
        if by_himself {
            bob.leave(&group).await.unwrap();
        } else {
            alice.remove_member(&group, &bob.account().user_id).await.unwrap();
        }
        settle(&[&bob, &alice, &dave]).await;
        assert_eq!(bob.conversation(&group).unwrap().state, ConversationState::Left);

        settle(&[&carol]).await;
        settle(&[&alice, &bob, &carol, &dave]).await;
        assert_eq!(people(&alice, &group), ["carol", "dave"], "carol's phone let it be");
        assert_eq!(bob.conversation(&group).unwrap().state, ConversationState::Left);
        assert_eq!(texts(&carol, &group), ["alice: hi", "bob: I'm back"]);
    }
}

/// To leave, he has to be put back first, so his device asks for it. A phone
/// that was off meanwhile hears that late.
#[tokio::test(flavor = "multi_thread")]
async fn leaving_after_missing_a_change_lasts() {
    let server = server("").await;
    let (alice, bob, carol, group) = two_groups(&server).await;
    let dave = server.register("dave", "phone").await;
    alice.add_members(&group, &["dave".into()]).await.unwrap();
    lose_changes(&server, &bob);
    bob.leave(&group).await.unwrap();
    settle(&[&bob, &alice, &dave]).await;
    settle(&[&bob, &alice, &dave]).await;
    assert_eq!(people(&alice, &group), ["carol", "dave"]);
    settle(&[&carol]).await;
    settle(&[&alice, &bob, &carol, &dave]).await;
    assert_eq!(people(&alice, &group), ["carol", "dave"], "carol's phone let it be");
    assert_eq!(bob.conversation(&group).unwrap().state, ConversationState::Left);
}

/// The only one who could put him back can't: he blocked her. Then he had
/// better stay in as he is than be out for good.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_is_taken_out_who_cant_be_put_back() {
    let server = server("").await;
    let carol = server.register("carol", "phone").await;
    let bob = server.register("bob", "phone").await;
    server.register("dave", "phone").await;
    let dm = carol.start_dm("bob").await.unwrap();
    let group = carol.create_group("Trip", &["bob".into()]).await.unwrap();
    bob.sync().await.unwrap();
    bob.accept_request(&dm).unwrap();
    bob.accept_request(&group).unwrap();
    settle(&[&carol, &bob]).await;
    bob.block(&carol.account().user_id).await.unwrap();
    carol.add_members(&group, &["dave".into()]).await.unwrap();
    lose_changes(&server, &bob);
    carol.send_text(&group, "hi").await.unwrap();
    settle(&[&bob, &carol]).await;
    assert_eq!(people(&carol, &group), ["bob", "dave"]);
}

/// The same if the server has nothing good to put the device back with.
#[tokio::test(flavor = "multi_thread")]
async fn nobody_is_taken_out_without_a_key_package() {
    let server = server("").await;
    let (alice, bob, carol, group) = two_groups(&server).await;
    server.register("dave", "phone").await;
    alice.add_members(&group, &["dave".into()]).await.unwrap();
    lose_changes(&server, &bob);
    alice.send_text(&group, "hi").await.unwrap();
    server
        .database()
        .execute("UPDATE key_packages SET data = x'00' WHERE device_id = ?1", [&bob.account().device_id])
        .unwrap();
    settle(&[&bob, &alice, &carol]).await;
    assert_eq!(people(&alice, &group), ["bob", "carol", "dave"]);
}

/// The device that took him out was cut off before it could put him back:
/// it does so as soon as it can, with nobody asking again.
#[tokio::test(flavor = "multi_thread")]
async fn putting_back_goes_on_after_an_interruption() {
    // Taking him out is one change to the group, adding him again the next.
    for lost in [&[Lost::Reply][..], &[Lost::Nothing, Lost::Request], &[Lost::Nothing, Lost::Reply]] {
        let server = server("").await;
        let line = BadConnection::to(&server).await;
        let alice = server.register_over(&line, "alice", "phone").await;
        let bob = server.register("bob", "phone").await;
        server.register("dave", "phone").await;
        let group = alice.create_group("Trip", &["bob".into()]).await.unwrap();
        bob.sync().await.unwrap();
        bob.accept_request(&group).unwrap();
        settle(&[&alice, &bob]).await;
        alice.add_members(&group, &["dave".into()]).await.unwrap();
        lose_changes(&server, &bob);
        alice.send_text(&group, "hi").await.unwrap();
        bob.sync().await.unwrap();
        for what in lost {
            line.lose_next(&format!("/v1/groups/{group}/commit"), *what);
        }
        alice.sync().await.ok();
        assert!(line.all_lost());
        settle(&[&alice, &bob]).await;
        assert!(!warned(&bob, &group));
        assert_eq!(people(&alice, &group), ["bob", "dave"]);
        assert_eq!(news(&alice, &group), ["dave joined."]);
        bob.send_text(&group, "back").await.unwrap();
        alice.sync().await.unwrap();
        assert_eq!(texts(&alice, &group), ["alice: hi", "bob: back"]);
    }
}

/// How often a client asks the server for something in three seconds, once
/// it has had some to come to rest.
async fn asked_at_rest(client: &Client, line: &BadConnection) -> usize {
    let stream = client.spawn_stream();
    tokio::time::sleep(Duration::from_secs(4)).await;
    line.take_asked();
    tokio::time::sleep(Duration::from_secs(3)).await;
    stream.abort();
    line.take_asked().len()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_it_lost_track_of_is_let_be_until_its_accepted() {
    let server = server("").await;
    let line = BadConnection::to(&server).await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register_over(&line, "bob", "phone").await;
    server.register("carol", "phone").await;
    let group = alice.create_group("Trip", &["bob".into()]).await.unwrap();
    bob.sync().await.unwrap();
    alice.add_members(&group, &["carol".into()]).await.unwrap();
    lose_changes(&server, &bob);
    alice.send_text(&group, "hi").await.unwrap();
    let asked = asked_at_rest(&bob, &line).await;
    assert!(asked < 20, "{asked} requests in 3 seconds");
    assert!(!warned(&bob, &group));

    bob.accept_request(&group).unwrap();
    settle(&[&bob, &alice]).await;
    alice.send_text(&group, "there you are").await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(texts(&bob, &group), ["alice: there you are"]);
}

/// The only other one there has blocked this account.
#[tokio::test(flavor = "multi_thread")]
async fn asking_someone_who_blocked_you_ends() {
    let server = server("").await;
    let line = BadConnection::to(&server).await;
    let alice = server.register_over(&line, "alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    bob.sync().await.unwrap();
    bob.accept_request(&dm).unwrap();
    settle(&[&alice, &bob]).await;
    bob.block(&alice.account().user_id).await.unwrap();
    let laptop = server.link(&bob, "laptop").await;
    settle(&[&bob, &laptop]).await;
    lose_changes(&server, &alice);
    alice.send_text(&dm, "hello?").await.unwrap();
    let groups =
        || -> i64 { server.database().query_row("SELECT COUNT(*) FROM groups", [], |row| row.get(0)).unwrap() };
    let before = groups();
    let asked = asked_at_rest(&alice, &line).await;
    assert!(asked < 20, "{asked} requests in 3 seconds");
    assert!(groups() <= before + 1, "{} groups made on the server", groups() - before);
}

/// A group of people this account doesn't know, by way of someone who has
/// left since.
#[tokio::test(flavor = "multi_thread")]
async fn with_nobody_to_ask_it_says_so_and_comes_to_rest() {
    let server = server("").await;
    let line = BadConnection::to(&server).await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register_over(&line, "bob", "phone").await;
    let carol = server.register("carol", "phone").await;
    server.register("dave", "phone").await;
    // He knows her, and so is in the group without having to accept it.
    let dm = bob.start_dm("alice").await.unwrap();
    alice.sync().await.unwrap();
    alice.accept_request(&dm).unwrap();
    settle(&[&alice, &bob]).await;
    let group = alice.create_group("Trip", &["bob".into(), "carol".into()]).await.unwrap();
    settle(&[&bob, &carol]).await;
    carol.accept_request(&group).unwrap();
    settle(&[&alice, &bob, &carol]).await;
    alice.leave(&group).await.unwrap();
    settle(&[&alice, &bob, &carol]).await;
    assert_eq!(people(&bob, &group), ["carol"]);
    carol.add_members(&group, &["dave".into()]).await.unwrap();
    lose_changes(&server, &bob);
    carol.send_text(&group, "hi").await.unwrap();
    let asked = asked_at_rest(&bob, &line).await;
    assert!(asked < 20, "{asked} requests in 3 seconds");
    let warning = bob.conversation(&group).unwrap().warning.unwrap();
    assert!(warning.contains("remove you and add you again"), "{warning}");

    // Which does help.
    carol.remove_member(&group, &bob.account().user_id).await.unwrap();
    carol.add_members(&group, &["bob".into()]).await.unwrap();
    settle(&[&bob, &carol]).await;
    assert_eq!(bob.conversation(&group).unwrap().warning, None);
    carol.send_text(&group, "better?").await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(texts(&bob, &group), ["carol: better?"]);
}

/// What let a device into a group got lost, too. It never had that one, and
/// everything else it has to do goes on.
#[tokio::test(flavor = "multi_thread")]
async fn a_group_it_never_got_into_stops_nothing_else() {
    let server = server("").await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    let laptop = server.link(&bob, "laptop").await;
    server.register("carol", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    settle(&[&bob, &laptop]).await;
    bob.accept_request(&dm).unwrap();
    settle(&[&alice, &bob, &laptop]).await;

    let group = alice.create_group("Trip", &["bob".into()]).await.unwrap();
    lose(&server, &bob, "welcome");
    laptop.sync().await.unwrap();
    laptop.accept_request(&group).unwrap();
    settle(&[&alice, &bob, &laptop]).await;
    // His phone knows of it from the laptop, but isn't in it.
    laptop.share_history_now(true).await.unwrap();
    bob.share_history_now(false).await.unwrap();
    assert!(bob.conversation(&group).is_ok());
    alice.add_members(&group, &["carol".into()]).await.unwrap();
    bob.sync().await.unwrap();

    // The laptop is off when he gets another device.
    let tablet = server.link(&bob, "tablet").await;
    settle(&[&bob, &tablet, &alice]).await;
    tablet.send_text(&dm, "from my tablet").await.unwrap();
    alice.sync().await.unwrap();
    assert_eq!(texts(&alice, &dm), ["bob: from my tablet"]);
    settle(&[&laptop, &tablet, &alice]).await;
    tablet.send_text(&group, "here too").await.unwrap();
    alice.sync().await.unwrap();
    assert_eq!(texts(&alice, &group), ["bob: here too"]);
}

/// Taken out, while the group went on.
#[tokio::test(flavor = "multi_thread")]
async fn being_taken_out_is_said_once() {
    let server = server("").await;
    let (alice, bob, _carol, group) = two_groups(&server).await;
    server.register("dave", "phone").await;
    alice.remove_member(&group, &bob.account().user_id).await.unwrap();
    alice.add_members(&group, &["dave".into()]).await.unwrap();
    let error = bob.send_text(&group, "hello?").await.unwrap_err().to_string();
    assert_eq!(error, "You're no longer in this conversation.");
    settle(&[&bob]).await;
    assert_eq!(bob.conversation(&group).unwrap().state, ConversationState::Left);
    assert_eq!(news(&bob, &group), ["You're no longer in this conversation."]);
}

/// Bob links a laptop while his phone can't add it to the group.
#[tokio::test(flavor = "multi_thread")]
async fn a_newer_device_gets_in_once_the_older_one_is_back() {
    let server = server("").await;
    let (alice, bob, _carol, group) = two_groups(&server).await;
    server.register("dave", "phone").await;
    alice.add_members(&group, &["dave".into()]).await.unwrap();
    lose_changes(&server, &bob);
    alice.send_text(&group, "hi").await.unwrap();
    bob.sync().await.unwrap();
    assert!(warned(&bob, &group));
    let laptop = server.link(&bob, "laptop").await;
    settle(&[&bob, &laptop]).await;
    settle(&[&alice, &bob, &laptop]).await;
    laptop.send_text(&group, "from my laptop").await.unwrap();
    alice.sync().await.unwrap();
    assert_eq!(texts(&alice, &group), ["alice: hi", "bob: from my laptop"]);
}
