//! What to notify about, and what a notification says.
//!
//! The apps only show it: what's worth one is the same everywhere, and the
//! iPhone's notification extension, which runs apart from the app, has to
//! come to the same answer.

use std::collections::{BTreeSet, HashSet};

use rusqlite::{Connection, OptionalExtension, params};

use crate::{
    client::Client,
    error::Result,
    sync::username_or,
    views::{Announcement, AnnouncementKind, Event, MessageBody, NotificationContent, NotificationSettings},
};

/// Notifications cut off longer texts themselves, at various lengths.
const TEXT_LIMIT: usize = 1000;
/// A reaction older than this when it arrives is no news. Unlike messages,
/// nothing says whether it was seen on another device.
const REACTION_WINDOW_MS: i64 = 6 * 60 * 60 * 1000;

const SETTINGS: &str = "notifications";

/// Events of the inbox that wait until everything there is in, to tell what
/// is still news.
#[derive(Default)]
pub(crate) struct Waiting {
    events: Vec<Event>,
    /// Calls that were answered or declined on another device.
    handled: HashSet<String>,
    /// Calls that are over.
    over: HashSet<String>,
}

impl Waiting {
    /// Take an event that has to wait, or give it back to go out now.
    /// `silent`: it's no news on this device.
    pub fn take(&mut self, mut event: Event, silent: bool) -> Option<Event> {
        match &mut event {
            Event::Message { silent: quiet, .. } => *quiet = silent,
            Event::Announced { .. } if silent => return None,
            Event::Announced { .. } | Event::Ring { .. } => {}
            Event::CallHandled { call_id } => {
                self.handled.insert(call_id.clone());
                return Some(event);
            }
            Event::CallEnded { call_id, .. } => {
                self.over.insert(call_id.clone());
                return Some(event);
            }
            _ => return Some(event),
        }
        self.events.push(event);
        None
    }

    /// Who wrote something, but isn't known here yet.
    pub fn strangers(&self, connection: &Connection) -> BTreeSet<String> {
        let known = |user: &str| {
            connection.query_row("SELECT 1 FROM users WHERE user_id = ?1", params![user], |_| Ok(())).is_ok()
        };
        self.events
            .iter()
            .filter_map(|event| match event {
                Event::Message { message, .. } if !message.outgoing && !message.sender_user_id.is_empty() => {
                    Some(&message.sender_user_id)
                }
                _ => None,
            })
            .filter(|user| !known(user))
            .cloned()
            .collect()
    }

    /// What's left to tell, with announcements of what's news.
    pub fn finish(self, connection: &Connection, me: &Me) -> Vec<Event> {
        let mut events = Vec::new();
        let mut announced = Vec::new();
        let rang: HashSet<String> = self
            .events
            .iter()
            .filter_map(|event| match event {
                Event::Ring { call_id, .. } => Some(call_id.clone()),
                _ => None,
            })
            .filter(|call_id| !self.over.contains(call_id))
            .collect();
        for mut event in self.events {
            match &mut event {
                Event::Message { message, silent } => {
                    if message.sender_username == "someone" {
                        message.sender_username = username_or(connection, &message.sender_user_id, "someone");
                    }
                    let read = read_until(connection, me, &message.conversation_id);
                    *silent |= read.is_some_and(|until| until >= message.received_at);
                    let call = match &message.body {
                        MessageBody::Call { call_id, .. } => Some(call_id),
                        _ => None,
                    };
                    // A call that rings now, or was dealt with elsewhere.
                    let told = call.is_some_and(|call| rang.contains(call) || self.handled.contains(call));
                    if !*silent
                        && !told
                        && !message.outgoing
                        && let Some(announcement) = of_message(connection, me, &message.conversation_id, &message.id)
                    {
                        announced.push(announcement);
                    }
                }
                Event::Ring { call_id, .. } if self.handled.contains(call_id) || self.over.contains(call_id) => {
                    continue;
                }
                Event::Announced { announcement } => {
                    // It may have been taken back or replaced since.
                    let user = announcement.id.rsplit(':').next().unwrap_or_default();
                    let (conversation, message) = (&announcement.conversation_id, &announcement.message_id);
                    announced.extend(of_reaction(connection, me, conversation, message, user));
                    continue;
                }
                _ => {}
            }
            events.push(event);
        }
        events.extend(announced.into_iter().map(|announcement| Event::Announced { announcement }));
        events
    }
}

/// Whose device this is.
pub(crate) struct Me {
    pub user_id: String,
    pub username: String,
}

/// How far another of this account's devices (or this one) has read.
fn read_until(connection: &Connection, me: &Me, conversation_id: &str) -> Option<i64> {
    connection
        .query_row(
            "SELECT until FROM read_marks WHERE group_id = ?1 AND user_id = ?2",
            params![conversation_id, me.user_id],
            |row| row.get(0),
        )
        .ok()
}

/// What an announcement needs to know about its conversation.
struct Place {
    group: bool,
    name: Option<String>,
    request: bool,
    muted: bool,
}

fn place(connection: &Connection, conversation_id: &str) -> Option<Place> {
    connection
        .query_row(
            "SELECT kind != 'dm', name, state, muted AND (muted_until IS NULL OR muted_until > ?2)
             FROM conversations WHERE group_id = ?1 AND state != 'left'",
            params![conversation_id, crate::now_ms()],
            |row| {
                Ok(Place {
                    group: row.get(0)?,
                    name: row.get(1)?,
                    request: row.get::<_, String>(2)? == "request",
                    muted: row.get(3)?,
                })
            },
        )
        .optional()
        .ok()
        .flatten()
}

/// The announcement of a stored message from someone else, if it's worth one.
pub(crate) fn of_message(
    connection: &Connection,
    me: &Me,
    conversation_id: &str,
    message_id: &str,
) -> Option<Announcement> {
    let (sender, at, body): (String, i64, String) = connection
        .query_row(
            "SELECT sender_user_id, received_at, body FROM messages WHERE group_id = ?1 AND id = ?2 AND deleted = 0",
            params![conversation_id, message_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .ok()??;
    if sender == me.user_id {
        return None;
    }
    let settings = settings(connection);
    let place = place(connection, conversation_id)?;
    let (text, mention, picture, kind) = match serde_json::from_str(&body).ok()? {
        MessageBody::Text { text, reply_to, .. } => {
            let to_me = reply_to.is_some_and(|target| {
                sender_of(connection, conversation_id, &target).as_deref() == Some(me.user_id.as_str())
            });
            let mention = to_me || mentions(&text, &me.username);
            (crate::markup::plain(&text), mention, None, AnnouncementKind::Message)
        }
        MessageBody::Attachment(file) => {
            let caption = file.caption.as_deref().map(crate::markup::plain);
            let mention = caption.as_deref().is_some_and(|caption| mentions(caption, &me.username));
            let picture = file.mime.starts_with("image/").then(|| file.clone());
            (file.summary(caption.as_deref()), mention, picture, AnnouncementKind::Message)
        }
        MessageBody::Call { video, ended, .. } => {
            let text = match (ended, video) {
                (true, false) => "📞 Missed call",
                (true, true) => "📹 Missed video call",
                (false, false) => "📞 Started a call",
                (false, true) => "📹 Started a video call",
            };
            (text.to_owned(), false, None, AnnouncementKind::MissedCall { video })
        }
        MessageBody::Notice { .. } | MessageBody::Deleted => return None,
    };
    let mention = mention && place.group;
    let text = if place.request { format!("Message request: {text}") } else { text };
    // Calls ring in a muted conversation too.
    let call = matches!(kind, AnnouncementKind::MissedCall { .. });
    if place.muted && !call && !(mention && settings.mentions) {
        return None;
    }
    let announcement = Announcement {
        id: message_id.to_owned(),
        kind: if place.request { AnnouncementKind::Request } else { kind },
        mention,
        // Strangers don't get to show pictures.
        picture: picture.filter(|_| !place.request),
        at,
        ..new(connection, conversation_id, message_id, &sender, &place, text)
    };
    Some(discreet(announcement, settings.content))
}

/// The announcement of someone's reaction to a message of yours.
pub(crate) fn of_reaction(
    connection: &Connection,
    me: &Me,
    conversation_id: &str,
    message_id: &str,
    user_id: &str,
) -> Option<Announcement> {
    let settings = settings(connection);
    if !settings.reactions || user_id == me.user_id {
        return None;
    }
    let (emoji, at, sender, body): (String, i64, String, String) = connection
        .query_row(
            "SELECT r.emoji, r.at, m.sender_user_id, m.body FROM reactions r
             JOIN messages m ON m.group_id = r.group_id AND m.id = r.message_id AND m.deleted = 0
             WHERE r.group_id = ?1 AND r.message_id = ?2 AND r.user_id = ?3",
            params![conversation_id, message_id, user_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()
        .ok()??;
    let place = place(connection, conversation_id)?;
    if sender != me.user_id || place.muted || place.request {
        return None;
    }
    let text = match serde_json::from_str::<MessageBody>(&body).ok()?.preview() {
        preview if preview.is_empty() => format!("Reacted {emoji} to your message"),
        preview => format!("Reacted {emoji} to “{preview}”"),
    };
    let announcement = Announcement {
        id: reaction_id(message_id, user_id),
        kind: AnnouncementKind::Reaction,
        at,
        ..new(connection, conversation_id, message_id, user_id, &place, text)
    };
    Some(discreet(announcement, settings.content))
}

pub(crate) fn reaction_id(message_id: &str, user_id: &str) -> String {
    format!("{message_id}:{user_id}")
}

/// Whether a reaction that came at `at` is still news.
pub(crate) fn fresh_reaction(at: i64) -> bool {
    crate::now_ms() - at < REACTION_WINDOW_MS
}

fn new(
    connection: &Connection,
    conversation_id: &str,
    message_id: &str,
    sender: &str,
    place: &Place,
    text: String,
) -> Announcement {
    let sender_username = username_or(connection, sender, "Someone");
    let title = place.name.clone().filter(|_| place.group).unwrap_or_else(|| sender_username.clone());
    let text = text.trim();
    let text = match text.char_indices().nth(TEXT_LIMIT) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_owned(),
    };
    Announcement {
        conversation_id: conversation_id.to_owned(),
        id: message_id.to_owned(),
        kind: AnnouncementKind::Message,
        message_id: message_id.to_owned(),
        sender_user_id: sender.to_owned(),
        sender_username,
        title,
        group: place.group,
        text,
        picture: None,
        can_reply: !place.request,
        mention: false,
        at: 0,
    }
}

/// Leave out what the settings say not to show.
fn discreet(announcement: Announcement, content: NotificationContent) -> Announcement {
    if content == NotificationContent::Everything {
        return announcement;
    }
    let text = match announcement.kind {
        AnnouncementKind::Message => "New message",
        AnnouncementKind::Request => "Message request",
        AnnouncementKind::Reaction => "New reaction",
        AnnouncementKind::MissedCall { .. } => "Missed call",
    };
    let shown = Announcement { text: text.into(), picture: None, ..announcement };
    if content == NotificationContent::Sender {
        return shown;
    }
    Announcement {
        sender_user_id: String::new(),
        sender_username: "Tether".into(),
        title: "Tether".into(),
        group: false,
        can_reply: false,
        mention: false,
        ..shown
    }
}

fn sender_of(connection: &Connection, conversation_id: &str, message_id: &str) -> Option<String> {
    connection
        .query_row(
            "SELECT sender_user_id FROM messages WHERE group_id = ?1 AND id = ?2",
            params![conversation_id, message_id],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten()
}

/// Whether `text` has `@username` in it, as a word of its own.
fn mentions(text: &str, username: &str) -> bool {
    let (text, username) = (text.to_lowercase(), username.to_lowercase());
    let part = |letter: char| letter.is_alphanumeric() || letter == '_';
    text.match_indices(&format!("@{username}")).any(|(at, found)| {
        // A dot belongs to a name too, but not at its end.
        let after = text[at + found.len()..].trim_start_matches('.');
        !text[..at].chars().next_back().is_some_and(part) && !after.chars().next().is_some_and(part)
    })
}

fn settings(connection: &Connection) -> NotificationSettings {
    connection
        .query_row("SELECT value FROM preferences WHERE name = ?1", params![SETTINGS], |row| row.get::<_, String>(0))
        .ok()
        .and_then(|value| serde_json::from_str(&value).ok())
        .unwrap_or_default()
}

impl Client {
    pub(crate) fn me(&self) -> Me {
        let account = self.account();
        Me { user_id: account.user_id.clone(), username: account.username.clone() }
    }

    /// What this device notifies about, and how.
    pub fn notification_settings(&self) -> NotificationSettings {
        settings(&self.db())
    }

    pub fn set_notification_settings(&self, settings: NotificationSettings) -> Result<()> {
        let value = serde_json::to_string(&settings).map_err(|error| crate::Error::Invalid(error.to_string()))?;
        self.db().execute(
            "INSERT INTO preferences (name, value) VALUES (?1, ?2)
             ON CONFLICT (name) DO UPDATE SET value = excluded.value",
            params![SETTINGS, value],
        )?;
        Ok(())
    }

    /// How many unread messages there are, for the number on the app's icon.
    /// Muted conversations don't count.
    pub fn unread_total(&self) -> Result<u32> {
        Ok(self.db().query_row(
            "SELECT COALESCE(SUM(unread), 0) FROM conversations
             WHERE state != 'left' AND merged_into IS NULL
             AND NOT (muted AND (muted_until IS NULL OR muted_until > ?1))",
            params![crate::now_ms()],
            |row| row.get(0),
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_counts_only_as_a_word() {
        for text in ["@bob", "hey @Bob, look", "(@bob)", "ok @bob.", "@bobby and @bob", "@bob... hm"] {
            assert!(mentions(text, "bob"), "{text}");
        }
        for text in ["bob", "@bobby", "me@bob", "@bob_2", "@bob.smith", "@ bob"] {
            assert!(!mentions(text, "bob"), "{text}");
        }
    }
}
