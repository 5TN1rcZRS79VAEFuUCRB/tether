//! What the apps show: conversations, messages and people.

use serde::{Deserialize, Serialize};

use crate::payload::Attachment;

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversation {
    /// Hex MLS group id.
    pub id: String,
    pub kind: ConversationKind,
    /// The group's name, or the other person's username for a DM.
    pub title: String,
    pub state: ConversationState,
    /// Everyone in it except you.
    pub members: Vec<Person>,
    pub unread: u32,
    pub last_activity: i64,
    pub last_message: Option<String>,
    /// Who the last message is from, where a list should say: "You", or in
    /// a group the person's username.
    pub last_sender: Option<String>,
    /// Shown above the conversation when something looks wrong.
    pub warning: Option<String>,
    /// Kept at the top of the list, on this device.
    pub pinned: bool,
    /// Its messages don't notify, on this device. Calls still ring.
    pub muted: bool,
    /// When they do again (ms), if muted for a while only.
    pub muted_until: Option<i64>,
}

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
    },
    Attachment(Attachment),
    Call {
        call_id: String,
        video: bool,
        /// Everyone has left, so there's nothing to join.
        #[serde(default)]
        ended: bool,
    },
    /// Something happened in the conversation, such as someone joining.
    Notice {
        text: String,
    },
    Deleted,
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
}

/// Someone who has read this far, to show their picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reader {
    pub user_id: String,
    pub username: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reaction {
    pub emoji: String,
    pub count: u32,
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
}

impl MessageBody {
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

fn first_line(text: &str) -> String {
    crate::markup::plain(text).lines().next().unwrap_or_default().chars().take(120).collect()
}

/// Like "0:07" or "12:30".
pub fn format_duration(milliseconds: u64) -> String {
    let seconds = (milliseconds + 500) / 1000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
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
    /// Someone's profile picture, or a group's picture, changed (or arrived);
    /// ask `Client::picture` with this id (a user id or a conversation id).
    PictureChanged {
        id: String,
    },
}
