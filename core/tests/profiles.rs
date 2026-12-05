mod common;

use common::{server, sync_all};
use tether_core::Event;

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
