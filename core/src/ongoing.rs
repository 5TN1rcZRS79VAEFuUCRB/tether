//! A group's call goes on for as long as somebody is in it, and whoever wants
//! to comes in. So its chat says who's there, which the server is asked for as
//! long as there's such a call.

use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use rusqlite::{Connection, params};
use tether_proto::{OngoingCall, OngoingCallRequest};

use crate::{
    client::{Client, person},
    error::Result,
    sync::{CALL_STARTS_WITHIN_MS, IS_CALL, to_read},
    views::{Announcement, Event, InACall, MessageBody, Person},
};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// How often the server is asked who's in the calls: while Tether is used
/// here, and while it isn't.
const ASK_EVERY: (Duration, Duration) = (Duration::from_secs(5), Duration::from_secs(30));
/// Whoever says they're joining a call is in it this much later.
const JOINING: Duration = Duration::from_millis(1500);
/// Nobody has been in a call for this long: it's over. For a moment that's
/// also so when the call server is started anew.
const OVER_AFTER: Duration = Duration::from_secs(25);

/// What the server said about a group's call.
#[derive(Debug, Clone, Default)]
pub(crate) struct Known {
    call_id: String,
    /// User ids, whoever came first at the front. Older servers don't say.
    people: Vec<String>,
    /// Since when nobody is in it.
    empty: Option<Instant>,
}

/// A call that can be joined.
struct Open {
    call_id: String,
    /// User id.
    starter: String,
    /// By the server's clock (ms).
    since: i64,
    group: bool,
    unread: bool,
}

/// By conversation, of the last day (see `settle_calls`).
fn open_calls(connection: &Connection, me: &str) -> Result<BTreeMap<String, Open>> {
    Ok(connection
        .prepare_cached(&format!(
            "SELECT m.group_id, json_extract(m.body, '$.call_id'), m.sender_user_id, m.received_at, c.kind = 'group',
                 {} AND c.unread > (SELECT COUNT(*) FROM messages later
                                    WHERE later.group_id = m.group_id AND later.received_at > m.received_at AND {})
             FROM messages m JOIN conversations c ON c.group_id = m.group_id
             WHERE m.received_at > ?1 AND m.status NOT IN ('sending', 'failed')
             AND json_extract(m.body, '$.type') = 'call' AND json_extract(m.body, '$.ended') IS NOT 1
             ORDER BY m.received_at",
            to_read("m", "?2"),
            to_read("later", "?2"),
        ))?
        .query_map(params![crate::now_ms() - DAY_MS, me], |row| {
            let call = Open {
                call_id: row.get(1)?,
                starter: row.get(2)?,
                since: row.get(3)?,
                group: row.get(4)?,
                unread: row.get(5)?,
            };
            Ok((row.get(0)?, call))
        })?
        .collect::<rusqlite::Result<_>>()?)
}

impl Client {
    /// The calls going on that can be joined, by conversation, of the last day
    /// (see `settle_calls`).
    pub fn ongoing_calls(&self) -> Result<BTreeMap<String, InACall>> {
        self.calls_going_on(crate::now_ms())
    }

    #[doc(hidden)]
    pub fn calls_going_on(&self, now: i64) -> Result<BTreeMap<String, InACall>> {
        let connection = self.db();
        let open = open_calls(&connection, &self.account().user_id)?;
        let known = self.inner.in_calls.lock().unwrap().clone();
        // By this device's clock, as it's compared with that.
        let ahead = self.api().clock_skew().unwrap_or_default() * 1000;
        open.into_iter()
            .filter_map(|(conversation_id, call)| {
                let people = match known.get(&conversation_id).filter(|known| known.call_id == call.call_id) {
                    _ if !call.group => Vec::new(),
                    Some(known) => known.people.clone(),
                    // Nobody has said it yet, but who called is there.
                    None if now - (call.since + ahead) < CALL_STARTS_WITHIN_MS => vec![call.starter.clone()],
                    // It may be over since long ago, as after a night without Tether. The server is being asked.
                    None => return None,
                };
                Some((conversation_id, call, people))
            })
            .map(|(conversation_id, call, people)| {
                let call = InACall {
                    call_id: call.call_id,
                    people: self.in_call(&connection, people)?,
                    since: call.since + ahead,
                    unread: call.unread,
                };
                Ok((conversation_id, call))
            })
            .collect()
    }

    /// Who these are, you before the others.
    fn in_call(&self, connection: &Connection, mut people: Vec<String>) -> Result<Vec<Person>> {
        let me = &self.account().user_id;
        people.sort_by_key(|user| user != me);
        let mut there = Vec::new();
        for user in people {
            let known = person(connection, &user)?;
            let nobody = Person {
                username: "Someone".into(),
                user_id: user,
                verified: false,
                key_changed: false,
                contact: false,
                blocked: false,
            };
            let mut one = known.unwrap_or(nobody);
            if one.user_id == *me {
                one.username = "You".into();
            }
            there.push(one);
        }
        Ok(there)
    }

    /// The call that's ringing now, if one is, as an [`Event::Ring`]: for a
    /// phone that's woken to ring when something else has fetched the call
    /// already, like the iPhone's notification extension.
    pub fn ringing(&self) -> Result<Option<Event>> {
        let connection = self.db();
        let mut found = connection.prepare_cached(&format!(
            "SELECT m.group_id, m.sender_user_id, m.received_at, m.body
             FROM messages m JOIN conversations c ON c.group_id = m.group_id
             WHERE m.received_at > ?1 AND m.sender_user_id != ?2 AND c.state = 'active' AND {IS_CALL}
             ORDER BY m.received_at DESC"
        ))?;
        let calls = found.query_map(params![crate::now_ms() - DAY_MS, self.account().user_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, i64>(2)?, row.get::<_, String>(3)?))
        })?;
        for call in calls {
            let (conversation_id, from_user_id, began, body) = call?;
            let Ok(MessageBody::Call { call_id, video, ended: false, record }) = serde_json::from_str(&body) else {
                continue;
            };
            let rang = if record.waits { record.rang_at } else { Some(began) };
            if !record.joined && !record.declined && rang.is_some_and(|at| self.still_rings(at)) {
                return Ok(Some(Event::Ring { conversation_id, call_id, from_user_id, video }));
            }
        }
        Ok(None)
    }

    /// What to tell of a call where nothing can ring for it.
    pub fn instead_of_ringing(&self, conversation_id: &str, call_id: &str) -> Option<Announcement> {
        crate::notify::of_call(&self.db(), &self.me(), conversation_id, call_id)
    }

    /// This device left a group's call that others may still be in.
    pub fn left_call(&self, conversation_id: &str) {
        let me = &self.account().user_id;
        if let Some(known) = self.inner.in_calls.lock().unwrap().get_mut(conversation_id) {
            known.people.retain(|user| user != me);
        }
        self.emit(Event::ConversationsChanged);
        self.inner.calls_changed.notify_one();
    }

    /// Keep up with who's in the calls of groups.
    pub(crate) async fn follow_calls(&self) {
        let mut in_use = self.inner.in_use.subscribe();
        loop {
            let going_on = self.look_into_calls(Instant::now()).await.unwrap_or_else(|error| {
                tracing::info!("couldn't ask who's in a call: {error}");
                true
            });
            let wait = if *in_use.borrow_and_update() { ASK_EVERY.0 } else { ASK_EVERY.1 };
            tokio::select! {
                _ = tokio::time::sleep(wait), if going_on => {}
                Ok(()) = in_use.changed() => {}
                _ = self.inner.calls_changed.notified() => tokio::time::sleep(JOINING).await,
            }
        }
    }

    /// Ask who's in the calls of groups. `false`: there are none.
    #[doc(hidden)]
    pub async fn look_into_calls(&self, at: Instant) -> Result<bool> {
        let mut open = open_calls(&self.db(), &self.account().user_id)?;
        open.retain(|_, call| call.group);
        let before = self.inner.in_calls.lock().unwrap().clone();
        let mut now = BTreeMap::new();
        for (conversation_id, call) in &open {
            let request = OngoingCallRequest { group_id: conversation_id.clone(), people: true };
            let answer: Result<OngoingCall> = self.api().post("/v1/calls/ongoing", &request).await;
            let answer = match answer {
                Ok(answer) => answer,
                Err(error) if error.is_temporary() => return Err(error),
                // Not in that conversation any more, or an older server.
                Err(error) => {
                    tracing::info!("couldn't ask about a call: {error}");
                    continue;
                }
            };
            let known = before.get(conversation_id).filter(|known| known.call_id == call.call_id).cloned();
            let there = answer.calls.into_iter().find(|there| there.call_id == call.call_id);
            if answer.call_ids.contains(&call.call_id) {
                let people = there.map(|there| there.people).unwrap_or_default();
                let known = Known { call_id: call.call_id.clone(), people, empty: None };
                now.insert(conversation_id.clone(), known);
            // Not there yet, otherwise.
            } else if let Some(mut known) = known {
                let since = *known.empty.get_or_insert(at);
                if at.saturating_duration_since(since) < OVER_AFTER {
                    now.insert(conversation_id.clone(), known);
                } else {
                    self.over(conversation_id, &call.call_id)?;
                }
            }
        }
        let people = |calls: &BTreeMap<String, Known>| -> Vec<(String, String, Vec<String>)> {
            calls.iter().map(|(id, known)| (id.clone(), known.call_id.clone(), known.people.clone())).collect()
        };
        let changed = people(&before) != people(&now);
        *self.inner.in_calls.lock().unwrap() = now;
        if changed {
            self.emit(Event::ConversationsChanged);
        }
        Ok(!open.is_empty())
    }
}
