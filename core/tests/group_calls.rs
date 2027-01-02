//! Calls in groups: nobody is rung when one starts, whoever wants to comes in,
//! and somebody in it can ring one of the others.

mod common;

use std::time::{Duration, Instant};

use common::*;
use tether_core::{Announcement, AnnouncementKind, Client, Event, MessageBody};

struct Group {
    livekit: String,
    server: TestServer,
    alice: Client,
    bob: Client,
    carol: Client,
    id: String,
}

/// Alice, bob and carol, who all know each other.
async fn group() -> Group {
    let livekit = fake_livekit().await;
    let server = server(&with_calls(&livekit)).await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let carol = server.register("carol", "phone").await;
    let id = alice.create_group("Cabin trip", &["bob".into(), "carol".into()]).await.unwrap();
    for client in [&bob, &carol] {
        client.sync().await.unwrap();
        client.accept_request(&id).unwrap();
    }
    everyone(&[&alice, &bob, &carol]).await;
    Group { livekit, server, alice, bob, carol, id }
}

async fn everyone(clients: &[&Client]) {
    for _ in 0..2 {
        for client in clients {
            client.sync().await.unwrap();
        }
    }
}

/// What happens on a device when it catches up.
#[derive(Default, Debug)]
struct Heard {
    rings: Vec<String>,
    with_video: bool,
    rung: Vec<Vec<String>>,
    turned_down: Vec<String>,
    announced: Vec<Announcement>,
    gone: Vec<String>,
    changed: usize,
}

fn heard(events: &mut tokio::sync::broadcast::Receiver<Event>) -> Heard {
    let mut heard = Heard::default();
    while let Ok(event) = events.try_recv() {
        match event {
            Event::Ring { from_user_id, video, .. } => {
                heard.rings.push(from_user_id);
                heard.with_video = video;
            }
            Event::Rung { user_ids, .. } => heard.rung.push(user_ids),
            Event::TurnedDown { user_id, .. } => heard.turned_down.push(user_id),
            Event::Announced { announcement } => heard.announced.push(announcement),
            Event::AnnouncementGone { id, .. } => heard.gone.push(id),
            Event::ConversationsChanged => heard.changed += 1,
            _ => {}
        }
    }
    heard
}

async fn catch_up(client: &Client) -> Heard {
    let mut events = client.events();
    client.sync().await.unwrap();
    heard(&mut events)
}

fn id_of(client: &Client) -> String {
    client.account().user_id.clone()
}

/// How the last call of a group reads: what it says, and whether it's a missed one.
fn call(client: &Client, group: &str) -> (String, bool) {
    let messages = client.messages(group, None, 50).unwrap();
    let last = messages.iter().rev().find(|message| matches!(message.body, MessageBody::Call { .. })).unwrap();
    let MessageBody::Call { video, ended, record, .. } = &last.body else { unreachable!() };
    let summary = record.summary(*video, *ended, last.outgoing);
    (summary.text, summary.missed)
}

/// What the group's chat says of its call.
fn in_it(client: &Client, group: &str) -> Option<String> {
    client.ongoing_calls().unwrap().get(group).and_then(|call| call.summary())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_in_a_group_rings_nobody() {
    let Group { alice, bob, carol, id, .. } = group().await;
    let joined = alice.start_call(&id, true).await.unwrap();
    assert!(joined.started);
    for client in [&bob, &carol] {
        let told = catch_up(client).await;
        assert!(told.rings.is_empty(), "{told:?}");
        let [one] = &told.announced[..] else { panic!("{told:?}") };
        assert_eq!(one.kind, AnnouncementKind::CallStarted { video: true });
        assert_eq!((one.title.as_str(), one.sender_username.as_str()), ("Cabin trip", "alice"));
        assert_eq!(one.text, "alice started a video call");
        assert_eq!(client.conversation(&id).unwrap().unread, 1);
        // Who called is there, also before the server says so.
        assert_eq!(in_it(client, &id).as_deref(), Some("alice's in a call"));
    }

    // Over without them: they haven't missed anything.
    bob.join_call(&id, &joined.call_id).await.unwrap();
    alice.sync().await.unwrap();
    alice.end_call(&id, &joined.call_id, false).await.unwrap();
    let told = catch_up(&carol).await;
    assert_eq!(told.gone.len(), 1, "{told:?}");
    assert!(told.announced.is_empty(), "{told:?}");
    let (text, missed) = call(&carol, &id);
    assert!(text.starts_with("Video call · 0:0") && !missed, "{text}");
    assert_eq!(carol.conversation(&id).unwrap().unread, 0);
    assert_eq!(in_it(&carol, &id), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_list_need_not_count_the_call() {
    let Group { alice, bob, carol, id, .. } = group().await;
    let unread = |client: &Client| {
        let call = client.ongoing_calls().unwrap()[&id].unread;
        (client.conversation(&id).unwrap().unread, call)
    };
    alice.send_text(&id, "anybody there?").await.unwrap();
    alice.start_call(&id, false).await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(unread(&bob), (2, true));
    assert_eq!(unread(&alice), (0, false));
    carol.sync().await.unwrap();
    carol.mark_read(&id).unwrap();
    alice.send_text(&id, "come in").await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(unread(&bob), (3, true));

    bob.mark_read(&id).unwrap();
    assert_eq!(unread(&bob), (0, false));
    alice.send_text(&id, "still here").await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(unread(&bob), (1, false));

    // For her the call was the last she had read.
    carol.sync().await.unwrap();
    assert_eq!(unread(&carol), (2, false));
}

#[tokio::test(flavor = "multi_thread")]
async fn calls_that_came_and_went_dont_add_up() {
    let Group { alice, bob, id, .. } = group().await;
    let unread = |client: &Client| client.conversation(&id).unwrap().unread;
    let older = alice.send_text(&id, "anybody there?").await.unwrap();
    for turn in 0..3 {
        let joined = alice.start_call(&id, false).await.unwrap();
        bob.sync().await.unwrap();
        assert_eq!(unread(&bob), 2, "turn {turn}");
        alice.end_call(&id, &joined.call_id, false).await.unwrap();
        bob.sync().await.unwrap();
        assert_eq!(unread(&bob), 1, "turn {turn}");
    }
    assert_eq!(bob.first_unread(&id).unwrap().as_ref(), Some(&older.id));

    // But one that he was wanted in does.
    let joined = alice.start_call(&id, false).await.unwrap();
    alice.ring(&id, &joined.call_id, &id_of(&bob)).await.unwrap();
    alice.end_call(&id, &joined.call_id, false).await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(unread(&bob), 2);
    assert_eq!(bob.first_unread(&id).unwrap(), Some(older.id));
    bob.mark_read(&id).unwrap();
    assert_eq!((unread(&bob), bob.first_unread(&id).unwrap()), (0, None));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_muted_group_says_nothing_of_a_call() {
    let Group { alice, bob, id, .. } = group().await;
    bob.set_muted(&id, true, None).unwrap();
    let joined = alice.start_call(&id, false).await.unwrap();
    assert!(catch_up(&bob).await.announced.is_empty());
    // But he's rung when somebody wants him there.
    alice.ring(&id, &joined.call_id, &id_of(&bob)).await.unwrap();
    assert_eq!(catch_up(&bob).await.rings, [id_of(&alice)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_came() {
    let Group { alice, bob, id, .. } = group().await;
    let joined = alice.start_call(&id, false).await.unwrap();
    alice.end_call(&id, &joined.call_id, false).await.unwrap();
    assert_eq!(call(&alice, &id), ("Call, nobody joined".into(), false));
    // Bob hears of all of it at once: there's nothing to join any more.
    let told = catch_up(&bob).await;
    assert!(told.announced.is_empty() && told.rings.is_empty(), "{told:?}");
    assert_eq!(call(&bob, &id), ("Call, nobody joined".into(), false));
    assert_eq!(bob.conversation(&id).unwrap().unread, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn one_of_them_is_rung() {
    let Group { alice, bob, carol, id, server, .. } = group().await;
    let laptop = server.link(&bob, "laptop").await;
    everyone(&[&bob, &alice, &carol, &laptop]).await;
    let joined = alice.start_call(&id, false).await.unwrap();
    everyone(&[&bob, &carol, &laptop]).await;

    alice.ring(&id, &joined.call_id, &id_of(&bob)).await.unwrap();
    for client in [&bob, &laptop] {
        let told = catch_up(client).await;
        assert_eq!(told.rings, [id_of(&alice)], "all of his devices ring");
        assert!(told.rung.is_empty() && told.announced.is_empty(), "{told:?}");
    }
    // Carol sees that he's being rung, in case she's in the call.
    let told = catch_up(&carol).await;
    assert!(told.rings.is_empty() && told.announced.is_empty(), "{told:?}");
    assert_eq!(told.rung, [[id_of(&bob)]]);

    // He turns it down: that's his to do, and the call goes on.
    bob.end_call(&id, &joined.call_id, true).await.unwrap();
    for client in [&alice, &carol] {
        let told = catch_up(client).await;
        assert_eq!(told.turned_down, [id_of(&bob)], "{told:?}");
        assert!(client.ongoing_calls().unwrap().contains_key(&id));
    }
    assert!(laptop.ongoing_calls().unwrap().contains_key(&id));

    // Carol isn't in it either, and it ends: only bob was asked for.
    alice.end_call(&id, &joined.call_id, false).await.unwrap();
    everyone(&[&bob, &carol, &laptop]).await;
    assert_eq!(call(&bob, &id), ("Declined call".into(), false));
    assert_eq!(call(&laptop, &id), ("Declined call".into(), false));
    assert_eq!(call(&carol, &id), ("Call, nobody joined".into(), false));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_video_call_rings_as_one() {
    let Group { alice, bob, carol, id, .. } = group().await;
    for video in [true, false] {
        let joined = alice.start_call(&id, video).await.unwrap();
        everyone(&[&bob, &carol]).await;
        // Also when somebody else than who started it wants him there.
        carol.ring(&id, &joined.call_id, &id_of(&bob)).await.unwrap();
        let told = catch_up(&bob).await;
        assert_eq!((told.rings, told.with_video), (vec![id_of(&carol)], video));
        alice.end_call(&id, &joined.call_id, false).await.unwrap();
        everyone(&[&bob, &carol]).await;
    }
}

/// For this device, everything it hasn't fetched came a minute and a half ago.
fn long_ago(server: &TestServer, client: &Client) {
    let late = "UPDATE inbox SET server_time = server_time - 90000 WHERE device_id = ?1";
    assert!(server.database().execute(late, [&client.account().device_id]).unwrap() > 0);
}

/// One of your devices was off while you answered, or didn't, on another.
#[tokio::test(flavor = "multi_thread")]
async fn what_you_did_on_another_device_is_no_news() {
    let Group { alice, bob, carol, id, server, .. } = group().await;
    let laptop = server.link(&bob, "laptop").await;
    everyone(&[&bob, &alice, &carol, &laptop]).await;
    let unread = |client: &Client| (client.conversation(&id).unwrap().unread, client.first_unread(&id).unwrap());
    let older = alice.send_text(&id, "anybody there?").await.unwrap();
    for (joins, late) in [(false, false), (false, true), (true, false), (true, true)] {
        let joined = alice.start_call(&id, false).await.unwrap();
        alice.ring(&id, &joined.call_id, &id_of(&bob)).await.unwrap();
        laptop.sync().await.unwrap();
        if joins {
            laptop.join_call(&id, &joined.call_id).await.unwrap();
        } else {
            laptop.end_call(&id, &joined.call_id, true).await.unwrap();
        }
        // It tells the others by itself, a moment later.
        laptop.sync().await.unwrap();
        if late {
            long_ago(&server, &bob);
        }
        let told = catch_up(&bob).await;
        assert!(told.announced.iter().all(|one| one.kind == AnnouncementKind::Message), "{joins} {late}: {told:?}");
        assert!(told.rings.is_empty(), "{joins} {late}: {told:?}");
        // What was there before it is what's left to read.
        for client in [&bob, &laptop] {
            assert_eq!(unread(client), (1, Some(older.id.clone())), "{joins} {late}");
        }
        alice.end_call(&id, &joined.call_id, false).await.unwrap();
        everyone(&[&bob, &laptop]).await;
    }
}

/// Whoever rang him had not heard yet that the last one had left.
#[tokio::test(flavor = "multi_thread")]
async fn rung_when_it_was_over() {
    let Group { alice, bob, carol, id, .. } = group().await;
    let joined = alice.start_call(&id, false).await.unwrap();
    everyone(&[&bob, &carol]).await;
    alice.end_call(&id, &joined.call_id, false).await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!((call(&bob, &id).1, bob.conversation(&id).unwrap().unread), (false, 0));
    carol.ring(&id, &joined.call_id, &id_of(&bob)).await.unwrap();
    let told = catch_up(&bob).await;
    assert!(told.rings.is_empty(), "{told:?}");
    let [one] = &told.announced[..] else { panic!("{told:?}") };
    assert_eq!(one.kind, AnnouncementKind::MissedCall { video: false });
    assert_eq!((call(&bob, &id).1, bob.conversation(&id).unwrap().unread), (true, 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_was_rung_and_did_not_hear_has_missed_it() {
    let Group { alice, bob, carol, id, .. } = group().await;
    let joined = alice.start_call(&id, false).await.unwrap();
    // Bob was told that it began, and then his phone is off.
    assert_eq!(catch_up(&bob).await.announced.len(), 1);
    bob.mark_read(&id).unwrap();
    for _ in 0..2 {
        alice.ring(&id, &joined.call_id, &id_of(&bob)).await.unwrap();
    }
    // Carol's was off all the time.
    alice.ring(&id, &joined.call_id, &id_of(&carol)).await.unwrap();
    alice.end_call(&id, &joined.call_id, false).await.unwrap();
    for client in [&bob, &carol] {
        let told = catch_up(client).await;
        assert!(told.rings.is_empty(), "{told:?}");
        let [one] = &told.announced[..] else { panic!("{told:?}") };
        assert_eq!((one.kind, one.text.as_str()), (AnnouncementKind::MissedCall { video: false }, "📞 Missed call"));
        assert_eq!(call(client, &id), ("Missed call".into(), true));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_ring_that_comes_too_late_is_told_of() {
    let Group { alice, bob, id, server, .. } = group().await;
    let joined = alice.start_call(&id, false).await.unwrap();
    assert_eq!(catch_up(&bob).await.announced.len(), 1);
    alice.ring(&id, &joined.call_id, &id_of(&bob)).await.unwrap();
    // His phone was off meanwhile.
    long_ago(&server, &bob);
    let told = catch_up(&bob).await;
    assert!(told.rings.is_empty(), "{told:?}");
    let [one] = &told.announced[..] else { panic!("{told:?}") };
    assert_eq!(one.kind, AnnouncementKind::CallStarted { video: false }, "he can still come");
}

#[tokio::test(flavor = "multi_thread")]
async fn somebody_blocked_cant_ring() {
    let Group { alice, bob, carol, id, .. } = group().await;
    bob.block(&id_of(&alice)).await.unwrap();
    let joined = alice.start_call(&id, false).await.unwrap();
    for client in [&bob, &carol] {
        alice.ring(&id, &joined.call_id, &id_of(client)).await.unwrap();
    }
    let told = catch_up(&bob).await;
    assert!(told.rings.is_empty() && told.rung.is_empty() && told.announced.is_empty(), "{told:?}");
    assert_eq!((in_it(&bob, &id), bob.conversation(&id).unwrap().unread), (None, 0));
    assert_eq!(catch_up(&carol).await.rings, [id_of(&alice)]);
}

/// An iPhone that's woken to ring may find that its notification extension
/// has been told of the call before.
#[tokio::test(flavor = "multi_thread")]
async fn a_woken_phone_finds_out_what_rings() {
    let Group { alice, bob, carol, id, .. } = group().await;
    let ringing = |client: &Client| match client.ringing().unwrap() {
        Some(Event::Ring { conversation_id, call_id, video, .. }) => Some((conversation_id, call_id, video)),
        None => None,
        other => panic!("{other:?}"),
    };
    let joined = alice.start_call(&id, true).await.unwrap();
    everyone(&[&bob, &carol]).await;
    assert_eq!(ringing(&bob), None, "only told of");
    alice.ring(&id, &joined.call_id, &id_of(&bob)).await.unwrap();
    everyone(&[&bob, &carol]).await;
    assert_eq!(ringing(&bob), Some((id.clone(), joined.call_id.clone(), true)));
    assert_eq!((ringing(&carol), ringing(&alice)), (None, None));
    let told = bob.instead_of_ringing(&id, &joined.call_id).unwrap();
    assert_eq!(told.kind, AnnouncementKind::CallStarted { video: true });
    assert_eq!((told.title.as_str(), told.text.as_str()), ("Cabin trip", "alice started a video call"));
    bob.end_call(&id, &joined.call_id, true).await.unwrap();
    assert_eq!(ringing(&bob), None, "turned down");
    alice.end_call(&id, &joined.call_id, false).await.unwrap();

    let dm = alice.start_dm("bob").await.unwrap();
    everyone(&[&bob, &alice]).await;
    let joined = alice.start_call(&dm, true).await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(ringing(&bob), Some((dm.clone(), joined.call_id.clone(), true)));
    assert_eq!(ringing(&alice), None, "it rings at the other end");
    alice.end_call(&dm, &joined.call_id, false).await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(ringing(&bob), None, "over");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_chat_says_who_is_in_the_call() {
    let Group { livekit, alice, bob, carol, id, server } = group().await;
    assert!(!carol.look_into_calls(Instant::now()).await.unwrap(), "nothing to ask about");
    let joined = alice.start_call(&id, false).await.unwrap();
    everyone(&[&bob, &carol]).await;
    let mut events = carol.events();
    let mut look = async |there: &[&Client], says: Option<&str>| {
        are_in(&livekit, there).await;
        // The server doesn't ask again right away.
        tokio::time::sleep(Duration::from_millis(2100)).await;
        assert!(carol.look_into_calls(Instant::now()).await.unwrap());
        assert_eq!(in_it(&carol, &id).as_deref(), says);
        heard(&mut events).changed
    };
    look(&[&alice], Some("alice's in a call")).await;
    assert_eq!(look(&[&alice], Some("alice's in a call")).await, 0, "nothing new");
    assert_eq!(look(&[&bob, &alice], Some("bob and alice are in a call")).await, 1);
    // Twice in it counts once, and you come first.
    let laptop = server.link(&carol, "laptop").await;
    look(&[&bob, &bob, &laptop, &alice], Some("You, bob and alice are in a call")).await;
    let ongoing = &carol.ongoing_calls().unwrap()[&id];
    assert_eq!((ongoing.call_id.as_str(), ongoing.people.len()), (joined.call_id.as_str(), 3));
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    assert!((now - ongoing.since).abs() < 60_000);
    // Having left it, this account isn't in it any more, whatever was last heard.
    carol.left_call(&id);
    assert_eq!(in_it(&carol, &id).as_deref(), Some("bob and alice are in a call"));

    // With nobody there it isn't over yet: the call server may be starting anew.
    let everyone_leaves = async || drop(reqwest::get(format!("{livekit}/everyone-left")).await.unwrap());
    let after = async |since: Instant, seconds: u64| {
        carol.look_into_calls(since + Duration::from_secs(seconds)).await.unwrap();
        in_it(&carol, &id)
    };
    everyone_leaves().await;
    let left = Instant::now();
    for seconds in [0, 24] {
        assert_eq!(after(left, seconds).await.as_deref(), Some("bob and alice are in a call"));
    }
    assert_eq!(carol.ongoing_calls().unwrap()[&id].call_id, joined.call_id);
    // One of them comes back, and goes for good, without saying so.
    bob.join_call(&id, &joined.call_id).await.unwrap();
    are_in(&livekit, &[&bob]).await;
    tokio::time::sleep(Duration::from_millis(2100)).await;
    assert_eq!(after(left, 25).await.as_deref(), Some("bob's in a call"));
    everyone_leaves().await;
    for (seconds, says) in [(26, Some("bob's in a call")), (50, Some("bob's in a call")), (52, None)] {
        assert_eq!(after(left, seconds).await.as_deref(), says, "{seconds}");
    }
    assert_eq!(call(&carol, &id), ("Call ended".into(), false));
    assert!(!carol.look_into_calls(Instant::now()).await.unwrap(), "nothing to ask about any more");
}

/// After a night without Tether, say, it may be over since long ago.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_call_goes_on_once_the_server_says_so() {
    let Group { livekit, alice, carol, id, .. } = group().await;
    alice.start_call(&id, false).await.unwrap();
    are_in(&livekit, &[&alice]).await;
    carol.sync().await.unwrap();
    let minutes_later = |minutes: u64| {
        let now = std::time::SystemTime::now() + Duration::from_secs(60 * minutes);
        let now = now.duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
        carol.calls_going_on(now).unwrap().get(&id).and_then(|call| call.summary())
    };
    assert_eq!(minutes_later(0).as_deref(), Some("alice's in a call"), "it has just begun");
    assert_eq!(minutes_later(1).as_deref(), Some("alice's in a call"));
    assert_eq!(minutes_later(3), None, "nobody has asked yet");
    let mut events = carol.events();
    assert!(carol.look_into_calls(Instant::now()).await.unwrap());
    assert_eq!(minutes_later(3).as_deref(), Some("alice's in a call"));
    assert_eq!(heard(&mut events).changed, 1, "the list hears of it");
}

/// The call server keeps a room for a moment after its call: calling back
/// right away would have you wait there alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_call_nobody_is_in_any_more_isnt_joined() {
    let Group { livekit, server, alice, bob, id, .. } = group().await;
    let dm = alice.start_dm("bob").await.unwrap();
    everyone(&[&bob, &alice]).await;
    let there = async |clients: &[&Client]| {
        are_in(&livekit, clients).await;
        // The server doesn't ask again right away.
        tokio::time::sleep(Duration::from_millis(2100)).await;
    };
    for chat in [&dm, &id] {
        // She's in it, and then it ends, which he hasn't heard of yet.
        let first = alice.start_call(chat, false).await.unwrap().call_id;
        there(&[&alice]).await;
        let joined = bob.start_call(chat, false).await.unwrap();
        assert_eq!((&joined.call_id, joined.started), (&first, false));
        alice.end_call(chat, &first, false).await.unwrap();
        there(&[]).await;
        let second = bob.start_call(chat, false).await.unwrap();
        assert!(second.started && second.call_id != first);
        everyone(&[&alice, &bob]).await;
        assert_eq!(alice.messages(chat, None, 50).unwrap().iter().filter(|message| is_on(message)).count(), 1);
        bob.end_call(chat, &second.call_id, false).await.unwrap();
        reqwest::get(format!("{livekit}/everyone-left")).await.unwrap();
        everyone(&[&alice, &bob]).await;

        // One that began a while ago, and nobody says that it's over.
        let third = alice.start_call(chat, false).await.unwrap().call_id;
        long_ago(&server, &bob);
        bob.sync().await.unwrap();
        there(&[&alice]).await;
        assert_eq!(bob.start_call(chat, false).await.unwrap().call_id, third, "she's still in it");
        there(&[]).await;
        let fourth = bob.start_call(chat, false).await.unwrap();
        assert!(fourth.started && fourth.call_id != third);
        bob.end_call(chat, &fourth.call_id, false).await.unwrap();
        reqwest::get(format!("{livekit}/everyone-left")).await.unwrap();
    }
}

fn is_on(message: &tether_core::Message) -> bool {
    matches!(message.body, MessageBody::Call { ended: false, .. })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_between_two_rings_as_ever() {
    let Group { livekit, alice, bob, .. } = group().await;
    let dm = alice.start_dm("bob").await.unwrap();
    everyone(&[&bob, &alice]).await;
    let joined = alice.start_call(&dm, false).await.unwrap();
    are_in(&livekit, &[&alice]).await;
    let told = catch_up(&bob).await;
    assert_eq!((told.rings.len(), told.announced.len()), (1, 0));
    assert!(!bob.look_into_calls(Instant::now()).await.unwrap());
    assert_eq!(bob.ongoing_calls().unwrap()[&dm].summary(), None);
    alice.end_call(&dm, &joined.call_id, false).await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(call(&bob, &dm), ("Missed call".into(), true));
    assert_eq!(call(&alice, &dm), ("Call, no answer".into(), false));
}
