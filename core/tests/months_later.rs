//! Groups and people some months on: what a device is added to a group with
//! (a key package) says how long it's good for, and everybody checks that.
//!
//! The server and all clients run in this process, whose clock can be set
//! forward: `clock_gettime` here takes the place of the C library's.

#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;

use std::{
    ffi::{c_int, c_long},
    sync::atomic::{AtomicI64, Ordering},
};

use common::*;
use tether_core::{Client, ConversationState};

#[repr(C)]
pub struct Timespec {
    seconds: i64,
    nanoseconds: i64,
}

unsafe extern "C" {
    fn syscall(number: c_long, ...) -> c_long;
}

/// How many seconds the clock on the wall is ahead, how many it was when this
/// test began, and the most it ever was.
static AHEAD: AtomicI64 = AtomicI64::new(0);
static BEGUN: AtomicI64 = AtomicI64::new(0);
static MOST: AtomicI64 = AtomicI64::new(0);

/// # Safety
/// As the C library's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn clock_gettime(clock: c_int, time: *mut Timespec) -> c_int {
    const SYS_CLOCK_GETTIME: c_long = 228;
    const CLOCK_REALTIME: c_int = 0;
    unsafe {
        let result = syscall(SYS_CLOCK_GETTIME, clock as c_long, time) as c_int;
        if result == 0 && clock == CLOCK_REALTIME {
            (*time).seconds += AHEAD.load(Ordering::SeqCst);
        }
        result
    }
}

const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;

/// There's one clock for all, so one test at a time. Each begins where the
/// last one ended: the server never gives an earlier time than before.
async fn one_at_a_time() -> tokio::sync::MutexGuard<'static, ()> {
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let one = ONE.lock().await;
    BEGUN.store(MOST.load(Ordering::SeqCst), Ordering::SeqCst);
    it_is(0);
    one
}

/// Set the clock so many seconds ahead of when the test began.
fn it_is(ahead: i64) {
    let ahead = BEGUN.load(Ordering::SeqCst) + ahead;
    AHEAD.store(ahead, Ordering::SeqCst);
    MOST.fetch_max(ahead, Ordering::SeqCst);
}

async fn settle(clients: &[&Client]) {
    for _ in 0..3 {
        sync_all(clients).await;
    }
}

/// Quit the app and start it again.
async fn restart(server: &TestServer, client: Client) -> Client {
    let config = server.client_config(&format!("{}-phone", client.account().username));
    drop(client);
    let client = Client::open(config).await.unwrap();
    settle(&[&client]).await;
    client
}

fn warned(client: &Client, conversation: &str) -> bool {
    client.conversation(conversation).unwrap().warning.is_some_and(|warning| warning.contains("missed something"))
}

fn lose(server: &TestServer, client: &Client, kind: &str) {
    let lost = server
        .database()
        .execute("DELETE FROM inbox WHERE kind = ?1 AND device_id = ?2", [kind, &client.account().device_id])
        .unwrap();
    assert!(lost > 0, "there was one to lose");
}

#[tokio::test(flavor = "multi_thread")]
async fn people_and_groups_can_be_joined_years_later() {
    let _one = one_at_a_time().await;
    let server = server("[signup]\nper_ip_per_day = 100\n").await;
    let mut alice = server.register("alice", "phone").await;
    let mut bob = server.register("bob", "phone").await;
    let dave = server.register("dave", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();
    let trip = alice.create_group("Trip", &["bob".into()]).await.unwrap();
    settle(&[&bob]).await;
    bob.accept_request(&dm).unwrap();
    bob.accept_request(&trip).unwrap();
    settle(&[&alice, &bob]).await;
    bob.send_text(&trip, "hi").await.unwrap();
    settle(&[&alice, &bob]).await;

    let begun = std::time::SystemTime::now();
    for (nth, years) in [1, 5, 11].into_iter().enumerate() {
        it_is(years * 365 * DAY);
        assert!(begun.elapsed().unwrap().as_secs() as i64 >= years * 365 * DAY, "the clock can be set");
        // By then what they had on the server isn't good any more.
        if years == 11 {
            alice = restart(&server, alice).await;
            bob = restart(&server, bob).await;
        }
        let carol = format!("carol{nth}");
        let carol = server.register(&carol, "phone").await;
        carol.start_dm("bob").await.unwrap();
        alice.add_members(&trip, &[carol.account().username.clone()]).await.unwrap();
        settle(&[&carol, &alice, &bob]).await;
        assert_eq!(carol.conversations().unwrap().len(), 2);
        carol.accept_request(&trip).ok();
        carol.send_text(&trip, "hello all").await.unwrap();

        let name = format!("laptop{nth}");
        let laptop = server.link(&alice, &name).await;
        settle(&[&alice, &laptop, &bob]).await;
        laptop.send_text(&dm, &name).await.unwrap();
        settle(&[&alice, &bob]).await;
        assert_eq!(texts(&bob, &dm).last().unwrap(), &format!("alice: {name}"));
        assert_eq!(texts(&bob, &trip).last().unwrap(), &format!("{}: hello all", carol.account().username));
        if years == 5 {
            // His phone was in a drawer from the start.
            alice.start_dm("dave").await.unwrap();
            dave.sync().await.unwrap();
            assert_eq!(dave.conversations().unwrap().len(), 1);
        }
    }
}

/// A phone that was off for months hears that somebody was added back then.
#[tokio::test(flavor = "multi_thread")]
async fn a_phone_that_was_off_for_months_keeps_up() {
    let _one = one_at_a_time().await;
    let server = server("").await;
    let alice = server.register("alice", "phone").await;
    let carol = server.register("carol", "phone").await;
    server.register("dave", "phone").await;
    let trip = alice.create_group("Trip", &["carol".into()]).await.unwrap();
    settle(&[&carol]).await;
    carol.accept_request(&trip).unwrap();
    settle(&[&alice, &carol]).await;
    it_is(20 * DAY);
    alice.add_members(&trip, &["dave".into()]).await.unwrap();
    alice.send_text(&trip, "welcome").await.unwrap();
    it_is(100 * DAY);
    carol.sync().await.unwrap();
    assert!(!warned(&carol, &trip));
    assert_eq!(texts(&carol, &trip), ["alice: welcome"]);
}

/// The other system on that computer keeps local time, say.
#[tokio::test(flavor = "multi_thread")]
async fn a_clock_hours_slow_costs_nothing() {
    let _one = one_at_a_time().await;
    let server = server("").await;
    let alice = server.register("alice", "phone").await;
    let carol = server.register("carol", "phone").await;
    let trip = alice.create_group("Trip", &["carol".into()]).await.unwrap();
    settle(&[&carol]).await;
    carol.accept_request(&trip).unwrap();
    settle(&[&alice, &carol]).await;
    server.register("dave", "phone").await;
    alice.add_members(&trip, &["dave".into()]).await.unwrap();
    alice.send_text(&trip, "welcome").await.unwrap();
    it_is(-8 * HOUR);
    carol.sync().await.unwrap();
    assert!(!warned(&carol, &trip));
    assert_eq!(texts(&carol, &trip), ["alice: welcome"]);
}

/// A device was put back, but what let it in got lost: it asks again after
/// some hours, and is put back again. If that keeps happening, it's let be
/// for a day.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_is_put_back_again_but_not_all_the_time() {
    let _one = one_at_a_time().await;
    let server = server("").await;
    let alice = server.register("alice", "phone").await;
    let bob = server.register("bob", "phone").await;
    server.register("dave", "phone").await;
    let trip = alice.create_group("Trip", &["bob".into()]).await.unwrap();
    let work = alice.create_group("Work", &["bob".into()]).await.unwrap();
    settle(&[&bob]).await;
    bob.accept_request(&trip).unwrap();
    bob.accept_request(&work).unwrap();
    settle(&[&alice, &bob]).await;
    alice.add_members(&trip, &["dave".into()]).await.unwrap();
    lose(&server, &bob, "commit");
    alice.send_text(&trip, "hi").await.unwrap();
    let epoch = || -> i64 {
        server.database().query_row("SELECT epoch FROM groups WHERE group_id = ?1", [&trip], |row| row.get(0)).unwrap()
    };
    let begun = epoch();
    bob.sync().await.unwrap();
    alice.sync().await.unwrap();
    assert_eq!(epoch(), begun + 2, "alice put him back");
    lose(&server, &bob, "welcome");
    // Not again right away.
    settle(&[&bob, &alice, &bob]).await;
    assert_eq!(epoch(), begun + 2);
    assert!(warned(&bob, &trip));

    let mut now = 0;
    let mut times = 1;
    loop {
        now += 7 * HOUR;
        it_is(now);
        bob.sync().await.unwrap();
        let before = epoch();
        alice.sync().await.unwrap();
        if epoch() == before {
            break;
        }
        times += 1;
        assert!(times <= 20, "there's no end to it");
        lose(&server, &bob, "welcome");
    }
    // Being added in the first place counts as well.
    assert_eq!(times, 9);
    assert!(warned(&bob, &trip));
    it_is(now + 30 * HOUR);
    settle(&[&bob, &alice, &bob]).await;
    assert!(!warned(&bob, &trip));
    assert_eq!(bob.conversation(&trip).unwrap().state, ConversationState::Active);
    alice.send_text(&trip, "are you there?").await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(texts(&bob, &trip), ["alice: are you there?"]);
}

/// Versions up to 0.2.51 made key packages that were good for 84 days. The
/// first start of a newer one replaces them.
#[tokio::test(flavor = "multi_thread")]
async fn key_packages_of_older_versions_are_replaced_once() {
    let _one = one_at_a_time().await;
    let server = server("").await;
    let bob = server.register("bob", "phone").await;
    let there = || -> (i64, i64) {
        server
            .database()
            .query_row("SELECT SUM(last_resort = 0), MAX(id * last_resort) FROM key_packages", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap()
    };
    settle(&[&bob]).await;
    let before = there();
    let bob = restart(&server, bob).await;
    assert_eq!(there(), before, "they last");
    let config = server.client_config("bob-phone");
    drop(bob);
    {
        let database = rusqlite::Connection::open(config.data_dir.join("tether.db")).unwrap();
        database.execute_batch(&format!("PRAGMA key = \"x'{}'\";", hex::encode(config.db_key))).unwrap();
        database.execute("UPDATE account SET lasting_keys = 0", []).unwrap();
    }
    let bob = Client::open(config).await.unwrap();
    settle(&[&bob]).await;
    let after = there();
    assert_eq!(after.0, before.0 + 60);
    assert!(after.1 > before.1, "another last resort");
    let _bob = restart(&server, bob).await;
    assert_eq!(there(), after, "only once");
}
