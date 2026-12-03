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
        told |= matches!(event, Event::PictureChanged { ref user_id } if *user_id == alice_id);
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
