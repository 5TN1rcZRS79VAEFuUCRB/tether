//! Several people on several devices do things at random, over connections
//! that lose a good part of it, in apps that are closed and opened again.
//! Once it's quiet, everyone must have the same.
//!
//! `CHAOS_SEED=7 CHAOS_STEPS=400 cargo test -p tether-core --test chaos` to
//! try another round, or a longer one.

mod common;

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
    time::Duration,
};

use common::{BadConnection, TestServer, fake_livekit, server};
use rand::{Rng, SeedableRng, rngs::StdRng, seq::SliceRandom};
use tether_core::{
    Client, ClientConfig, Content, ConversationKind, ConversationState, Message, MessageBody, MessageStatus, NewFile,
};
use tokio::task::JoinHandle;

/// Longer than anything should take.
const TOO_LONG: Duration = Duration::from_secs(60);
const EMOJI: [&str; 3] = ["👍", "❤️", "😂"];

/// Who's in which call, as the call server knows.
type Calls = Arc<Mutex<BTreeMap<String, BTreeSet<String>>>>;

struct Phone {
    name: String,
    user: String,
    line: BadConnection,
    config: ClientConfig,
    client: Client,
    stream: JoinHandle<()>,
    /// The call it's in, and where that is.
    call: Mutex<Option<(String, String)>>,
    calls: Calls,
}

impl Phone {
    async fn restart(&mut self) {
        self.stream.abort();
        if let Some((_, call)) = self.call.get_mut().unwrap().take() {
            self.calls.lock().unwrap().get_mut(&call).unwrap().remove(&self.name);
        }
        self.client = Client::open(self.config.clone()).await.unwrap();
        self.stream = self.client.spawn_stream();
    }

    fn go_in(&self, chat: &str, call: &str) {
        *self.call.lock().unwrap() = Some((chat.to_owned(), call.to_owned()));
        self.calls.lock().unwrap().entry(call.to_owned()).or_default().insert(self.name.clone());
    }

    async fn hang_up(&self) -> String {
        let Some((chat, call)) = self.call.lock().unwrap().take() else { return "not in a call".into() };
        let empty = {
            let mut calls = self.calls.lock().unwrap();
            let there = calls.get_mut(&call).unwrap();
            there.remove(&self.name);
            there.is_empty()
        };
        let dm = self.client.conversation(&chat).unwrap().kind == ConversationKind::Dm;
        if !dm && !empty {
            return format!("hang up {call}, others go on");
        }
        format!("hang up {call}: {:?}", self.client.end_call(&chat, &call, false).await)
    }

    /// Something someone might do now, whether or not it works out.
    async fn act(&self, what: u32, pick: &mut StdRng, count: usize) -> String {
        let client = &self.client;
        let chats: Vec<_> = client
            .conversations()
            .unwrap()
            .into_iter()
            .filter(|chat| chat.state != ConversationState::Left && chat.kind != ConversationKind::Pending)
            .collect();
        let others: Vec<&str> =
            ["alice", "bob", "carol", "dave"].into_iter().filter(|name| *name != self.user).collect();
        let other = *others.choose(pick).unwrap();
        let Some(chat) = chats.choose(pick) else {
            return format!("start a chat with {other}: {:?}", client.start_dm(other).await.map(drop));
        };
        let id = &chat.id;
        let recent: Vec<Message> = client.messages(id, None, 12).unwrap();
        let recent: Vec<&Message> =
            recent.iter().filter(|m| !matches!(m.body, MessageBody::Notice { .. } | MessageBody::Deleted)).collect();
        let any = recent.choose(pick).copied();
        let mine = recent.iter().filter(|message| message.outgoing).copied().collect::<Vec<_>>();
        let mine = mine.choose(pick).copied();
        let text = format!("{} {count}", self.name);
        let title = &chat.title;
        match what {
            0..=34 => format!("write {text:?} in {title}: {:?}", client.send_text(id, &text).await.map(|m| m.status)),
            35..=41 => {
                let Some(any) = any else { return "nothing to answer".into() };
                let sent = client.send_reply(id, &text, Some(&any.id)).await;
                format!("answer {} with {text:?} in {title}: {:?}", any.id, sent.map(|message| message.status))
            }
            42..=46 => {
                let content = Content::Bytes(text.clone().into_bytes());
                let file = NewFile { name: text.clone(), mime: "text/plain".into(), content };
                format!("send a file {text:?} in {title}: {:?}", client.send_files(id, vec![file], None, None).await)
            }
            47..=58 => {
                let Some(any) = any else { return "nothing to react to".into() };
                let emoji = pick.gen_bool(0.8).then(|| *EMOJI.choose(pick).unwrap());
                format!("react {emoji:?} to {} in {title}: {:?}", any.id, client.react(id, &any.id, emoji).await)
            }
            59..=66 => {
                let Some(mine) = mine else { return "nothing to change".into() };
                let text = format!("{text}, changed");
                format!("change {} in {title}: {:?}", mine.id, client.edit_message(id, &mine.id, &text).await)
            }
            67..=71 => {
                let Some(mine) = mine else { return "nothing to delete".into() };
                format!("delete {} in {title}: {:?}", mine.id, client.delete_message(id, &mine.id).await)
            }
            72..=76 => {
                client.mark_read(id).unwrap();
                format!("read {title}: {:?}", client.send_read_receipt(id).await)
            }
            77..=79 => format!("start a chat with {other}: {:?}", client.start_dm(other).await.map(drop)),
            80..=84 if chat.kind == ConversationKind::Group => {
                let name = format!("Group {count}");
                format!("call {title} {name:?}: {:?}", client.rename_group(id, &name).await)
            }
            85..=89 if chat.kind == ConversationKind::Group => {
                let who = *["carol", "dave"].choose(pick).unwrap();
                format!("add {who} to {title}: {:?}", client.add_members(id, &[who.to_owned()]).await)
            }
            // Alice and Bob stay throughout.
            90..=92 if chat.kind == ConversationKind::Group => {
                let Some(out) = chat.members.iter().find(|person| ["carol", "dave"].contains(&&*person.username))
                else {
                    return "nobody to remove".into();
                };
                format!("take {} out of {title}: {:?}", out.username, client.remove_member(id, &out.user_id).await)
            }
            93..=94 if chat.kind == ConversationKind::Group && ["carol", "dave"].contains(&&*self.user) => {
                format!("leave {title}: {:?}", client.leave(id).await)
            }
            100..=103 if self.call.lock().unwrap().is_none() => {
                let started = client.start_call(id, pick.gen_bool(0.5)).await;
                if let Ok(call) = &started {
                    self.go_in(id, &call.call_id);
                }
                format!("call in {title}: {:?}", started.map(|call| (call.call_id, call.started)))
            }
            104..=109 => {
                let ringing = recent.iter().rev().find_map(|message| match &message.body {
                    MessageBody::Call { call_id, ended: false, .. } if !message.outgoing => Some(call_id.clone()),
                    _ => None,
                });
                let Some(call) = ringing.filter(|_| self.call.lock().unwrap().is_none()) else {
                    return self.hang_up().await;
                };
                if what > 107 {
                    return format!("decline {call} in {title}: {:?}", client.end_call(id, &call, true).await);
                }
                let joined = client.join_call(id, &call).await;
                if joined.is_ok() {
                    self.go_in(id, &call);
                }
                format!("answer {call} in {title}: {:?}", joined.map(drop))
            }
            110..=113 => self.hang_up().await,
            _ => format!("catch up: {:?}", client.sync().await),
        }
    }
}

/// What a message comes down to, without what's different on each device.
fn told(message: &Message, user: &str) -> String {
    let body = match &message.body {
        MessageBody::Text { text, reply_to, .. } => format!("{text:?}, to {reply_to:?}"),
        MessageBody::Attachment(attachment) => format!("file {:?}", attachment.name),
        MessageBody::Call { call_id, video, ended, record } => {
            format!("call {call_id}, video {video}, ended {ended}, answered {}", record.answered_at.is_some())
        }
        other => format!("{other:?}"),
    };
    let mut reactions: Vec<_> = message
        .reactions
        .iter()
        .flat_map(|reaction| {
            reaction.names.iter().map(|name| (if name == "You" { user } else { name }, &reaction.emoji))
        })
        .collect();
    reactions.sort();
    let edited = if message.edited { " (changed)" } else { "" };
    format!("{} {}: {body}{edited} {reactions:?}", message.id, message.sender_username)
}

async fn phone(server: &TestServer, calls: &Calls, user: &str, device: &str, first: Option<&Client>) -> Phone {
    let line = BadConnection::to(server).await;
    let name = format!("{user}-{device}");
    let config = ClientConfig { server_url: line.url.clone(), ..server.client_config(&name) };
    let client = match first {
        None => Client::register(config.clone(), user, device, "cli", None).await.unwrap(),
        Some(first) => {
            let pending = Client::begin_link(config.clone(), device, "cli").await.unwrap();
            let code = pending.code();
            let waiting = tokio::spawn(pending.wait());
            first.approve_link(&code).await.unwrap();
            waiting.await.unwrap().unwrap()
        }
    };
    let stream = client.spawn_stream();
    Phone { name, user: user.into(), line, config, client, stream, call: Mutex::new(None), calls: calls.clone() }
}

fn setting(name: &str, otherwise: u64) -> u64 {
    std::env::var(name).ok().and_then(|value| value.parse().ok()).unwrap_or(otherwise)
}

#[tokio::test(flavor = "multi_thread")]
async fn everyone_ends_up_with_the_same() {
    let seed = setting("CHAOS_SEED", 1);
    let steps = setting("CHAOS_STEPS", 120) as usize;
    let mut dice = StdRng::seed_from_u64(seed);
    let livekit = fake_livekit().await;
    let server = server(&format!(
        "[signup]\nper_ip_per_day = 100\nper_hour = 100\nnew_people_per_day = 100\n
         [livekit]\nws_url = \"wss://calls.example\"\napi_url = \"{livekit}\"\napi_key = \"key\"\napi_secret = \"{}\"\n",
        "s".repeat(32)
    ))
    .await;
    let calls = Calls::default();
    let mut phones = vec![
        phone(&server, &calls, "alice", "phone", None).await,
        phone(&server, &calls, "bob", "phone", None).await,
        phone(&server, &calls, "carol", "phone", None).await,
        phone(&server, &calls, "dave", "phone", None).await,
    ];
    let group = phones[0].client.create_group("Group", &["bob".into(), "carol".into()]).await.unwrap();
    for (user, at) in [("alice", 0), ("bob", 1)] {
        let laptop = phone(&server, &calls, user, "laptop", Some(&phones[at].client)).await;
        phones.push(laptop);
    }
    let mut log = Vec::new();
    // Every fourth time, devices also lose changes to groups, as when their
    // disk was full. They get back in, but don't have everything.
    let losing = seed % 4 == 3;
    let mut lost: BTreeSet<String> = BTreeSet::new();
    for count in 0..steps {
        if losing && dice.gen_bool(0.05) {
            let phone = phones.choose(&mut dice).unwrap();
            let gone = server
                .database()
                .execute(
                    "DELETE FROM inbox WHERE kind = 'commit' AND device_id = ?1",
                    [&phone.client.account().device_id],
                )
                .unwrap();
            log.push(format!("{count} {} loses {gone} changes", phone.name));
            if gone > 0 {
                lost.insert(phone.name.clone());
                // Nor can a device that isn't in a group yet get it from there.
                for other in phones.iter().filter(|other| other.user == phone.user) {
                    let groups = |device: &Phone| -> i64 {
                        server
                            .database()
                            .query_row(
                                "SELECT COUNT(*) FROM group_members WHERE device_id = ?1",
                                [&device.client.account().device_id],
                                |row| row.get(0),
                            )
                            .unwrap()
                    };
                    if groups(other) < groups(phone) {
                        lost.insert(other.name.clone());
                    }
                }
            }
        }
        // Up to three do something at the same time.
        let several = *[1, 1, 2, 3].choose(&mut dice).unwrap();
        let mut who: Vec<usize> = (0..phones.len()).collect();
        who.shuffle(&mut dice);
        who.truncate(several);
        match dice.gen_range(0..100) {
            0..=7 => {
                let offline = dice.gen_bool(0.5);
                log.push(format!("{count} {} offline: {offline}", phones[who[0]].name));
                phones[who[0]].line.set_offline(offline);
            }
            8..=15 => {
                let percent = *[0, 10, 40].choose(&mut dice).unwrap();
                log.push(format!("{count} {} loses {percent}%", phones[who[0]].name));
                phones[who[0]].line.set_flaky(percent);
            }
            16..=20 => {
                log.push(format!("{count} {} opened again", phones[who[0]].name));
                phones[who[0]].restart().await;
            }
            _ => {
                let mut doing = Vec::new();
                for at in who {
                    let (what, mut pick) = (dice.gen_range(0..114), StdRng::seed_from_u64(dice.r#gen()));
                    let phone = &phones[at];
                    doing.push(async move {
                        let done = tokio::time::timeout(TOO_LONG, phone.act(what, &mut pick, count)).await;
                        format!("{count} {} {}", phone.name, done.unwrap_or_else(|_| format!("{what}: STUCK")))
                    });
                }
                let done = futures_util::future::join_all(doing).await;
                let stuck = done.iter().any(|line| line.ends_with("STUCK"));
                log.extend(done);
                assert!(!stuck, "seed {seed}:\n{}", log.join("\n"));
            }
        }
        tokio::time::sleep(Duration::from_millis(dice.gen_range(0..40))).await;
    }

    for phone in &phones {
        phone.line.set_offline(false);
        phone.line.set_flaky(0);
    }
    let mut wrong = Vec::new();
    for phone in &phones {
        log.push(format!("{} {}", phone.name, phone.hang_up().await));
    }
    for round in 0..8 {
        for phone in &phones {
            match tokio::time::timeout(TOO_LONG, phone.client.finish_sending()).await {
                Ok(Ok(_)) => {}
                other => wrong.push(format!("round {round}: {} finishing: {other:?}", phone.name)),
            }
        }
    }

    // Someone taken out who lost just that hears of it on writing.
    for phone in phones.iter().filter(|phone| lost.contains(&phone.name)) {
        for chat in phone.client.conversations().unwrap() {
            if chat.state == ConversationState::Active {
                let _ = phone.client.send_text(&chat.id, "still here?").await;
            }
        }
    }
    if !lost.is_empty() {
        for _ in 0..4 {
            for phone in &phones {
                let _ = phone.client.finish_sending().await;
            }
        }
    }

    // Calls of those whose app was closed.
    reqwest::get(format!("{livekit}/everyone-left")).await.unwrap();
    for phone in &phones {
        phone.client.settle_calls(0, i64::MAX).await.unwrap();
    }

    // One that comes last has everything as well.
    let tablet = phone(&server, &calls, "alice", "tablet", Some(&phones[0].client)).await;
    phones.push(tablet);
    if lost.contains(&phones[0].name) {
        lost.insert("alice-tablet".into());
    }
    for _ in 0..3 {
        for phone in &phones {
            phone.client.finish_sending().await.unwrap();
        }
    }

    // A new device gets what came while it was being added this way.
    for upload in [true, false] {
        for phone in &phones {
            phone.client.share_history_now(upload).await.unwrap();
        }
    }

    // Every conversation, by who it's with.
    let mut chats: BTreeMap<String, Vec<(&Phone, tether_core::Conversation)>> = BTreeMap::new();
    for phone in &phones {
        if phone.client.anything_to_send().unwrap() {
            wrong.push(format!("{} still has something to send", phone.name));
        }
        for chat in phone.client.conversations().unwrap() {
            let name = match chat.kind {
                ConversationKind::Group if chat.id == group => "the group".into(),
                ConversationKind::Dm => {
                    let mut pair = [phone.user.as_str(), &chat.title];
                    pair.sort();
                    pair.join(" and ")
                }
                _ => {
                    wrong.push(format!("{} has {:?} {:?}", phone.name, chat.kind, chat.title));
                    continue;
                }
            };
            chats.entry(name).or_default().push((phone, chat));
        }
    }
    for (name, chat) in &chats {
        // Whoever came and went hasn't got everything.
        let all: Vec<_> = chat
            .iter()
            .filter(|(phone, _)| !lost.contains(&phone.name))
            .filter(|(phone, _)| name != "the group" || ["alice", "bob"].contains(&phone.user.as_str()))
            .collect();
        let has = |phone: &Phone, id: &str| {
            let messages = phone.client.messages(id, None, 500).unwrap();
            // One deleted before it went leaves its mark only here.
            let unsaid = |body: &MessageBody| matches!(body, MessageBody::Notice { .. } | MessageBody::Deleted);
            messages.into_iter().filter(|message| !unsaid(&message.body)).collect::<Vec<_>>()
        };
        // A call rings now or never: every answer about it may have got lost.
        let never: BTreeSet<String> = all
            .iter()
            .flat_map(|(phone, chat)| has(phone, &chat.id))
            .filter(|m| m.status == MessageStatus::Failed && matches!(m.body, MessageBody::Call { .. }))
            .map(|message| message.id)
            .collect();
        let mut everyone: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut orders: BTreeMap<Vec<String>, Vec<&str>> = BTreeMap::new();
        for (phone, conversation) in &all {
            let mut messages = has(phone, &conversation.id);
            messages.retain(|message| !never.contains(&message.id));
            for message in &messages {
                if message.status == MessageStatus::Failed {
                    log.push(format!("{} {name}: not sent: {}", phone.name, told(message, &phone.user)));
                    continue;
                }
                if message.status == MessageStatus::Sending {
                    wrong.push(format!("{} {name}: still sending: {}", phone.name, told(message, &phone.user)));
                }
                everyone.entry(told(message, &phone.user)).or_default().push(phone.name.clone());
            }
            let order = messages.iter().filter(|m| m.status != MessageStatus::Failed).map(|m| m.id.clone()).collect();
            orders.entry(order).or_default().push(&phone.name);
        }
        for (message, there) in &everyone {
            if there.len() != all.len() {
                wrong.push(format!("{name}: only {there:?} have {message}"));
            }
        }
        for (order, there) in orders.iter().skip(1) {
            let (first, others) = orders.first_key_value().unwrap();
            // What only some have was said above.
            let at = |ids: &[String], other: &[String]| ids.iter().filter(|id| other.contains(id)).cloned().collect();
            let (mine, theirs): (Vec<String>, Vec<String>) = (at(order, first), at(first, order));
            if let Some((mine, theirs)) = mine.iter().zip(&theirs).find(|(mine, theirs)| mine != theirs) {
                let time = |phone: &str, id: &str| {
                    let (phone, chat) = all.iter().find(|(there, _)| there.name == phone).unwrap();
                    let message = phone.client.message(&chat.id, id).unwrap().unwrap();
                    format!("{}{} at {}", id, if message.outgoing { " (own)" } else { "" }, message.received_at)
                };
                wrong.push(format!(
                    "{name}: {there:?} have {} before {}, but {others:?} {} before {}",
                    time(there[0], mine),
                    time(there[0], theirs),
                    time(others[0], theirs),
                    time(others[0], mine),
                ));
            }
        }
        // How a call went for someone is the same on all their devices.
        type Devices<'a> = BTreeMap<(bool, bool), Vec<&'a str>>;
        let mut took_part: BTreeMap<(&str, String), Devices> = BTreeMap::new();
        for (phone, conversation) in &all {
            for message in phone.client.messages(&conversation.id, None, 500).unwrap() {
                if let MessageBody::Call { call_id, ended, record, .. } = message.body {
                    if !ended {
                        wrong.push(format!("{name}: {call_id} goes on, on {}", phone.name));
                    }
                    let how = (record.joined, record.declined);
                    took_part.entry((&phone.user, call_id)).or_default().entry(how).or_default().push(&phone.name);
                }
            }
        }
        for ((_, call), how) in took_part.iter().filter(|(_, how)| how.len() > 1) {
            wrong.push(format!("{name}: {call}, by whether they joined and declined: {how:?}"));
        }
        let ids: BTreeSet<_> =
            chat.iter().map(|(phone, chat)| format!("{} {} {:?}", phone.name, chat.id, chat.state)).collect();
        let phones: BTreeSet<_> = chat.iter().map(|(phone, _)| &phone.name).collect();
        if phones.len() != chat.len() {
            wrong.push(format!("{name}: shown more than once: {ids:?}"));
        }
        for (phone, chat) in chat {
            if let Some(warning) = &chat.warning {
                wrong.push(format!("{name}, {}: {warning}", phone.name));
            }
            let other = all.iter().find(|(other, there)| other.user == phone.user && there.state != chat.state);
            if let Some((other, there)) = other {
                wrong.push(format!("{name}: {:?} on {}, {:?} on {}", chat.state, phone.name, there.state, other.name));
            }
        }
        let mut members: BTreeMap<Vec<String>, Vec<&str>> = BTreeMap::new();
        let mut titles: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (phone, chat) in chat.iter().filter(|(phone, chat)| {
            // Whoever hasn't accepted a request says nothing in it, and so
            // doesn't hear what they lost.
            chat.state == ConversationState::Active
                || chat.state == ConversationState::Request && !lost.contains(&phone.name)
        }) {
            let mut there: Vec<String> = chat.members.iter().map(|person| person.username.clone()).collect();
            there.push(phone.user.clone());
            there.sort();
            members.entry(there).or_default().push(&phone.name);
            titles.entry(&chat.title).or_default().push(&phone.name);
        }
        if members.len() > 1 {
            wrong.push(format!("{name}: who's in it: {members:?}"));
        }
        if name == "the group" && titles.len() > 1 {
            wrong.push(format!("{name}: what it's called: {titles:?}"));
        }
    }

    // Whoever reads everything on one device has read it on all, and the
    // others see it.
    for phone in phones.iter().filter(|phone| phone.name.ends_with("-phone")) {
        for chat in phone.client.conversations().unwrap() {
            phone.client.mark_read(&chat.id).unwrap();
            phone.client.send_read_receipt(&chat.id).await.unwrap();
        }
    }
    for _ in 0..2 {
        for phone in &phones {
            phone.client.finish_sending().await.unwrap();
        }
    }
    for phone in &phones {
        // A request says nothing about having been read.
        for chat in phone.client.conversations().unwrap().iter().filter(|chat| chat.state == ConversationState::Active)
        {
            if chat.unread > 0 {
                wrong.push(format!("{} hasn't read {} in {}", phone.name, chat.unread, chat.title));
            }
            let sent = phone.client.messages(&chat.id, None, 500).unwrap();
            let last = sent.iter().rev().find(|message| message.outgoing && message.status == MessageStatus::Sent);
            // Whoever came later may not have it.
            let has = |other: &Phone, id: &str| other.client.message(&chat.id, id).unwrap().is_some();
            let readers = phones.iter().filter(|other| {
                other.name.ends_with("-phone")
                    && other.user != phone.user
                    && chat.members.iter().any(|person| person.username == other.user)
                    && other.client.conversation(&chat.id).is_ok_and(|chat| chat.state == ConversationState::Active)
                    && last.is_some_and(|last| has(other, &last.id))
            });
            let of = readers.count();
            if let Some(last) = last
                && (last.seen_by as usize) < of
                && !matches!(last.body, MessageBody::Deleted)
            {
                let seen = last.seen_by;
                wrong.push(format!("{}: {} seen by {seen} of {of} in {}", phone.name, last.id, chat.title));
            }
        }
    }
    for phone in &phones {
        phone.stream.abort();
    }
    assert!(wrong.is_empty(), "seed {seed}:\n{}\n\nWRONG:\n{}", log.join("\n"), wrong.join("\n"));
}
