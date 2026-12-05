mod common;

use common::{server, sync_all, texts};

/// A device that joined a conversation late (so MLS never gave it the
/// earlier messages) fills them in from the history another device of the
/// same account backed up; the server only ever holds ciphertext.
#[tokio::test(flavor = "multi_thread")]
async fn own_devices_fill_in_missing_history() {
    let server = server("").await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    alice.send_text(&dm, "the secret plan").await.unwrap();
    sync_all(&[&alice, &bob]).await;
    bob.accept_request(&dm).unwrap();
    bob.send_text(&dm, "sounds good").await.unwrap();
    sync_all(&[&alice, &bob]).await;

    let desk = server.link(&alice, "desk").await;
    sync_all(&[&alice, &bob, &desk]).await;
    desk.forget_messages(&dm).unwrap();
    assert!(texts(&desk, &dm).is_empty());

    alice.share_history_now(true).await.unwrap();
    // Nothing readable on the server.
    let blobs: Vec<_> = std::fs::read_dir(server.data_dir().join("blobs")).unwrap().collect();
    assert!(!blobs.is_empty());
    for file in blobs {
        let bytes = std::fs::read(file.unwrap().path()).unwrap();
        assert!(!bytes.windows(15).any(|window| window == b"the secret plan"));
    }
    desk.share_history_now(false).await.unwrap();
    assert_eq!(texts(&desk, &dm), ["alice: the secret plan", "bob: sounds good"]);

    // Another account's backup is its own: bob's doesn't reach alice's devices.
    bob.share_history_now(true).await.unwrap();
    desk.forget_messages(&dm).unwrap();
    desk.share_history_now(false).await.unwrap();
    assert!(texts(&desk, &dm).is_empty(), "nothing new since it last looked");

    // A device uploading takes in the backup first, so nothing is lost: the
    // desk (still missing the messages) uploads, the laptop forgets them too,
    // and the laptop gets them back from the desk's upload.
    alice.share_history_now(true).await.unwrap();
    desk.share_history_now(true).await.unwrap();
    assert_eq!(texts(&desk, &dm).len(), 2, "took in the laptop's before uploading");
    alice.forget_messages(&dm).unwrap();
    alice.share_history_now(false).await.unwrap();
    assert_eq!(texts(&alice, &dm), ["alice: the secret plan", "bob: sounds good"]);
}
