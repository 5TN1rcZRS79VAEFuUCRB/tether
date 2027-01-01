mod common;

use std::collections::HashMap;

use common::{server, sync_all};
use tether_core::{Client, Event, Hues, hues_of_picture};

/// Profile pictures reach the people you talk to (and your other devices),
/// end to end encrypted, and the server keeps them past the attachment expiry.
#[tokio::test(flavor = "multi_thread")]
async fn profile_pictures_reach_everyone() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let carol = server.register("carol", "phone").await;
    let alice_id = alice.account().user_id.clone();

    let dm = alice.start_dm("bob").await.unwrap();
    alice.send_text(&dm, "hi").await.unwrap();
    bob.sync().await.unwrap();
    bob.accept_request(&dm).unwrap();
    assert_eq!(bob.picture(&alice_id).unwrap(), None);

    // Alice sets a picture: Bob gets it without either of them sending a message.
    let picture = b"\x89PNG not really, but the core doesn't look".to_vec();
    let mut bob_events = bob.events();
    alice.set_picture(Some(&picture), "image/png").await.unwrap();
    assert_eq!(alice.picture(&alice_id).unwrap().as_deref(), Some(picture.as_slice()));
    bob.sync().await.unwrap();
    assert_eq!(bob.picture(&alice_id).unwrap().as_deref(), Some(picture.as_slice()));
    let mut told = false;
    while let Ok(event) = bob_events.try_recv() {
        told |= matches!(event, Event::PictureChanged { ref id } if *id == alice_id);
    }
    assert!(told, "bob's app hears the picture changed");

    // The server holds only ciphertext.
    for path in walk(&server.data_dir()) {
        let bytes = std::fs::read(&path).unwrap();
        assert!(!bytes.windows(picture.len()).any(|window| window == picture.as_slice()), "{path:?} has the picture");
    }

    // Someone who joins later learns it from what Alice sends.
    let group = bob.create_group("pals", &["alice".into(), "carol".into()]).await.unwrap();
    sync_all(&[&alice, &bob, &carol]).await;
    carol.accept_request(&group).ok();
    sync_all(&[&alice, &bob, &carol]).await;
    alice.send_text(&group, "hello pals").await.unwrap();
    carol.sync().await.unwrap();
    assert_eq!(carol.picture(&alice_id).unwrap().as_deref(), Some(picture.as_slice()));

    // Alice's linked phone has it too.
    let alice_phone = server.link(&alice, "phone").await;
    sync_all(&[&alice, &bob, &carol, &alice_phone]).await;
    alice.send_text(&dm, "from the laptop").await.unwrap();
    alice_phone.sync().await.unwrap();
    assert_eq!(alice_phone.picture(&alice_id).unwrap().as_deref(), Some(picture.as_slice()));

    // Removing it removes it everywhere.
    alice.set_picture(None, "").await.unwrap();
    sync_all(&[&bob, &carol]).await;
    assert_eq!(bob.picture(&alice_id).unwrap(), None);
    assert_eq!(carol.picture(&alice_id).unwrap(), None);
}

/// Whoever has a picture has its colour, and everybody else one for their name.
#[tokio::test(flavor = "multi_thread")]
async fn people_wear_their_pictures_colours() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let alice_id = alice.account().user_id.clone();
    let dm = alice.start_dm("bob").await.unwrap();
    alice.send_text(&dm, "hi").await.unwrap();
    bob.sync().await.unwrap();
    bob.accept_request(&dm).unwrap();

    let people = HashMap::from([(alice_id.clone(), "alice".to_owned())]);
    let hues = || bob.hues(people.clone(), HashMap::new()).unwrap();
    // As an app would draw them.
    let plain = |colour: [u8; 4]| colour.repeat(64 * 64);
    let named = hues();
    assert!(named.unseen.is_empty() && named.of["alice"] != named.of["bob"], "{named:?}");

    // Far enough from Bob's own.
    alice.set_picture(Some(b"something blue"), "image/png").await.unwrap();
    bob.sync().await.unwrap();
    let waiting = hues();
    assert_eq!(waiting, Hues { unseen: vec![alice_id.clone()], ..named.clone() });
    let picture = plain([40, 90, 210, 255]);
    bob.look_at_picture(&alice_id, &picture).unwrap();
    let blue = hues_of_picture(&picture)[0];
    let worn = Hues { of: [("alice".into(), blue), ("bob".into(), named.of["bob"])].into(), unseen: vec![] };
    assert_eq!(hues(), worn);

    // If an older Tether looked at it, in another way, this one looks again,
    // and she keeps her colour until then.
    let seen = bob.kept("picture-colours").unwrap().unwrap();
    let (before, after) = seen.split_once('/').unwrap();
    bob.keep("picture-colours", &format!("{before}:{}", after.split_once(':').unwrap().1)).unwrap();
    assert_eq!(hues(), Hues { unseen: vec![alice_id.clone()], ..worn.clone() });
    bob.look_at_picture(&alice_id, &picture).unwrap();
    assert_eq!(hues(), worn);

    // The next one is looked at too, and until then she keeps her colour.
    alice.set_picture(Some(b"something black and white"), "image/png").await.unwrap();
    bob.sync().await.unwrap();
    let waiting = hues();
    assert_eq!((waiting.of["alice"], &waiting.unseen[..]), (blue, &[alice_id.clone()][..]));
    bob.look_at_picture(&alice_id, &plain([90, 90, 90, 255])).unwrap();
    assert_eq!(hues(), named, "without a clear colour it's the one for her name");

    // One that can't be read isn't looked at again and again.
    alice.set_picture(Some(b"something broken"), "image/png").await.unwrap();
    bob.sync().await.unwrap();
    bob.look_at_picture(&alice_id, &[]).unwrap();
    assert_eq!(hues(), named);
    alice.set_picture(None, "").await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(hues(), named);
}

/// People have the same colours on all devices of an account, also where those
/// were given out one after the other.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_device_gives_people_the_same_colours() {
    let server = server("").await;
    let (alice, bob) = (server.register("alice", "phone").await, server.register("bob", "phone").await);
    let dm = alice.start_dm("bob").await.unwrap();
    bob.sync().await.unwrap();
    bob.accept_request(&dm).unwrap();
    bob.set_picture(Some(b"something blue"), "image/png").await.unwrap();
    let hues = |client: &Client| {
        let people = [&alice, &bob].map(|person| (person.account().user_id, person.account().username));
        client.hues(people.into(), HashMap::new()).unwrap()
    };
    let blue = [40, 90, 210, 255].repeat(64 * 64);
    alice.sync().await.unwrap();
    alice.look_at_picture(&bob.account().user_id, &blue).unwrap();
    let before = hues(&alice);
    // She has the same picture's colour now, and he made room for her.
    alice.set_picture(Some(b"something blue, too"), "image/png").await.unwrap();
    alice.look_at_picture(&alice.account().user_id, &blue).unwrap();
    let now = hues(&alice);
    assert!(now.of["alice"] == before.of["bob"] && now.of["bob"] != before.of["bob"], "{before:?} {now:?}");

    let desk = server.link(&alice, "desk").await;
    desk.sync().await.unwrap();
    let there = hues(&desk);
    assert_eq!((&there.of, there.unseen.len()), (&now.of, 2), "before it has looked at the pictures");
    for person in [&alice, &bob] {
        desk.look_at_picture(&person.account().user_id, &blue).unwrap();
    }
    assert_eq!(hues(&desk), now);
}

/// A group's picture reaches its members, including ones who join later, and
/// any member can change or remove it.
#[tokio::test(flavor = "multi_thread")]
async fn group_pictures_reach_members() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let carol = server.register("carol", "phone").await;
    let dave = server.register("dave", "phone").await;

    let group = alice.create_group("pals", &["bob".into(), "carol".into()]).await.unwrap();
    sync_all(&[&alice, &bob, &carol]).await;
    bob.accept_request(&group).unwrap();
    carol.accept_request(&group).unwrap();
    assert_eq!(bob.picture(&group).unwrap(), None);

    // Alice sets it; everyone in the group gets it, with a notice.
    let picture = b"a group picture, encrypted for the group".to_vec();
    let mut bob_events = bob.events();
    alice.set_group_picture(&group, Some(&picture), "image/png").await.unwrap();
    assert_eq!(alice.picture(&group).unwrap().as_deref(), Some(picture.as_slice()));
    sync_all(&[&bob, &carol]).await;
    assert_eq!(bob.picture(&group).unwrap().as_deref(), Some(picture.as_slice()));
    assert_eq!(carol.picture(&group).unwrap().as_deref(), Some(picture.as_slice()));
    let mut told = false;
    while let Ok(event) = bob_events.try_recv() {
        told |= matches!(event, Event::PictureChanged { ref id } if *id == group);
    }
    assert!(told, "bob's app hears the group's picture changed");
    let notices: Vec<String> = bob
        .messages(&group, None, 50)
        .unwrap()
        .into_iter()
        .filter_map(|message| match message.body {
            tether_core::MessageBody::Notice { text } => Some(text),
            _ => None,
        })
        .collect();
    assert!(notices.iter().any(|text| text == "alice changed the group picture."), "{notices:?}");

    // The server holds only ciphertext.
    for path in walk(&server.data_dir()) {
        let bytes = std::fs::read(&path).unwrap();
        assert!(!bytes.windows(picture.len()).any(|window| window == picture.as_slice()), "{path:?} has the picture");
    }

    // Someone added later gets it with the group's details.
    bob.add_members(&group, &["dave".into()]).await.unwrap();
    sync_all(&[&alice, &bob, &carol, &dave]).await;
    dave.accept_request(&group).ok();
    sync_all(&[&dave]).await;
    assert_eq!(dave.picture(&group).unwrap().as_deref(), Some(picture.as_slice()));

    // Another member changes it, then removes it.
    let second = b"carol's choice".to_vec();
    carol.set_group_picture(&group, Some(&second), "image/jpeg").await.unwrap();
    sync_all(&[&alice, &bob, &dave]).await;
    for client in [&alice, &bob, &dave] {
        assert_eq!(client.picture(&group).unwrap().as_deref(), Some(second.as_slice()));
    }
    carol.set_group_picture(&group, None, "").await.unwrap();
    sync_all(&[&alice, &bob, &dave]).await;
    for client in [&alice, &bob, &carol, &dave] {
        assert_eq!(client.picture(&group).unwrap(), None);
    }

    // DMs have no group picture.
    let dm = alice.start_dm("bob").await.unwrap();
    assert!(alice.set_group_picture(&dm, Some(&picture), "image/png").await.is_err());
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files.extend(walk(&path));
        } else {
            files.push(path);
        }
    }
    files
}
