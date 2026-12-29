//! What there is to notify about, and what the notifications say.

mod common;

use common::{TestServer, fake_livekit, server};
use tether_core::{
    Album, Announcement, AnnouncementKind, Client, Content, Event, NewFile, NotificationContent, NotificationSettings,
};
use tokio::sync::broadcast::Receiver;

struct People {
    server: TestServer,
    alice: Client,
    bob: Client,
    dm: String,
}

/// Alice and Bob, who have a conversation.
async fn alice_and_bob(extra: &str) -> People {
    let server = server(extra).await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "laptop").await;
    let dm = bob.start_dm("alice").await.unwrap();
    alice.sync().await.unwrap();
    alice.accept_request(&dm).unwrap();
    for client in [&alice, &bob, &alice] {
        client.sync().await.unwrap();
    }
    People { server, alice, bob, dm }
}

/// What a sync announces, changes and takes back.
struct News {
    announced: Vec<Announcement>,
    changed: Vec<Announcement>,
    gone: Vec<String>,
    rings: usize,
}

fn drain(events: &mut Receiver<Event>) -> News {
    let mut news = News { announced: Vec::new(), changed: Vec::new(), gone: Vec::new(), rings: 0 };
    while let Ok(event) = events.try_recv() {
        match event {
            Event::Announced { announcement } => news.announced.push(announcement),
            Event::AnnouncementChanged { announcement } => news.changed.push(announcement),
            Event::AnnouncementGone { id, .. } => news.gone.push(id),
            Event::Ring { .. } => news.rings += 1,
            _ => {}
        }
    }
    news
}

async fn news(client: &Client) -> News {
    let mut events = client.events();
    client.sync().await.unwrap();
    drain(&mut events)
}

fn texts(news: &News) -> Vec<&str> {
    news.announced.iter().map(|announcement| announcement.text.as_str()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn messages_say_all_there_is() {
    let People { alice, bob, dm, .. } = alice_and_bob("").await;
    let first = bob.send_text(&dm, "**Two** lines\nof it").await.unwrap();
    bob.send_attachment(&dm, b"not really", "image/jpeg", "IMG_1.jpg", Some("the lake")).await.unwrap();
    bob.send_attachment(&dm, b"not really", "video/mp4", "clip.mp4", None).await.unwrap();
    bob.send_attachment(&dm, b"not really", "application/pdf", "plan.pdf", None).await.unwrap();
    bob.send_voice(&dm, b"not really", "audio/ogg", 7000, &[], None).await.unwrap();
    let news = news(&alice).await;
    assert_eq!(texts(&news), ["Two lines\nof it", "📷 the lake", "🎥 Video", "📎 plan.pdf", "🎤 Voice message (0:07)"]);
    let one = &news.announced[0];
    assert_eq!((one.id.as_str(), one.message_id.as_str()), (first.id.as_str(), first.id.as_str()));
    assert_eq!((one.sender_username.as_str(), one.title.as_str(), one.group), ("bob", "bob", false));
    assert_eq!((one.kind, one.can_reply, one.mention), (AnnouncementKind::Message, true, false));
    let pictures: Vec<bool> = news.announced.iter().map(|one| one.picture.is_some()).collect();
    assert_eq!(pictures, [false, true, false, false, false], "photos come along");
    assert_eq!(alice.unread_total().unwrap(), 5);

    // Her own from another device, and what was read there, aren't news.
    alice.mark_read(&dm).unwrap();
    alice.send_text(&dm, "hi").await.unwrap();
    assert!(self::news(&alice).await.announced.is_empty());
    assert_eq!(alice.unread_total().unwrap(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn photos_sent_together_are_one_piece_of_news() {
    let People { alice, bob, dm, .. } = alice_and_bob("").await;
    let photo =
        |name: &str| NewFile { name: name.into(), mime: "image/jpeg".into(), content: Content::Bytes(name.into()) };
    let video =
        NewFile { name: "clip.mp4".into(), mime: "video/mp4".into(), content: Content::Bytes(b"clip".to_vec()) };
    let preview = |client: &Client| client.conversation(&dm).unwrap().last_message.unwrap();

    // All at once.
    bob.send_files(&dm, vec![photo("a"), photo("b"), photo("c")], None, None).await.unwrap();
    let all = news(&alice).await;
    assert_eq!((texts(&all), all.changed.len()), (vec!["📷 3 photos"], 0));
    assert!(all.announced[0].picture.is_some());
    assert_eq!((preview(&alice).as_str(), preview(&bob).as_str()), ("📷 3 photos", "📷 3 photos"));
    bob.send_files(&dm, vec![photo("d"), video.clone()], Some("the **lake**\nand us"), None).await.unwrap();
    let all = news(&alice).await;
    assert_eq!((texts(&all), all.changed.len()), (vec!["📷 the lake\nand us"], 0));
    assert_eq!((preview(&alice).as_str(), alice.unread_total().unwrap()), ("📷 the lake", 5));

    // One by one: the first counts for all, and a later one changes it only
    // if there's more to say.
    let album = |index| Some(Album { id: "x".into(), index, count: 3 });
    let send = async |name: &str, mime: &str, caption: Option<&str>, index| {
        bob.send_album_item(&dm, name.as_bytes(), mime, name, caption, album(index)).await.unwrap().id
    };
    let first = send("e", "image/jpeg", None, 0).await;
    assert_eq!(texts(&news(&alice).await), ["📷 3 photos"]);
    send("f", "image/jpeg", None, 1).await;
    let second = news(&alice).await;
    assert_eq!((second.announced.len(), second.changed.len()), (0, 0));
    send("g", "video/mp4", Some("home again"), 2).await;
    let third = news(&alice).await;
    assert!(third.announced.is_empty());
    assert_eq!((third.changed[0].id.as_str(), third.changed[0].text.as_str()), (first.as_str(), "📷 home again"));

    // What came before she looked was seen; the rest is news again.
    let album = |index| Some(Album { id: "y".into(), index, count: 2 });
    bob.send_album_item(&dm, b"h", "image/jpeg", "h", None, album(0)).await.unwrap();
    news(&alice).await;
    alice.mark_read(&dm).unwrap();
    alice.send_read_receipt(&dm).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let last = bob.send_album_item(&dm, b"i", "image/jpeg", "i", None, album(1)).await.unwrap();
    let rest = news(&alice).await;
    assert_eq!((texts(&rest), rest.announced[0].id.as_str()), (vec!["📷 2 photos"], last.id.as_str()));
}

#[tokio::test(flavor = "multi_thread")]
async fn edits_and_deletes_reach_the_notification() {
    let People { alice, bob, dm, .. } = alice_and_bob("").await;
    let one = bob.send_text(&dm, "see you at 5").await.unwrap();
    let two = bob.send_text(&dm, "oops").await.unwrap();
    assert_eq!(texts(&news(&alice).await), ["see you at 5", "oops"]);
    bob.edit_message(&dm, &one.id, "see you at 6").await.unwrap();
    bob.delete_message(&dm, &two.id).await.unwrap();
    let news = news(&alice).await;
    assert!(news.announced.is_empty());
    assert_eq!((news.changed[0].id.as_str(), news.changed[0].text.as_str()), (one.id.as_str(), "see you at 6"));
    assert_eq!(news.gone, [two.id]);

    // All of it before she hears: only what's left, as it is now.
    let three = bob.send_text(&dm, "tset").await.unwrap();
    let four = bob.send_text(&dm, "wrong chat").await.unwrap();
    bob.edit_message(&dm, &three.id, "test").await.unwrap();
    bob.delete_message(&dm, &four.id).await.unwrap();
    assert_eq!(texts(&self::news(&alice).await), ["test"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn deleted_messages_arent_unread() {
    let People { alice, bob, dm, .. } = alice_and_bob("").await;
    let unread = || (alice.conversation(&dm).unwrap().unread, alice.unread_total().unwrap());
    let seen = bob.send_text(&dm, "seen already").await.unwrap();
    news(&alice).await;
    alice.mark_read(&dm).unwrap();
    let mut sent = Vec::new();
    for text in ["one", "two", "three"] {
        sent.push(bob.send_text(&dm, text).await.unwrap());
        // Told apart by when they arrived.
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    news(&alice).await;
    assert_eq!(unread(), (3, 3));
    for (message, left) in [(&seen, 3), (&sent[1], 2), (&sent[2], 1), (&sent[2], 1), (&sent[0], 0)] {
        bob.delete_message(&dm, &message.id).await.unwrap();
        news(&alice).await;
        assert_eq!(unread(), (left, left));
        // Where she left off is where it was.
        assert_eq!(alice.first_unread(&dm).unwrap(), (left > 0).then(|| sent[0].id.clone()));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn reactions_to_your_messages_are_told_if_you_like() {
    let People { alice, bob, dm, .. } = alice_and_bob("").await;
    let hers = alice.send_text(&dm, "I'm on my way").await.unwrap();
    bob.sync().await.unwrap();
    let his = bob.send_text(&dm, "good").await.unwrap();
    news(&alice).await;

    bob.react(&dm, &hers.id, Some("❤️")).await.unwrap();
    bob.react(&dm, &his.id, Some("👍")).await.unwrap();
    let news = news(&alice).await;
    assert_eq!(texts(&news), ["Reacted ❤️ to “I'm on my way”"], "only to hers");
    let one = &news.announced[0];
    assert_eq!((one.kind, one.message_id.as_str()), (AnnouncementKind::Reaction, hers.id.as_str()));
    assert_eq!(one.sender_username, "bob");
    bob.react(&dm, &hers.id, None).await.unwrap();
    assert_eq!(self::news(&alice).await.gone, std::slice::from_ref(&one.id));

    // Taken back before she heard.
    bob.react(&dm, &hers.id, Some("🎉")).await.unwrap();
    bob.react(&dm, &hers.id, None).await.unwrap();
    assert!(self::news(&alice).await.announced.is_empty());

    alice.set_notification_settings(NotificationSettings { reactions: false, ..Default::default() }).unwrap();
    bob.react(&dm, &hers.id, Some("🎉")).await.unwrap();
    assert!(self::news(&alice).await.announced.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn muted_groups_only_speak_up_when_its_for_you() {
    let People { alice, bob, dm, .. } = alice_and_bob("").await;
    let group = bob.create_group("Weekend", &["alice".into()]).await.unwrap();
    alice.sync().await.unwrap();
    bob.sync().await.unwrap();
    let hers = alice.send_text(&group, "where to?").await.unwrap();
    bob.sync().await.unwrap();

    let open = bob.send_text(&group, "the lake").await.unwrap();
    let told = news(&alice).await;
    assert_eq!((told.announced[0].title.as_str(), told.announced[0].group), ("Weekend", true));
    assert_eq!((told.announced[0].id.as_str(), told.announced[0].mention), (open.id.as_str(), false));

    assert!(alice.mentioned().unwrap().is_empty());

    alice.set_muted(&group, true, None).unwrap();
    bob.send_text(&group, "or not").await.unwrap();
    bob.send_text(&group, "what does @Alice say").await.unwrap();
    bob.send_reply(&group, "the lake!", Some(&hers.id)).await.unwrap();
    let photo =
        |name: &str| NewFile { name: name.into(), mime: "image/jpeg".into(), content: Content::Bytes(name.into()) };
    bob.send_files(&group, vec![photo("a"), photo("b")], None, Some(&hers.id)).await.unwrap();
    bob.react(&group, &hers.id, Some("👍")).await.unwrap();
    let told = news(&alice).await;
    assert_eq!(texts(&told), ["what does @Alice say", "the lake!", "📷 2 photos"]);
    assert!(told.announced.iter().all(|one| one.mention));
    assert_eq!(alice.unread_total().unwrap(), 0, "muted ones don't count");
    assert_eq!(alice.mentioned().unwrap(), std::slice::from_ref(&group), "the list says so all the same");
    alice.mark_read(&group).unwrap();
    assert!(alice.mentioned().unwrap().is_empty());

    alice.set_notification_settings(NotificationSettings { mentions: false, ..Default::default() }).unwrap();
    bob.send_text(&group, "@alice?").await.unwrap();
    assert!(news(&alice).await.announced.is_empty());

    // For a while only.
    alice.set_muted(&group, true, Some(1)).unwrap();
    assert!(!alice.conversation(&group).unwrap().muted, "that time is over");
    bob.send_text(&group, "hello?").await.unwrap();
    assert_eq!(texts(&news(&alice).await), ["hello?"]);
    let until = 4_000_000_000_000;
    alice.set_muted(&group, true, Some(until)).unwrap();
    assert_eq!(alice.conversation(&group).unwrap().muted_until, Some(until));
    bob.send_text(&group, "psst").await.unwrap();
    assert!(news(&alice).await.announced.is_empty());

    // In a muted direct conversation a reply is nothing special.
    let mine = alice.send_text(&dm, "hi").await.unwrap();
    bob.sync().await.unwrap();
    alice.set_muted(&dm, true, None).unwrap();
    bob.send_reply(&dm, "@alice hi", Some(&mine.id)).await.unwrap();
    assert!(news(&alice).await.announced.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_settings_decide_what_shows() {
    let People { alice, bob, dm, .. } = alice_and_bob("").await;
    let settings = |content| NotificationSettings { content, ..Default::default() };
    alice.set_notification_settings(settings(NotificationContent::Sender)).unwrap();
    bob.send_attachment(&dm, b"not really", "image/jpeg", "IMG_1.jpg", Some("secret")).await.unwrap();
    let told = news(&alice).await;
    let one = &told.announced[0];
    assert_eq!((one.text.as_str(), one.title.as_str(), one.picture.is_none()), ("New message", "bob", true));

    alice.set_notification_settings(settings(NotificationContent::Nothing)).unwrap();
    assert_eq!(alice.notification_settings().content, NotificationContent::Nothing);
    bob.send_text(&dm, "secret").await.unwrap();
    let told = news(&alice).await;
    let one = &told.announced[0];
    assert_eq!((one.text.as_str(), one.title.as_str(), one.can_reply), ("New message", "Tether", false));
    assert!(!format!("{one:?}").contains("bob") && !format!("{one:?}").contains("secret"));
}

#[tokio::test(flavor = "multi_thread")]
async fn strangers_ask_first() {
    let People { server, alice, .. } = alice_and_bob("").await;
    let carol = server.register("carol", "phone").await;
    let chat = carol.start_dm("alice").await.unwrap();
    carol.send_attachment(&chat, b"not really", "image/jpeg", "IMG_1.jpg", None).await.unwrap();
    let told = news(&alice).await;
    let one = &told.announced[0];
    assert_eq!((one.kind, one.can_reply, one.picture.is_none()), (AnnouncementKind::Request, false, true));
    assert_eq!((one.title.as_str(), one.text.as_str()), ("carol", "Message request: 📷 Photo"));
}

#[tokio::test(flavor = "multi_thread")]
async fn calls_ring_or_were_missed() {
    let livekit = fake_livekit().await;
    let calls = format!(
        "[livekit]\nws_url = \"wss://calls.example\"\napi_url = \"{livekit}\"\napi_key = \"key\"\napi_secret = \"{}\"",
        "s".repeat(32)
    );
    let People { server, alice, bob, dm } = alice_and_bob(&calls).await;
    let laptop = server.link(&alice, "laptop").await;
    for client in [&alice, &laptop, &bob, &alice, &laptop] {
        client.sync().await.unwrap();
    }

    // It rings, so there's nothing to announce.
    let call = bob.start_call(&dm, false).await.unwrap();
    let told = news(&alice).await;
    assert_eq!((told.rings, told.announced.len()), (1, 0));
    bob.end_call(&dm, &call.call_id, false).await.unwrap();
    assert!(news(&alice).await.announced.is_empty(), "the app that rang knows best");

    // Over before the phone heard: it doesn't ring, but says so.
    alice.set_muted(&dm, true, None).unwrap();
    let call = bob.start_call(&dm, true).await.unwrap();
    bob.end_call(&dm, &call.call_id, false).await.unwrap();
    let told = news(&alice).await;
    assert_eq!(told.rings, 0);
    assert_eq!(texts(&told), ["📹 Missed video call"]);
    assert_eq!(told.announced[0].kind, AnnouncementKind::MissedCall { video: true });

    // Answered on another device: neither.
    laptop.sync().await.unwrap();
    let call = bob.start_call(&dm, false).await.unwrap();
    laptop.sync().await.unwrap();
    laptop.join_call(&dm, &call.call_id).await.unwrap();
    // The server hears of the answer a moment later.
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    let told = news(&alice).await;
    assert_eq!((told.rings, told.announced.len()), (0, 0), "{:?}", told.announced);
}
