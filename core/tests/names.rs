//! Everyone in a conversation knows what it is and what it's called.

mod common;

use common::*;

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
