//! What to notify about, and what a notification says.
//!
//! The apps only show it: what's worth one is the same everywhere, and the
//! iPhone's notification extension, which runs apart from the app, has to
//! come to the same answer.

use std::collections::{BTreeSet, HashSet};

use rusqlite::{Connection, OptionalExtension, params};

use crate::{
    attachments::AlbumItem,
    client::Client,
    error::Result,
    markup::mentions,
    payload::{Album, Attachment},
    sync::{IS_CALL, username_or},
    views::{
        Announcement, AnnouncementKind, CallRecord, Event, Message, MessageBody, NotificationContent,
        NotificationSettings,
    },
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
        let mut announced: Vec<Announcement> = Vec::new();
        let mut more = Vec::new();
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
                    if *silent || told || message.outgoing {
                        // No news.
                    } else if let MessageBody::Attachment(Attachment { album: Some(album), .. }) = &message.body {
                        match of_album_item(connection, me, message, album) {
                            Some((announcement, true)) => announced.push(announcement),
                            Some((announcement, false)) => {
                                match announced.iter_mut().find(|one: &&mut Announcement| one.id == announcement.id) {
                                    Some(one) => *one = announcement,
                                    None => more.push(Event::AnnouncementChanged { announcement }),
                                }
                            }
                            None => {}
                        }
                    } else {
                        announced.extend(of_message(connection, me, &message.conversation_id, &message.id));
                    }
                }
                Event::Ring { conversation_id, call_id, .. }
                    if self.handled.contains(call_id) || self.over.contains(call_id) =>
                {
                    let now = of_call(connection, me, conversation_id, call_id, true);
                    announced.extend(now.filter(|now| announced.iter().all(|one| one.id != now.id)));
                    continue;
                }
                Event::Announced {
                    announcement:
                        Announcement {
                            conversation_id,
                            message_id,
                            kind: AnnouncementKind::MissedCall { .. } | AnnouncementKind::CallStarted { .. },
                            ..
                        },
                } => {
                    let now = of_message(connection, me, conversation_id, message_id);
                    announced.extend(now.filter(|now| announced.iter().all(|one| one.id != now.id)));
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
        events.extend(more);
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
    let (text, mention, picture, kind) = match serde_json::from_str(&body).ok()? {
        MessageBody::Text { text, reply_to, .. } => {
            let mention = is_for(connection, me, conversation_id, &text, reply_to.as_deref());
            (crate::markup::plain(&text), mention, None, AnnouncementKind::Message)
        }
        MessageBody::Attachment(file) => of_files(connection, me, conversation_id, &[&file], 1),
        // Nobody has missed one that they could have joined.
        MessageBody::Call { ended: true, record: CallRecord { waits: true, rang_at: None, .. }, .. } => return None,
        // Nor one that they were in or didn't want.
        MessageBody::Call { record, .. } if record.joined || record.declined => return None,
        MessageBody::Call { video, ended: false, record: CallRecord { waits: true, .. }, .. } => {
            // Whole, as it stands below the group's name without theirs before it.
            let who = username_or(connection, &sender, "Someone");
            let text = format!("{who} started a {}", if video { "video call" } else { "call" });
            (text, false, None, AnnouncementKind::CallStarted { video })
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
    announce(connection, conversation_id, message_id, &sender, at, (text, mention, picture, kind))
}

/// What to tell of a call that somebody should have been rung for, and wasn't.
/// `later`: only if that was after it had begun, as that was told then.
pub(crate) fn of_call(
    connection: &Connection,
    me: &Me,
    conversation_id: &str,
    call_id: &str,
    later: bool,
) -> Option<Announcement> {
    let (message_id, body): (String, String) = connection
        .query_row(
            &format!(
                "SELECT id, body FROM messages WHERE group_id = ?1 AND {IS_CALL}
                 AND json_extract(body, '$.call_id') = ?2"
            ),
            params![conversation_id, call_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .ok()?;
    let MessageBody::Call { record, .. } = serde_json::from_str(&body).ok()? else { return None };
    if later && record.rang_at.is_none() {
        return None;
    }
    of_message(connection, me, conversation_id, &message_id)
}

/// What's said of something: its text, whether it's meant for you, and a
/// picture with it.
type Said = (String, bool, Option<Attachment>, AnnouncementKind);

/// Whether what someone answers is something you sent.
fn is_mine(connection: &Connection, me: &Me, conversation_id: &str, reply_to: Option<&str>) -> bool {
    reply_to
        .is_some_and(|target| sender_of(connection, conversation_id, target).as_deref() == Some(me.user_id.as_str()))
}

/// Whether something someone wrote is meant for you: it answers you, or has
/// your @name in it.
fn is_for(connection: &Connection, me: &Me, conversation_id: &str, text: &str, reply_to: Option<&str>) -> bool {
    is_mine(connection, me, conversation_id, reply_to) || !mentions(text, &me.username).is_empty()
}

/// `count` files that were sent together, of which `files` are here.
fn of_files(connection: &Connection, me: &Me, conversation_id: &str, files: &[&Attachment], count: usize) -> Said {
    let caption = files.iter().find_map(|file| file.caption.as_deref()).map(crate::markup::plain);
    let mention = caption.as_deref().is_some_and(|caption| !mentions(caption, &me.username).is_empty())
        || files.iter().any(|file| is_mine(connection, me, conversation_id, file.reply_to.as_deref()));
    let picture = files.first().filter(|file| file.mime.starts_with("image/")).map(|file| (*file).clone());
    let text = Attachment::summary_of_all(files, count, caption.as_deref());
    (text, mention, picture, AnnouncementKind::Message)
}

/// Files that were sent together arrive one by one, but are one piece of
/// news: the first is announced (`true`) for all of them, and a later one
/// only changes what that says (`false`), if it does.
fn of_album_item(connection: &Connection, me: &Me, message: &Message, album: &Album) -> Option<(Announcement, bool)> {
    let (conversation_id, sender) = (&message.conversation_id, &message.sender_user_id);
    // Here or on another device.
    let read_until: i64 = connection
        .query_row("SELECT read_sent FROM conversations WHERE group_id = ?1", params![conversation_id], |row| {
            row.get(0)
        })
        .ok()?;
    let mut items = crate::attachments::album(connection, conversation_id, sender, album).ok()?;
    items.retain(|item| item.received_at > read_until);
    let place = items.iter().position(|item| item.message_id == message.id)?;
    let of = |items: &[AlbumItem]| {
        let first = items.first()?;
        let files: Vec<&Attachment> = items.iter().map(|item| &item.file).collect();
        let count = files.len().max(album.count.min(100) as usize);
        let said = of_files(connection, me, conversation_id, &files, count);
        announce(connection, conversation_id, &first.message_id, sender, first.received_at, said)
    };
    let now = of(&items[..=place])?;
    match of(&items[..place]) {
        None => Some((now, true)),
        Some(before) => (now != before).then_some((now, false)),
    }
}

/// The announcement of what someone else sent, if the settings allow it.
fn announce(
    connection: &Connection,
    conversation_id: &str,
    message_id: &str,
    sender: &str,
    at: i64,
    (text, mention, picture, kind): Said,
) -> Option<Announcement> {
    let settings = settings(connection);
    let place = place(connection, conversation_id)?;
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
        ..new(connection, conversation_id, message_id, sender, &place, text)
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
             WHERE r.group_id = ?1 AND r.message_id = ?2 AND r.user_id = ?3 AND r.emoji != ''",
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

/// The announcement of messages of yours that waited for a connection and
/// weren't sent after all: one for all of them in a conversation, muted or
/// not. `to`: what it's called.
pub(crate) fn of_unsent(connection: &Connection, conversation_id: &str, to: &str) -> Option<Announcement> {
    let bodies: Vec<String> = connection
        .prepare_cached(
            "SELECT body FROM messages WHERE group_id = ?1 AND status = 'failed' AND deleted = 0
             AND json_extract(body, '$.type') IN ('text', 'attachment') ORDER BY received_at DESC",
        )
        .and_then(|mut found| found.query_map(params![conversation_id], |row| row.get(0))?.collect())
        .ok()?;
    let text = match bodies.as_slice() {
        [] => return None,
        [body] => serde_json::from_str::<MessageBody>(body).ok()?.preview(),
        several => format!("{} messages", several.len()),
    };
    let (title, text) = match settings(connection).content {
        NotificationContent::Nothing => ("Tether".to_owned(), "A message wasn't sent.".to_owned()),
        content => {
            let text =
                if content == NotificationContent::Everything { text } else { "Open the chat to try again.".into() };
            (format!("Not sent to {to}"), text)
        }
    };
    Some(Announcement {
        conversation_id: conversation_id.to_owned(),
        id: "unsent".into(),
        kind: AnnouncementKind::NotSent,
        message_id: String::new(),
        // From nobody.
        sender_user_id: String::new(),
        sender_username: title.clone(),
        title,
        group: false,
        text,
        picture: None,
        can_reply: false,
        mention: false,
        at: crate::now_ms(),
    })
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
        AnnouncementKind::CallStarted { .. } => "New call",
        AnnouncementKind::NotSent => "Not sent",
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

    /// The groups with something unread that's meant for you: an answer to a
    /// message of yours, or your @name.
    pub fn mentioned(&self) -> Result<Vec<String>> {
        /// Of more than this, only the newest are looked at.
        const MOST: u32 = 500;
        let (connection, me) = (self.db(), self.me());
        let unread: Vec<(String, u32)> = connection
            .prepare_cached("SELECT group_id, unread FROM conversations WHERE kind = 'group' AND unread > 0")?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut mentioned = Vec::new();
        for (id, unread) in unread {
            let bodies: Vec<String> = connection
                .prepare_cached(&format!(
                    "SELECT body FROM messages WHERE group_id = ?1 AND {} ORDER BY received_at DESC LIMIT ?3",
                    crate::sync::to_read("messages", "?2")
                ))?
                .query_map(params![id, me.user_id, unread.min(MOST)], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            let found = bodies.iter().any(|body| match serde_json::from_str(body) {
                Ok(MessageBody::Text { text, reply_to, .. }) => {
                    is_for(&connection, &me, &id, &text, reply_to.as_deref())
                }
                Ok(MessageBody::Attachment(file)) => {
                    let caption = file.caption.as_deref().unwrap_or_default();
                    is_for(&connection, &me, &id, caption, file.reply_to.as_deref())
                }
                _ => false,
            });
            if found {
                mentioned.push(id);
            }
        }
        Ok(mentioned)
    }

    /// How many unread messages there are, for the number on the app's icon.
    /// A conversation marked as unread counts as one, muted ones don't.
    pub fn unread_total(&self) -> Result<u32> {
        Ok(self.db().query_row(
            "SELECT COALESCE(SUM(MAX(unread, marked)), 0) FROM conversations
             WHERE state != 'left' AND merged_into IS NULL
             AND NOT (muted AND (muted_until IS NULL OR muted_until > ?1))",
            params![crate::now_ms()],
            |row| row.get(0),
        )?)
    }
}
