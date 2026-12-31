//! What the apps show: conversations, messages and people.

use serde::{Deserialize, Serialize};

use crate::payload::{Attachment, CustomEmoji};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub user_id: String,
    pub username: String,
    pub device_id: String,
    pub server_url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConversationKind {
    Dm,
    Group,
    /// Joined, but the conversation's details haven't arrived yet.
    Pending,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConversationState {
    Active,
    /// Someone who isn't a contact started it; it waits to be accepted.
    Request,
    /// This device left or was removed.
    Left,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub user_id: String,
    pub username: String,
    pub verified: bool,
    /// Their identity key changed since it was first seen.
    pub key_changed: bool,
    pub contact: bool,
    pub blocked: bool,
}

/// One of the account's devices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    /// What it's called: the phone's model, or the computer's name.
    pub name: String,
    /// `ios`, `android`, `linux`, `windows` or `cli`.
    pub platform: String,
    /// The one this is.
    pub current: bool,
    pub added_at: i64,
    /// When it was last connected to the server.
    pub last_used: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversation {
    /// Hex MLS group id.
    pub id: String,
    pub kind: ConversationKind,
    /// The group's name, or the other person's username for a DM.
    pub title: String,
    pub state: ConversationState,
    /// Everyone in it except you, by name.
    pub members: Vec<Person>,
    pub unread: u32,
    /// Marked as unread by hand, on this device, though it's been read.
    pub marked_unread: bool,
    pub last_activity: i64,
    pub last_message: Option<String>,
    /// Who the last message is from, where a list should say: "You", or in
    /// a group the person's username.
    pub last_sender: Option<String>,
    /// The last message is yours, and wasn't sent.
    pub last_unsent: bool,
    /// Shown above the conversation when something looks wrong.
    pub warning: Option<String>,
    /// Kept at the top of the list, on this device.
    pub pinned: bool,
    /// Its messages don't notify, on this device. Calls still ring.
    pub muted: bool,
    /// When they do again (ms), if muted for a while only.
    pub muted_until: Option<i64>,
}

// Only the messages of the open chat are there at a time.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MessageBody {
    Text {
        text: String,
        #[serde(default)]
        reply_to: Option<String>,
        /// What a link in it leads to.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        link: Option<Box<crate::payload::LinkPreview>>,
        /// Those in it that somebody made.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        emojis: Vec<CustomEmoji>,
    },
    Attachment(Attachment),
    Call {
        call_id: String,
        video: bool,
        /// Everyone has left, so there's nothing to join.
        #[serde(default)]
        ended: bool,
        /// How it went, as far as this device knows.
        #[serde(default)]
        record: CallRecord,
    },
    /// Something happened in the conversation, such as someone joining.
    Notice {
        text: String,
    },
    Deleted,
}

/// How a call went.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CallRecord {
    /// When someone else than who started it joined.
    pub answered_at: Option<i64>,
    /// You did, on one of your devices.
    pub joined: bool,
    /// You did, or in a DM the other one.
    pub declined: bool,
    /// Calls from before Tether kept track don't have this, even over.
    pub ended_at: Option<i64>,
    /// It rang nobody when it began: whoever wants to comes in.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub waits: bool,
    /// When somebody in it last rang you, by the server's clock.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rang_at: Option<i64>,
}

/// A call that people are in, and that can be joined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InACall {
    pub call_id: String,
    /// Whoever was there first at the front, but you before them, if one of
    /// your devices is in it. Empty when that isn't known (yet).
    pub people: Vec<Person>,
    /// When it began (ms), by the server's clock.
    pub since: i64,
    /// That it began is one of the chat's unread messages. A list that says
    /// who's in it doesn't have to count that one.
    pub unread: bool,
}

impl InACall {
    /// Like "mira and jonas are in a call".
    pub fn summary(&self) -> Option<String> {
        let names: Vec<&str> = self.people.iter().map(|person| person.username.as_str()).collect();
        Some(match names[..] {
            [] => return None,
            ["You"] => "You're in a call".into(),
            // "jonas's" reads like something of theirs.
            [one] if one.ends_with('s') => format!("{one} is in a call"),
            [one] => format!("{one}'s in a call"),
            [one, two] => format!("{one} and {two} are in a call"),
            [one, two, three] => format!("{one}, {two} and {three} are in a call"),
            [one, two, ..] => format!("{one}, {two} and {} others are in a call", names.len() - 2),
        })
    }
}

/// What a list says about a call, like "Missed call" or "Call · 12:30".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallSummary {
    pub text: String,
    /// It rang here, and nobody answered.
    pub missed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageStatus {
    Sending,
    Sent,
    Failed,
    Received,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub id: String,
    pub conversation_id: String,
    pub sender_user_id: String,
    pub sender_username: String,
    pub outgoing: bool,
    /// The sender's clock.
    pub sent_at: i64,
    /// When this device got it (or sent it).
    pub received_at: i64,
    pub body: MessageBody,
    pub status: MessageStatus,
    pub edited: bool,
    /// One entry per emoji, in the order they were first used.
    pub reactions: Vec<Reaction>,
    /// For your own messages: how many others have read this far.
    pub seen_by: u32,
    /// And who they are.
    pub readers: Vec<Reader>,
    /// What this message replies to.
    pub reply: Option<Quote>,
    /// How many percent of its file have been uploaded, while that goes on.
    pub uploaded: Option<u8>,
}

/// A file to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewFile {
    pub name: String,
    pub mime: String,
    pub content: Content,
}

/// What's in a file to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    Bytes(Vec<u8>),
    /// In a copy made for this, as several videos may not fit into memory
    /// together. It's deleted once it's been read.
    Copy(std::path::PathBuf),
}

/// A message that was searched for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub message: Message,
    /// The part of it with the words, on one line.
    pub snippet: Vec<Piece>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub text: String,
    /// One of the words that were searched for.
    pub hit: bool,
}

/// What to list of a conversation (see `Client::shared`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharedKind {
    /// Photos and videos.
    Media,
    /// Everything else, but voice messages.
    Files,
}

/// A link in a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedLink {
    pub message: Message,
    pub url: String,
    /// The page's, if the message has a preview of it.
    pub title: Option<String>,
}

/// Someone who has read this far, to show their picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reader {
    pub user_id: String,
    pub username: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reaction {
    /// Its name between colons, if somebody made it.
    pub emoji: String,
    pub custom: Option<CustomEmoji>,
    pub count: u32,
    /// Who, the first one first; "You" for you.
    pub names: Vec<String>,
    /// One of them is yours.
    pub mine: bool,
}

/// What to put in a notification. It follows the settings, so all of it may
/// be shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Announcement {
    pub conversation_id: String,
    /// The same for the same thing, to find its notification again.
    pub id: String,
    pub kind: AnnouncementKind,
    /// The message it leads to.
    pub message_id: String,
    /// Empty when the settings say not to show who it is.
    pub sender_user_id: String,
    /// "Tether" then.
    pub sender_username: String,
    /// The group's name, or like `sender_username`.
    pub title: String,
    pub group: bool,
    /// Several lines, if the message has them.
    pub text: String,
    /// A photo to show with it.
    pub picture: Option<Attachment>,
    /// Whether an answer can be sent right from the notification.
    pub can_reply: bool,
    /// It's meant for you: a reply to you, or your name is in it.
    pub mention: bool,
    /// When it came, by the server's clock.
    pub at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnouncementKind {
    Message,
    /// Someone new wants to write to you.
    Request,
    /// To one of your messages.
    Reaction,
    /// A call that was over before this device heard of it.
    MissedCall {
        video: bool,
    },
    /// Somebody started a call in a group, for whoever wants to join. The text
    /// says who did, so it goes without their name before it.
    CallStarted {
        video: bool,
    },
    /// What you wrote waited for a connection, but wasn't sent after all.
    /// From nobody: `title` says who it was for.
    NotSent,
}

/// How much a notification gives away.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationContent {
    #[default]
    Everything,
    /// Who it's from, but not what.
    Sender,
    /// Only that there's something.
    Nothing,
}

/// What this device notifies about, and how.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotificationSettings {
    pub content: NotificationContent,
    /// Tell when someone reacts to a message of yours.
    pub reactions: bool,
    /// Tell about replies to you and messages with your name even from
    /// muted groups.
    pub mentions: bool,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self { content: NotificationContent::Everything, reactions: true, mentions: true }
    }
}

/// The message a reply answers, shortened for showing above it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quote {
    pub message_id: String,
    /// "You" for your own; empty when the message isn't on this device.
    pub sender_username: String,
    pub preview: String,
    /// The picture it is, if it's one.
    pub picture: Option<Attachment>,
}

impl CallRecord {
    /// `outgoing`: you started it.
    pub fn summary(&self, video: bool, ended: bool, outgoing: bool) -> CallSummary {
        let (upper, lower) = if video { ("Video call", "video call") } else { ("Call", "call") };
        let mut missed = false;
        let text = match (self.answered_at, self.ended_at) {
            _ if !ended => upper.into(),
            (Some(answered), Some(over)) if outgoing || self.joined => {
                format!("{upper} · {}", format_duration(over.saturating_sub(answered).max(0) as u64))
            }
            _ if self.joined => format!("{upper} ended"),
            _ if self.declined && outgoing => format!("{upper} declined"),
            _ if self.declined => format!("Declined {lower}"),
            // Nobody has missed what they could have joined.
            (Some(answered), Some(over)) if self.waits && self.rang_at.is_none() => {
                format!("{upper} · {}", format_duration(over.saturating_sub(answered).max(0) as u64))
            }
            (None, Some(_)) if self.waits && self.rang_at.is_none() => format!("{upper}, nobody joined"),
            (None, Some(_)) if outgoing => format!("{upper}, no answer"),
            (_, Some(_)) if !outgoing => {
                missed = true;
                format!("Missed {lower}")
            }
            _ => format!("{upper} ended"),
        };
        CallSummary { text, missed }
    }
}

impl Message {
    /// A one-line preview for lists.
    pub fn preview(&self) -> String {
        self.body.preview_for(self.outgoing)
    }
}

impl MessageBody {
    /// The message it answers.
    pub fn reply_to(&self) -> Option<&str> {
        match self {
            Self::Text { reply_to, .. } | Self::Attachment(Attachment { reply_to, .. }) => reply_to.as_deref(),
            _ => None,
        }
    }

    /// Those in its text, or in its caption, that somebody made.
    pub fn emojis(&self) -> &[CustomEmoji] {
        match self {
            Self::Text { emojis, .. } | Self::Attachment(Attachment { emojis, .. }) => emojis,
            _ => &[],
        }
    }

    /// Like `preview`, for the one who sent it (`outgoing`) or the others:
    /// they see a call differently.
    pub fn preview_for(&self, outgoing: bool) -> String {
        match self {
            Self::Call { video, ended, record, .. } => {
                let icon = if *video { "📹" } else { "📞" };
                format!("{icon} {}", record.summary(*video, *ended, outgoing).text)
            }
            _ => self.preview(),
        }
    }

    /// A one-line preview for conversation lists and notifications.
    pub fn preview(&self) -> String {
        match self {
            Self::Text { text, .. } => first_line(text),
            Self::Attachment(attachment) => {
                attachment.summary(attachment.caption.as_deref().map(first_line).as_deref())
            }
            Self::Call { video: true, .. } => "📹 Video call".into(),
            Self::Call { video: false, .. } => "📞 Call".into(),
            Self::Notice { text } => text.clone(),
            Self::Deleted => "Message deleted".into(),
        }
    }
}

/// A one-line preview of files that were sent together.
pub(crate) fn preview_of_all(files: &[&Attachment]) -> String {
    let caption = files.iter().find_map(|file| file.caption.as_deref()).map(first_line);
    Attachment::summary_of_all(files, files.len(), caption.as_deref())
}

fn first_line(text: &str) -> String {
    crate::markup::plain(text).lines().next().unwrap_or_default().chars().take(120).collect()
}

/// Like "0:07", "12:30" or "1:02:30".
pub fn format_duration(milliseconds: u64) -> String {
    let seconds = (milliseconds + 500) / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

/// Everything needed to join a call's LiveKit room with end-to-end encryption.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallJoin {
    pub conversation_id: String,
    pub call_id: String,
    pub url: String,
    pub token: String,
    pub room: String,
    /// This device's participant identity in the room.
    pub identity: String,
    /// The shared frame-encryption key for the current MLS epoch.
    pub key: Vec<u8>,
    /// Which key slot it goes in (the epoch mod 16).
    pub key_index: u8,
    /// This device started the call just now, rather than joining one.
    pub started: bool,
}

/// Things that happened, for the apps to update their screens.
// Messages are most of the traffic; boxing them would buy nothing.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    ConversationsChanged,
    Message {
        message: Message,
        /// Another of your devices was in use when it came, so this one
        /// needn't notify you.
        silent: bool,
    },
    /// Something to notify about, unless it's on screen. Comes after the
    /// events of what it's about, once everything waiting is in.
    Announced {
        announcement: Announcement,
    },
    /// What an announcement said was changed: update it if it still shows,
    /// without a sound.
    AnnouncementChanged {
        announcement: Announcement,
    },
    /// What it was about is gone: take the notification away.
    AnnouncementGone {
        conversation_id: String,
        /// `Announcement::id`.
        id: String,
    },
    MessageChanged {
        conversation_id: String,
        message_id: String,
    },
    /// Someone started a call here; ring.
    Ring {
        conversation_id: String,
        call_id: String,
        from_user_id: String,
        video: bool,
    },
    /// You answered or declined on another device; stop ringing.
    CallHandled {
        call_id: String,
    },
    CallEnded {
        conversation_id: String,
        call_id: String,
        /// The other side of a DM declined, rather than the call finishing.
        declined: bool,
    },
    /// Somebody in a group's call rings others who aren't in it.
    Rung {
        conversation_id: String,
        call_id: String,
        user_ids: Vec<String>,
    },
    /// Somebody who was rung for a group's call doesn't come.
    TurnedDown {
        conversation_id: String,
        call_id: String,
        user_id: String,
    },
    /// The conversation's keys changed; calls in it must switch keys.
    EpochChanged {
        conversation_id: String,
        epoch: u64,
    },
    /// Who's typing here changed; ask `Client::typing`.
    Typing {
        conversation_id: String,
    },
    /// Someone read further here, so your messages' "seen" changed.
    Seen {
        conversation_id: String,
    },
    /// This device was removed from the account: `Client::signed_out`.
    SignedOut,
    /// Someone's profile picture, or a group's picture, changed (or arrived);
    /// ask `Client::picture` with this id (a user id or a conversation id).
    PictureChanged {
        id: String,
    },
    /// What an emoji looks like that somebody made is here now, or it turned
    /// out that it can't be had: ask `Client::emoji_picture`.
    EmojiChanged {
        id: String,
    },
    /// This account's own emoji changed: ask `Client::own_emojis`.
    OwnEmojisChanged,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_in_a_call() {
        let summary = |names: &[&str]| {
            let person = |name: &&str| Person {
                user_id: name.to_string(),
                username: name.to_string(),
                verified: false,
                key_changed: false,
                contact: true,
                blocked: false,
            };
            let people = names.iter().map(person).collect();
            InACall { call_id: "call".into(), people, since: 0, unread: false }.summary()
        };
        assert_eq!(summary(&[]), None);
        for (names, words) in [
            (&["You"][..], "You're in a call"),
            (&["mira"], "mira's in a call"),
            (&["jonas"], "jonas is in a call"),
            (&["mira", "jonas"], "mira and jonas are in a call"),
            (&["You", "mira", "jonas"], "You, mira and jonas are in a call"),
            (&["You", "mira", "jonas", "kit"], "You, mira and 2 others are in a call"),
        ] {
            assert_eq!(summary(names).as_deref(), Some(words));
        }
    }
}
