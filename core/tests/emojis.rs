//! Emoji that people make themselves, between real clients.

mod common;

use common::{BadConnection, Lost, TestServer, server, sync_all};
use tether_core::{Client, Content, CustomEmoji, EmojiPicture, Message, MessageStatus, NewFile, Reaction};

/// What an app would hand over: as far as anybody looks into it here, it's a
/// PNG with this side.
fn picture(side: u32, content: u8) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
    bytes.extend([side.to_be_bytes(), side.to_be_bytes()].concat());
    bytes.extend([8, 6, 0, 0, 0]);
    bytes.extend([content; 200]);
    bytes
}

fn newest(client: &Client, conversation_id: &str) -> Message {
    client.messages(conversation_id, None, 1).unwrap().pop().unwrap()
}

/// The names of those in a message, and what of them there's to see.
fn seen(client: &Client, message: &Message) -> Vec<(String, EmojiPicture)> {
    let look = |emoji: &CustomEmoji| (emoji.name.clone(), client.emoji_picture(&emoji.id()).unwrap());
    message.body.emojis().iter().map(look).collect()
}

fn here(bytes: &[u8]) -> EmojiPicture {
    EmojiPicture::Here { bytes: bytes.to_vec(), mime: "image/png" }
}

fn own(client: &Client) -> Vec<String> {
    client.own_emojis().unwrap().into_iter().map(|emoji| emoji.name).collect()
}

fn offered(client: &Client, written: &str) -> Vec<String> {
    client.find_emoji(written, 8).unwrap().into_iter().map(|offered| offered.text).collect()
}

async fn friends(server: &TestServer) -> (Client, Client, String) {
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    alice.send_text(&dm, "hi").await.unwrap();
    bob.sync().await.unwrap();
    bob.accept_request(&dm).unwrap();
    (alice, bob, dm)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_friend_sees_one_and_can_keep_it() {
    let server = server("").await;
    let (alice, bob, dm) = friends(&server).await;
    let toast = picture(64, 1);
    let made = alice.add_emoji(" :Toast: ", &toast).unwrap();
    assert_eq!((made.name.as_str(), own(&alice)), ("toast", vec!["toast".to_owned()]));
    assert_eq!(offered(&alice, "toa")[0], ":toast:");

    // Whoever writes it sees it at once, and the friend as soon as it's there.
    alice.send_text(&dm, "Breakfast :toast: at 10:30:45, :nobody:?").await.unwrap();
    bob.sync().await.unwrap();
    for client in [&alice, &bob] {
        assert_eq!(seen(client, &newest(client, &dm)), [("toast".to_owned(), here(&toast))]);
    }
    // Nothing on the server says what it looks like.
    for file in std::fs::read_dir(server.data_dir().join("blobs")).unwrap() {
        let bytes = std::fs::read(file.unwrap().path()).unwrap();
        assert!(!bytes.windows(20).any(|window| window == [1; 20]));
    }

    // It isn't Bob's yet, so he can't write it, but he can answer with it.
    let id = made.id();
    let breakfast = newest(&bob, &dm).id;
    bob.react(&dm, &breakfast, Some(&id)).await.unwrap();
    assert_eq!(newest(&bob, &dm).reactions[0].emoji, ":toast:");
    bob.react(&dm, &breakfast, None).await.unwrap();
    assert!(own(&bob).is_empty() && bob.find_emoji("toa", 8).unwrap().iter().all(|one| one.custom.is_none()));
    bob.send_text(&dm, "What's :toast:?").await.unwrap();
    assert_eq!(seen(&bob, &newest(&bob, &dm)), []);
    bob.save_emoji(&id, "bread").unwrap();
    bob.send_text(&dm, ":bread: :bread:").await.unwrap();
    alice.sync().await.unwrap();
    assert_eq!(seen(&alice, &newest(&alice, &dm)), [("bread".to_owned(), here(&toast))]);
    // Alice calls it something else herself.
    assert_eq!((own(&alice), own(&bob)), (vec!["toast".to_owned()], vec!["bread".to_owned()]));

    // Under another name it's the same one, also as a reaction.
    let message = newest(&alice, &dm).id;
    bob.react(&dm, &message, Some(&id)).await.unwrap();
    alice.sync().await.unwrap();
    alice.react(&dm, &message, Some(&id)).await.unwrap();
    bob.sync().await.unwrap();
    for (client, names) in [(&alice, ["bob", "You"]), (&bob, ["You", "alice"])] {
        let [Reaction { emoji, custom: Some(custom), count: 2, names: there, mine: true }] =
            &newest(client, &dm).reactions[..]
        else {
            panic!("{:?}", newest(client, &dm).reactions)
        };
        assert_eq!((emoji.as_str(), custom.id(), &there[..]), (":bread:", id.clone(), &names.map(String::from)[..]));
    }
    bob.react(&dm, &message, None).await.unwrap();
    alice.sync().await.unwrap();
    assert_eq!(newest(&alice, &dm).reactions[0].count, 1);
    // With one that isn't there nobody can.
    assert!(alice.react(&dm, &message, Some(&"0".repeat(64))).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reaction_with_one_can_be_kept_too() {
    let server = server("").await;
    let (alice, bob, dm) = friends(&server).await;
    let crab = alice.add_emoji("crab_dance", &picture(128, 2)).unwrap().id();
    let message = newest(&bob, &dm).id;
    alice.react(&dm, &message, Some(&crab)).await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(bob.emoji_picture(&crab).unwrap(), here(&picture(128, 2)));
    // One that somebody else reacted with can be used there without keeping it.
    bob.react(&dm, &message, Some(&crab)).await.unwrap();
    assert_eq!(newest(&bob, &dm).reactions[0].count, 2);
    assert!(own(&bob).is_empty() && bob.recent_emoji(9).unwrap().is_empty());
    bob.save_emoji(&crab, "crab_dance").unwrap();
    assert_eq!(offered(&bob, "dance")[0], ":crab_dance:");
    assert!(!offered(&bob, "ance").contains(&":crab_dance:".to_owned()));
    // The one used last comes first.
    bob.add_emoji("crab", &picture(64, 3)).unwrap();
    assert_eq!(bob.recent_emoji(9).unwrap().iter().map(|one| one.text.as_str()).collect::<Vec<_>>(), [":crab_dance:"]);
    assert_eq!(offered(&bob, "crab")[..2], [":crab:", ":crab_dance:"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn ones_own_are_on_all_devices() {
    let server = server("").await;
    let (alice, bob, dm) = friends(&server).await;
    let phone = server.link(&alice, "phone").await;
    sync_all(&[&alice, &bob, &phone]).await;

    let toast = alice.add_emoji("toast", &picture(64, 1)).unwrap().id();
    // The last one is the first in the list.
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    alice.add_emoji("crab", &picture(64, 2)).unwrap();
    sync_all(&[&alice, &phone]).await;
    assert_eq!((own(&phone), phone.emoji_picture(&toast).unwrap()), (own(&alice), here(&picture(64, 1))));
    // Nobody else hears of it.
    bob.sync().await.unwrap();
    assert!(own(&bob).is_empty() && bob.messages(&dm, None, 9).unwrap().len() == 1);
    assert_eq!(bob.emoji_picture(&toast).unwrap(), EmojiPicture::Gone);

    // It's used there as here, called something else, and taken away.
    phone.send_text(&dm, ":toast:").await.unwrap();
    phone.save_emoji(&toast, "bread").unwrap();
    sync_all(&[&phone, &alice, &bob]).await;
    assert_eq!(own(&alice), ["crab", "bread"]);
    assert_eq!(seen(&bob, &newest(&bob, &dm)), [("toast".to_owned(), here(&picture(64, 1)))]);
    alice.remove_emoji(&toast).unwrap();
    sync_all(&[&alice, &phone]).await;
    assert_eq!((own(&alice), own(&phone)), (vec!["crab".to_owned()], vec!["crab".to_owned()]));
    // Where it was used it still is.
    assert_eq!(seen(&phone, &newest(&phone, &dm)), [("toast".to_owned(), here(&picture(64, 1)))]);

    // A device that comes later gets them with the history.
    let desk = server.link(&alice, "desk").await;
    alice.share_history_now(true).await.unwrap();
    desk.share_history_now(false).await.unwrap();
    sync_all(&[&alice, &desk]).await;
    assert_eq!(own(&desk), ["crab"]);
    let message = newest(&desk, &dm);
    desk.fetch_media(&dm).await.unwrap();
    assert_eq!(seen(&desk, &message), [("toast".to_owned(), here(&picture(64, 1)))]);
}

#[tokio::test(flavor = "multi_thread")]
async fn devices_that_are_in_no_conversation_together_share_them_with_the_history() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let phone = server.link(&alice, "phone").await;
    let toast = alice.add_emoji("toast", &picture(64, 1)).unwrap().id();
    alice.share_history_now(true).await.unwrap();
    phone.share_history_now(false).await.unwrap();
    assert_eq!((own(&phone), phone.emoji_picture(&toast).unwrap()), (own(&alice), here(&picture(64, 1))));
    // What's taken away doesn't come back out of an older one, and the others
    // needn't wait for hours to hear of it.
    phone.remove_emoji(&toast).unwrap();
    alice.share_history_now(true).await.unwrap();
    phone.share_history_now(false).await.unwrap();
    assert!(own(&phone).is_empty());
    alice.share_history_now(false).await.unwrap();
    assert!(own(&alice).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn they_stay_through_changes_captions_and_forwarding() {
    let server = server("").await;
    let (alice, bob, dm) = friends(&server).await;
    let toast = alice.add_emoji("toast", &picture(64, 1)).unwrap().id();
    let sent = alice.send_text(&dm, "a :toast:").await.unwrap();
    // It isn't hers any more, but the message has it, whatever else is changed.
    alice.remove_emoji(&toast).unwrap();
    alice.add_emoji("crab", &picture(64, 2)).unwrap();
    alice.edit_message(&dm, &sent.id, "a :toast: and a :crab:").await.unwrap();
    bob.sync().await.unwrap();
    let both = [("toast".to_owned(), here(&picture(64, 1))), ("crab".to_owned(), here(&picture(64, 2)))];
    for client in [&alice, &bob] {
        assert_eq!(seen(client, &newest(client, &dm)), both);
    }

    // Bob has neither, and shows them to somebody all the same.
    let carol = server.register("carol", "phone").await;
    let other = bob.start_dm("carol").await.unwrap();
    bob.forward(&dm, &[sent.id], &other).await.unwrap();
    carol.sync().await.unwrap();
    carol.accept_request(&other).unwrap();
    carol.fetch_media(&other).await.unwrap();
    assert_eq!(seen(&carol, &newest(&carol, &other)), both);

    let photo = NewFile { name: "a.png".into(), mime: "image/png".into(), content: Content::Bytes(picture(900, 7)) };
    alice.send_files(&dm, vec![photo], Some("Look :crab:"), None).await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(seen(&bob, &newest(&bob, &dm)), both[1..]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_picture_that_is_gone_comes_back_with_somebody_who_has_it() {
    let server = server("").await;
    let (alice, bob, dm) = friends(&server).await;
    let toast = alice.add_emoji("toast", &picture(64, 1)).unwrap().id();
    let crab = alice.add_emoji("crab", &picture(64, 2)).unwrap().id();
    let sent = alice.send_text(&dm, ":toast: :crab:").await.unwrap();
    for file in std::fs::read_dir(server.data_dir().join("blobs")).unwrap() {
        std::fs::remove_file(file.unwrap().path()).unwrap();
    }
    bob.sync().await.unwrap();
    let [no_toast, no_crab] = ["toast", "crab"].map(|name| (name.to_owned(), EmojiPicture::Gone));
    assert_eq!(seen(&bob, &newest(&bob, &dm)), [no_toast, no_crab.clone()]);
    assert!(bob.save_emoji(&toast, "toast").is_err(), "there's nothing to keep");

    // Another device of hers has it, too, and puts it there itself.
    let phone = server.link(&alice, "phone").await;
    alice.share_history_now(true).await.unwrap();
    phone.share_history_now(false).await.unwrap();
    sync_all(&[&alice, &bob, &phone]).await;
    phone.send_text(&dm, "This :toast:").await.unwrap();
    bob.sync().await.unwrap();
    // The message from before has it back as well.
    let before = || bob.messages(&dm, None, 2).unwrap().into_iter().find(|message| message.id == sent.id).unwrap();
    let [toast, crab_too] =
        [("toast", 1), ("crab", 2)].map(|(name, content)| (name.to_owned(), here(&picture(64, content))));
    assert_eq!(seen(&bob, &newest(&bob, &dm)), std::slice::from_ref(&toast));
    assert_eq!(seen(&bob, &before()), [toast.clone(), no_crab]);
    // So has one that's changed, with what isn't theirs any more, too.
    phone.remove_emoji(&crab).unwrap();
    phone.edit_message(&dm, &sent.id, "Oh :toast: :crab:").await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(seen(&bob, &before()), [toast, crab_too]);
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_fetched_for_a_stranger() {
    let server = server("").await;
    let line = BadConnection::to(&server).await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register_over(&line, "bob", "phone").await;
    let laptop = server.link(&bob, "laptop").await;
    alice.add_emoji("toast", &picture(64, 1)).unwrap();
    let dm = alice.start_dm("bob").await.unwrap();
    let sent = alice.send_text(&dm, "Hello :toast:").await.unwrap();
    let toast = sent.body.emojis()[0].id();
    alice.react(&dm, &sent.id, Some(&toast)).await.unwrap();
    line.take_asked();
    sync_all(&[&bob, &laptop]).await;
    let asked = line.take_asked();
    assert!(asked.iter().all(|path| !path.contains("/blobs/")), "{asked:?}");
    // Nor does anything say that it's on its way: its name can be read.
    for client in [&bob, &laptop] {
        assert_eq!(seen(client, &newest(client, &dm)), [("toast".to_owned(), EmojiPicture::Gone)]);
    }
    // Once it's somebody he knows, it is: on his other device, too.
    bob.accept_request(&dm).unwrap();
    assert_eq!(seen(&bob, &newest(&bob, &dm)), [("toast".to_owned(), EmojiPicture::Coming)]);
    sync_all(&[&bob, &laptop]).await;
    for client in [&bob, &laptop] {
        assert_eq!(seen(client, &newest(client, &dm)), [("toast".to_owned(), here(&picture(64, 1)))]);
    }

    // So it is with a group, once he writes to one of them himself.
    let carol = server.register("carol", "phone").await;
    carol.add_emoji("crab", &picture(64, 2)).unwrap();
    let trip = carol.create_group("Trip", &["bob".into()]).await.unwrap();
    carol.send_text(&trip, "Come along :crab:").await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(seen(&bob, &newest(&bob, &trip)), [("crab".to_owned(), EmojiPicture::Gone)]);
    bob.start_dm("carol").await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(seen(&bob, &newest(&bob, &trip)), [("crab".to_owned(), here(&picture(64, 2)))]);

    // One that he makes his own he has, whoever it's from.
    let dora = server.register("dora", "phone").await;
    let hat = dora.add_emoji("hat", &picture(64, 3)).unwrap().id();
    let dm = dora.start_dm("bob").await.unwrap();
    dora.send_text(&dm, "Look :hat:").await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(bob.emoji_picture(&hat).unwrap(), EmojiPicture::Gone);
    bob.save_emoji(&hat, "hat").unwrap();
    assert_eq!(bob.emoji_picture(&hat).unwrap(), EmojiPicture::Coming);
    bob.sync().await.unwrap();
    assert_eq!(bob.emoji_picture(&hat).unwrap(), here(&picture(64, 3)));
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_connection_they_wait() {
    let server = server("").await;
    let line = BadConnection::to(&server).await;
    let alice = server.register_over(&line, "alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    alice.send_text(&dm, "hi").await.unwrap();
    bob.sync().await.unwrap();
    bob.accept_request(&dm).unwrap();
    line.set_offline(true);
    let toast = alice.add_emoji("toast", &picture(64, 1)).unwrap().id();
    let hi = newest(&alice, &dm).id;
    let _ = alice.send_text(&dm, "Later :toast:").await;
    let _ = alice.react(&dm, &hi, Some(&toast)).await;
    let waits = newest(&alice, &dm);
    assert_eq!(
        (waits.status, seen(&alice, &waits)),
        (MessageStatus::Sending, vec![("toast".to_owned(), here(&picture(64, 1)))])
    );
    // Changed while it waits, it only has what's in it then.
    alice.add_emoji("crab", &picture(64, 2)).unwrap();
    alice.edit_message(&dm, &waits.id, "Later :crab:").await.unwrap();

    line.set_offline(false);
    // The first time, its picture gets lost on the way.
    line.lose_next("/v1/blobs", Lost::Request);
    for _ in 0..3 {
        let _ = alice.send_waiting().await;
        let _ = alice.sync().await;
    }
    assert!(line.all_lost());
    bob.sync().await.unwrap();
    let messages = bob.messages(&dm, None, 9).unwrap();
    assert_eq!(seen(&bob, &messages[1]), [("crab".to_owned(), here(&picture(64, 2)))]);
    assert_eq!(messages.len(), 2);
    // It's there now, and needn't be put there again so soon.
    line.take_asked();
    alice.send_text(&dm, "Once more :crab:").await.unwrap();
    let asked = line.take_asked();
    assert!(!asked.is_empty() && asked.iter().all(|path| !path.contains("/blobs")), "{asked:?}");

    // Of a new one nobody hears anything, as she has no other device.
    alice.add_emoji("hat", &picture(64, 3)).unwrap();
    alice.sync().await.unwrap();
    let asked = line.take_asked();
    assert!(asked.iter().all(|path| !path.contains("/messages") && !path.contains("/blobs")), "{asked:?}");
    // The message waits with its picture.
    line.lose_next("/v1/blobs", Lost::Request);
    let _ = alice.send_text(&dm, "My :hat:").await;
    bob.sync().await.unwrap();
    assert_eq!(bob.messages(&dm, None, 9).unwrap().len(), 3);
    alice.send_waiting().await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(seen(&bob, &newest(&bob, &dm)), [("hat".to_owned(), here(&picture(64, 3)))]);

    // Bob's own connection breaks as he fetches one: it's there a little later.
    let carol_line = BadConnection::to(&server).await;
    let carol = server.register_over(&carol_line, "carol", "phone").await;
    let other = alice.start_dm("carol").await.unwrap();
    alice.send_text(&other, "hi").await.unwrap();
    carol.sync().await.unwrap();
    carol.accept_request(&other).unwrap();
    alice.send_text(&other, "See :toast:").await.unwrap();
    for _ in 0..4 {
        carol_line.lose_next("/v1/blobs/", Lost::Request);
    }
    let _ = carol.sync().await;
    assert_eq!(seen(&carol, &newest(&carol, &other)), [("toast".to_owned(), EmojiPicture::Coming)]);
    carol_line.lose_no_more();
    carol.sync().await.unwrap();
    assert_eq!(seen(&carol, &newest(&carol, &other)), [("toast".to_owned(), here(&picture(64, 1)))]);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_cant_be_one_is_refused() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let refused = |name: &str, bytes: &[u8]| alice.add_emoji(name, bytes).unwrap_err().to_string();
    for name in ["", "a", "12", "_toast", "to-ast", "crème", &"a".repeat(33)] {
        assert!(refused(name, &picture(64, 1)).starts_with("A name "), "{name}");
    }
    assert!(refused("toast", b"not a picture").contains("isn't a picture"));
    assert!(refused("toast", &picture(4000, 1)).contains("too large"));
    assert!(refused("toast", &[picture(64, 1), vec![0; 600 * 1024]].concat()).contains("too large"));
    let toast = alice.add_emoji("toast", &picture(64, 1)).unwrap().id();
    assert!(refused("Toast", &picture(64, 2)).contains("one called toast"));
    // Its own name isn't taken.
    alice.save_emoji(&toast, "toast").unwrap();
    alice.remove_emoji(&toast).unwrap();
    alice.add_emoji("toast", &picture(64, 2)).unwrap();
    // One may be called like a usual one, and comes instead of it then.
    // The last one is the first in the list.
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    alice.add_emoji("fire", &picture(64, 3)).unwrap();
    assert_eq!(own(&alice), ["fire", "toast"]);
}
