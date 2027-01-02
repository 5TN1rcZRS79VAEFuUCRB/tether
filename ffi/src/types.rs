//! The core's types, in shapes UniFFI can carry to Kotlin and Swift.

use std::collections::HashMap;

use tether_core as core;

/// Errors reach Kotlin and Swift as their message, ready to show to people.
#[derive(Debug, thiserror::Error, uniffi::Error)]
#[uniffi(flat_error)]
pub enum TetherError {
    /// The server said no; `message` is meant for people.
    #[error("{message}")]
    Server { status: u16, code: String, message: String },
    #[error("Couldn't reach the server: {message}")]
    Network { message: String },
    #[error("Local storage failed: {message}")]
    Storage { message: String },
    #[error("Encryption failed: {message}")]
    Crypto { message: String },
    #[error("{message}")]
    Invalid { message: String },
    #[error("{message} wasn't found")]
    NotFound { message: String },
    /// A verified contact's key changed; they must be verified again.
    #[error("{username}'s safety number changed. Compare it again before sending.")]
    KeyChanged { username: String },
    /// Signing up on that server needs an invite code, or a better one.
    #[error("{message}")]
    InviteNeeded { message: String },
}

impl From<core::Error> for TetherError {
    fn from(error: core::Error) -> Self {
        match error {
            core::Error::Server { code, message, .. } if code == "invite_needed" => Self::InviteNeeded { message },
            core::Error::Server { status, code, message, .. } => Self::Server { status, code, message },
            core::Error::Network(message) => Self::Network { message },
            core::Error::Storage(message) | core::Error::StorageUnavailable(message) => Self::Storage { message },
            core::Error::Crypto(message) => Self::Crypto { message },
            core::Error::Invalid(message) => Self::Invalid { message },
            core::Error::NotFound(message) => Self::NotFound { message },
            core::Error::KeyChanged(username) => Self::KeyChanged { username },
            error @ (core::Error::ClockWrong(_) | core::Error::Behind | core::Error::Unreadable) => {
                Self::Invalid { message: error.to_string() }
            }
        }
    }
}

#[derive(uniffi::Record)]
pub struct Account {
    pub user_id: String,
    pub username: String,
    pub device_id: String,
    pub server_url: String,
}

impl From<core::Account> for Account {
    fn from(account: core::Account) -> Self {
        Self {
            user_id: account.user_id,
            username: account.username,
            device_id: account.device_id,
            server_url: account.server_url,
        }
    }
}

/// A Tether server that answered.
#[derive(uniffi::Record)]
pub struct FoundServer {
    pub url: String,
    /// What people call it: without the `https://`.
    pub name: String,
    /// Signing up there needs an invite code.
    pub invite_only: bool,
}

impl From<core::FoundServer> for FoundServer {
    fn from(server: core::FoundServer) -> Self {
        Self { url: server.url, name: server.name, invite_only: server.invite_only }
    }
}

/// What stands where there's no profile picture. Colours are 0xRRGGBB.
#[derive(uniffi::Record)]
pub struct Face {
    pub initials: String,
    /// The background goes from this at the top…
    pub top: u32,
    /// …to this at the bottom.
    pub bottom: u32,
    pub letters: u32,
}

impl From<core::Face> for Face {
    fn from(face: core::Face) -> Self {
        Self { initials: face.initials, top: face.top, bottom: face.bottom, letters: face.letters }
    }
}

/// A colour as eyes see it (OKLCH): how light, how strong, and of which kind, as
/// an angle.
#[derive(uniffi::Record)]
pub struct HueTone {
    pub light: f64,
    pub strong: f64,
    pub angle: f64,
}

impl From<core::Tone> for HueTone {
    fn from(tone: core::Tone) -> Self {
        let core::Tone { light, strong, angle } = tone;
        Self { light, strong, angle }
    }
}

impl From<HueTone> for core::Tone {
    fn from(tone: HueTone) -> Self {
        let HueTone { light, strong, angle } = tone;
        Self { light, strong, angle }
    }
}

/// What somebody's colours look like.
#[derive(uniffi::Record)]
pub struct HueColours {
    /// Lines and names go from the one to the other.
    pub first: HueTone,
    pub second: HueTone,
    /// Under the letters that stand for a picture it goes from the upper one to
    /// the lower one.
    pub upper: HueTone,
    pub lower: HueTone,
}

impl From<core::Colours> for HueColours {
    fn from(colours: core::Colours) -> Self {
        let core::Colours { first, second, upper, lower } = colours;
        Self { first: first.into(), second: second.into(), upper: upper.into(), lower: lower.into() }
    }
}

/// Who has which colour.
#[derive(uniffi::Record)]
pub struct GivenHues {
    /// By name.
    pub of: HashMap<String, u8>,
    /// Whose picture hasn't been looked at yet, by id: `look_at_picture`, and
    /// ask again.
    pub unseen: Vec<String>,
}

impl From<core::Hues> for GivenHues {
    fn from(hues: core::Hues) -> Self {
        Self { of: hues.of, unseen: hues.unseen }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ConversationKind {
    Dm,
    Group,
    /// Joined, but the details haven't arrived yet.
    Pending,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ConversationState {
    Active,
    /// A stranger started it; it waits to be accepted.
    Request,
    /// This device left or was removed.
    Left,
}

/// A newer release of the apps.
#[derive(uniffi::Record)]
pub struct Release {
    pub version: String,
    /// The release page, with what changed.
    pub page_url: String,
    /// The Android APK, when the release has one.
    pub android_url: Option<String>,
}

impl From<core::Release> for Release {
    fn from(release: core::Release) -> Self {
        Self { version: release.version, page_url: release.page_url, android_url: release.android_url }
    }
}

impl From<Release> for core::Release {
    fn from(release: Release) -> Self {
        Self {
            version: release.version,
            page_url: release.page_url,
            windows_url: None,
            android_url: release.android_url,
            linux_url: None,
        }
    }
}

/// What's written in a conversation but not sent.
#[derive(uniffi::Record)]
pub struct Draft {
    pub conversation_id: String,
    pub text: String,
    /// The message it answers.
    pub reply_to: Option<String>,
}

impl From<core::Draft> for Draft {
    fn from(draft: core::Draft) -> Self {
        Self { conversation_id: draft.conversation_id, text: draft.text, reply_to: draft.reply_to }
    }
}

impl From<Draft> for core::Draft {
    fn from(draft: Draft) -> Self {
        Self { conversation_id: draft.conversation_id, text: draft.text, reply_to: draft.reply_to }
    }
}

#[derive(uniffi::Record)]
pub struct Person {
    pub user_id: String,
    pub username: String,
    pub verified: bool,
    /// Their identity key changed since it was first seen.
    pub key_changed: bool,
    pub contact: bool,
    pub blocked: bool,
}

impl From<core::Person> for Person {
    fn from(person: core::Person) -> Self {
        Self {
            user_id: person.user_id,
            username: person.username,
            verified: person.verified,
            key_changed: person.key_changed,
            contact: person.contact,
            blocked: person.blocked,
        }
    }
}

/// One of the account's devices.
#[derive(uniffi::Record)]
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

impl From<core::Device> for Device {
    fn from(device: core::Device) -> Self {
        Self {
            id: device.id,
            name: device.name,
            platform: device.platform,
            current: device.current,
            added_at: device.added_at,
            last_used: device.last_used,
        }
    }
}

#[derive(uniffi::Record)]
pub struct Conversation {
    pub id: String,
    pub kind: ConversationKind,
    /// The group's name, or the other person's username.
    pub title: String,
    pub state: ConversationState,
    /// Everyone in it except you.
    pub members: Vec<Person>,
    pub unread: u32,
    /// Marked as unread by hand, on this device, though it's been read.
    pub marked_unread: bool,
    pub last_activity: i64,
    pub last_message: Option<String>,
    /// Who it's from, where a list should say: "You", or in a group a username.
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
    /// Something unread in this group is meant for you: an answer, or your @name.
    pub mentioned: bool,
    /// A call that's going on in it and can be joined.
    pub ongoing_call: Option<OngoingCall>,
}

/// A call that people are in.
#[derive(uniffi::Record)]
pub struct OngoingCall {
    pub call_id: String,
    /// In a group: whoever was there first at the front, but you before them,
    /// if one of your devices is in it. Empty when that isn't known.
    pub people: Vec<Person>,
    /// The same in words, like "mira and jonas are in a call".
    pub words: Option<String>,
    /// When it began (ms), by this device's clock.
    pub since: i64,
    /// That it began is one of the chat's unread messages. A list that says
    /// who's in it doesn't have to count that one.
    pub unread: bool,
}

impl From<core::InACall> for OngoingCall {
    fn from(call: core::InACall) -> Self {
        Self {
            words: call.summary(),
            call_id: call.call_id,
            people: call.people.into_iter().map(Into::into).collect(),
            since: call.since,
            unread: call.unread,
        }
    }
}

impl Conversation {
    pub fn new(conversation: core::Conversation, mentioned: bool, ongoing_call: Option<core::InACall>) -> Self {
        Self {
            id: conversation.id,
            kind: match conversation.kind {
                core::ConversationKind::Dm => ConversationKind::Dm,
                core::ConversationKind::Group => ConversationKind::Group,
                core::ConversationKind::Pending => ConversationKind::Pending,
            },
            title: conversation.title,
            state: match conversation.state {
                core::ConversationState::Active => ConversationState::Active,
                core::ConversationState::Request => ConversationState::Request,
                core::ConversationState::Left => ConversationState::Left,
            },
            members: conversation.members.into_iter().map(Into::into).collect(),
            unread: conversation.unread,
            marked_unread: conversation.marked_unread,
            last_activity: conversation.last_activity,
            last_message: conversation.last_message,
            last_sender: conversation.last_sender,
            last_unsent: conversation.last_unsent,
            warning: conversation.warning,
            pinned: conversation.pinned,
            muted: conversation.muted,
            muted_until: conversation.muted_until,
            mentioned,
            ongoing_call: ongoing_call.map(Into::into),
        }
    }
}

#[derive(Clone, uniffi::Record)]
pub struct Attachment {
    pub blob_id: String,
    pub key: Vec<u8>,
    pub sha256: Vec<u8>,
    /// Bytes before encryption.
    pub size: u64,
    pub mime: String,
    pub name: String,
    pub caption: Option<String>,
    /// A voice message, to play in the app.
    pub voice: bool,
    pub duration_ms: Option<u64>,
    /// How loud a voice message is, for `swings`.
    pub loudness: Vec<u8>,
    /// How big a picture or video is in pixels, when known.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// One of several sent together, to show together.
    pub album: Option<Album>,
    /// Those in its caption that somebody made.
    pub emojis: Vec<CustomEmoji>,
}

/// An emoji that somebody made. `:name:` in a text is it, and
/// `TetherClient::emoji_picture` has what it looks like.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CustomEmoji {
    pub id: String,
    pub name: String,
}

impl From<core::CustomEmoji> for CustomEmoji {
    fn from(emoji: core::CustomEmoji) -> Self {
        Self { id: emoji.id(), name: emoji.name }
    }
}

/// Good for its name and its id, not for its picture.
impl From<CustomEmoji> for core::CustomEmoji {
    fn from(emoji: CustomEmoji) -> Self {
        Self::called(emoji.name, &emoji.id)
    }
}

/// An emoji that takes the place of the last `letters` of what's written.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct InPlace {
    pub emoji: String,
    pub letters: u32,
}

/// A part of a text, counted as UTF-16 like Swift's and Kotlin's own.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TextPlace {
    pub start: u32,
    pub end: u32,
}

/// What there's to say about a name while somebody writes it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Naming {
    pub says: String,
    /// It can't be that. Otherwise it may only not be finished.
    pub bad: bool,
    /// It can be called that from now on.
    pub fine: bool,
}

impl From<core::Naming> for Naming {
    fn from(naming: core::Naming) -> Self {
        Self { says: naming.says, bad: naming.bad, fine: naming.fine }
    }
}

/// What an emoji looks like that somebody made.
#[derive(uniffi::Enum)]
pub enum EmojiPicture {
    /// A PNG, JPEG, GIF or WebP; the last two may move.
    Here { bytes: Vec<u8>, mime: String },
    /// `Event::EmojiChanged` says once it's here.
    Coming,
    /// It can't be had any more, or isn't fetched, as a stranger sent it. Its
    /// name has to do, until there's an `Event::EmojiChanged` after all.
    Gone,
}

impl From<core::EmojiPicture> for EmojiPicture {
    fn from(picture: core::EmojiPicture) -> Self {
        match picture {
            core::EmojiPicture::Here { bytes, mime } => Self::Here { bytes, mime: mime.to_owned() },
            core::EmojiPicture::Coming => Self::Coming,
            core::EmojiPicture::Gone => Self::Gone,
        }
    }
}

/// All the pictures of an emoji that moves in a single large one: an app shows
/// them one after the other, and begins again after the last.
#[derive(uniffi::Record)]
pub struct EmojiSheet {
    /// How large each is.
    pub width: u32,
    pub height: u32,
    /// As many as that stand beside each other, the next ones under them. After
    /// each there's a clear pixel, to the right and below.
    pub across: u32,
    /// Four bytes for each pixel: red, green and blue, and how much of it is
    /// there, which they're multiplied with already.
    pub pixels: Vec<u8>,
    /// How many thousandths of a second each stays.
    pub stays: Vec<u32>,
}

impl From<core::EmojiSheet> for EmojiSheet {
    fn from(sheet: core::EmojiSheet) -> Self {
        let core::EmojiSheet { width, height, across, pixels, stays } = sheet;
        Self { width, height, across, pixels, stays }
    }
}

/// An emoji to choose, for what's being written.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct OfferedEmoji {
    /// What to put there: the emoji, or its name between colons if it's one of
    /// this account's own.
    pub text: String,
    /// The name of it that fits.
    pub name: String,
    pub custom: Option<CustomEmoji>,
    /// The version of Unicode's emoji it came with: a system from before that
    /// can't show it.
    pub since: f32,
}

impl From<core::Offered> for OfferedEmoji {
    fn from(offered: core::Offered) -> Self {
        Self { text: offered.text, name: offered.name, custom: offered.custom.map(Into::into), since: offered.since }
    }
}

/// Where an attachment belongs among those sent together.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct Album {
    /// The same for every item.
    pub id: String,
    /// This one's place, from 0.
    pub index: u32,
    /// How many there are.
    pub count: u32,
}

impl From<core::Album> for Album {
    fn from(album: core::Album) -> Self {
        Self { id: album.id, index: album.index, count: album.count }
    }
}

impl From<Album> for core::Album {
    fn from(album: Album) -> Self {
        Self { id: album.id, index: album.index, count: album.count }
    }
}

impl From<core::Attachment> for Attachment {
    fn from(attachment: core::Attachment) -> Self {
        Self {
            blob_id: attachment.blob_id,
            key: attachment.key,
            sha256: attachment.sha256,
            size: attachment.size,
            mime: attachment.mime,
            name: attachment.name,
            caption: attachment.caption,
            voice: attachment.voice,
            duration_ms: attachment.duration_ms,
            loudness: attachment.loudness,
            width: attachment.width,
            height: attachment.height,
            album: attachment.album.map(Into::into),
            emojis: attachment.emojis.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<Attachment> for core::Attachment {
    fn from(attachment: Attachment) -> Self {
        Self {
            blob_id: attachment.blob_id,
            key: attachment.key,
            sha256: attachment.sha256,
            size: attachment.size,
            mime: attachment.mime,
            name: attachment.name,
            caption: attachment.caption,
            voice: attachment.voice,
            duration_ms: attachment.duration_ms,
            loudness: attachment.loudness,
            width: attachment.width,
            height: attachment.height,
            album: attachment.album.map(Into::into),
            // The message says it, in `reply`.
            reply_to: None,
            // They belong to its caption, not to the file.
            emojis: Vec::new(),
        }
    }
}

#[derive(uniffi::Enum)]
pub enum MessageBody {
    Text {
        text: String,
        reply_to: Option<String>,
        /// Those in it that somebody made.
        emojis: Vec<CustomEmoji>,
    },
    Attachment {
        attachment: Attachment,
    },
    Call {
        call_id: String,
        video: bool,
        /// Everyone has left, so there's nothing to join.
        ended: bool,
        /// What to say about it, like "Missed call" or "Call · 12:30".
        text: String,
        /// It rang here, and nobody answered.
        missed: bool,
    },
    /// Something happened in the conversation, such as someone joining.
    Notice {
        text: String,
    },
    Deleted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MessageStatus {
    Sending,
    Sent,
    Failed,
    Received,
}

#[derive(uniffi::Record)]
pub struct Message {
    pub id: String,
    pub conversation_id: String,
    pub sender_user_id: String,
    pub sender_username: String,
    pub outgoing: bool,
    /// The sender's clock, in milliseconds.
    pub sent_at: i64,
    /// When this device got it (or sent it).
    pub received_at: i64,
    pub body: MessageBody,
    /// One line for lists and notifications.
    pub preview: String,
    pub status: MessageStatus,
    pub edited: bool,
    pub reactions: Vec<Reaction>,
    /// For your own messages: how many others have read this far.
    pub seen_by: u32,
    /// And who they are, to show their pictures.
    pub readers: Vec<Reader>,
    /// What this message replies to.
    pub reply: Option<Quote>,
    /// What a link in it leads to.
    pub link: Option<LinkPreview>,
    /// How many percent of its file have been uploaded, while that goes on.
    pub uploaded: Option<u8>,
}

/// A file to send.
#[derive(uniffi::Record)]
pub struct NewFile {
    pub name: String,
    pub mime: String,
    pub content: FileContent,
}

/// What's in a file to send.
#[derive(uniffi::Enum)]
pub enum FileContent {
    Bytes {
        bytes: Vec<u8>,
    },
    /// In a copy made for this, as several videos may not fit into the
    /// app's memory together. It's deleted once it's been read.
    Copy {
        path: String,
    },
}

impl From<NewFile> for core::NewFile {
    fn from(NewFile { name, mime, content }: NewFile) -> Self {
        let content = match content {
            FileContent::Bytes { bytes } => core::Content::Bytes(bytes),
            FileContent::Copy { path } => core::Content::Copy(path.into()),
        };
        Self { name, mime, content }
    }
}

/// A file from a conversation, held by the core: Android gives an app far
/// less memory than a long video takes.
#[derive(uniffi::Object)]
pub struct OpenFile(pub(crate) Vec<u8>);

#[uniffi::export]
impl OpenFile {
    pub fn size(&self) -> u64 {
        self.0.len() as u64
    }

    /// Up to `most` bytes from `at` on; none at the end.
    pub fn read(&self, at: u64, most: u32) -> Vec<u8> {
        let rest = usize::try_from(at).ok().and_then(|at| self.0.get(at..)).unwrap_or_default();
        rest[..rest.len().min(most as usize)].to_vec()
    }
}

/// What a link leads to, as the sender's device found it.
#[derive(uniffi::Record)]
pub struct LinkPreview {
    pub url: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub site: Option<String>,
    /// A picture or a short video.
    pub media: Option<Attachment>,
}

/// A stretch of a message's text with one style.
#[derive(Debug, PartialEq, uniffi::Record)]
pub struct TextSpan {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    /// The address, when it's a link.
    pub link: Option<String>,
    /// An `@username` of someone in the conversation.
    pub mention: bool,
    /// Which one it is, when it's the name of an emoji that somebody made.
    pub emoji: Option<String>,
}

impl From<core::markup::Span> for TextSpan {
    fn from(span: core::markup::Span) -> Self {
        let core::markup::Span { text, bold, italic, strike, code, link, mention, emoji } = span;
        Self { text, bold, italic, strike, code, link, mention, emoji }
    }
}

/// A part of a message's text: lines, a code block, a quote or a list item.
#[derive(Debug, PartialEq, uniffi::Enum)]
pub enum TextBlock {
    Paragraph {
        spans: Vec<TextSpan>,
    },
    Code {
        text: String,
    },
    Quote {
        spans: Vec<TextSpan>,
    },
    /// `marker` is "•" or the number typed, like "3.".
    Item {
        marker: String,
        indent: u8,
        spans: Vec<TextSpan>,
    },
}

/// A message's text, formatted (the part of Markdown that suits chat; see
/// the core's `markup`), with the `@username`s of `people` and the `emojis` in
/// it that somebody made marked. Copying a message should still copy its text.
#[uniffi::export]
pub fn format_text(text: String, people: Vec<String>, emojis: Vec<CustomEmoji>) -> Vec<TextBlock> {
    let spans = |spans: Vec<core::markup::Span>| spans.into_iter().map(Into::into).collect();
    let emojis: Vec<_> = emojis.into_iter().map(Into::into).collect();
    core::markup::format_for(&text, &people, &emojis)
        .into_iter()
        .map(|block| match block {
            core::markup::Block::Paragraph(parts) => TextBlock::Paragraph { spans: spans(parts) },
            core::markup::Block::Code(text) => TextBlock::Code { text },
            core::markup::Block::Quote(parts) => TextBlock::Quote { spans: spans(parts) },
            core::markup::Block::Item { marker, indent, spans: parts } => {
                TextBlock::Item { marker, indent, spans: spans(parts) }
            }
        })
        .collect()
}

/// Someone who has read this far.
#[derive(uniffi::Record)]
pub struct Reader {
    pub user_id: String,
    pub username: String,
}

#[derive(uniffi::Record)]
pub struct Reaction {
    /// The emoji, or its name between colons if somebody made it.
    pub emoji: String,
    /// Which one it is then. To react with the same: its `id`.
    pub custom: Option<CustomEmoji>,
    pub count: u32,
    /// Who, the first one first; "You" for you.
    pub names: Vec<String>,
    /// One of them is yours.
    pub mine: bool,
}

/// The message a reply answers.
#[derive(uniffi::Record)]
pub struct Quote {
    pub message_id: String,
    /// "You" for your own; empty when the message isn't on this device.
    pub sender_username: String,
    pub preview: String,
    /// The picture it is, if it's one.
    pub picture: Option<Attachment>,
}

impl From<core::Message> for Message {
    fn from(message: core::Message) -> Self {
        let preview = message.preview();
        let link = match &message.body {
            core::MessageBody::Text { link: Some(link), .. } => Some(LinkPreview {
                url: link.url.clone(),
                title: link.title.clone(),
                description: link.description.clone(),
                site: link.site.clone(),
                media: link.media.clone().map(Into::into),
            }),
            _ => None,
        };
        Self {
            id: message.id,
            conversation_id: message.conversation_id,
            sender_user_id: message.sender_user_id,
            sender_username: message.sender_username,
            outgoing: message.outgoing,
            sent_at: message.sent_at,
            received_at: message.received_at,
            body: match message.body {
                core::MessageBody::Text { text, reply_to, emojis, .. } => {
                    MessageBody::Text { text, reply_to, emojis: emojis.into_iter().map(Into::into).collect() }
                }
                core::MessageBody::Attachment(attachment) => MessageBody::Attachment { attachment: attachment.into() },
                core::MessageBody::Call { call_id, video, ended, record } => {
                    let summary = record.summary(video, ended, message.outgoing);
                    MessageBody::Call { call_id, video, ended, text: summary.text, missed: summary.missed }
                }
                core::MessageBody::Notice { text } => MessageBody::Notice { text },
                core::MessageBody::Deleted => MessageBody::Deleted,
            },
            preview,
            status: match message.status {
                core::MessageStatus::Sending => MessageStatus::Sending,
                core::MessageStatus::Sent => MessageStatus::Sent,
                core::MessageStatus::Failed => MessageStatus::Failed,
                core::MessageStatus::Received => MessageStatus::Received,
            },
            edited: message.edited,
            reactions: message
                .reactions
                .into_iter()
                .map(|reaction| Reaction {
                    emoji: reaction.emoji,
                    custom: reaction.custom.map(Into::into),
                    count: reaction.count,
                    names: reaction.names,
                    mine: reaction.mine,
                })
                .collect(),
            seen_by: message.seen_by,
            uploaded: message.uploaded,
            readers: message
                .readers
                .into_iter()
                .map(|reader| Reader { user_id: reader.user_id, username: reader.username })
                .collect(),
            reply: message.reply.map(|quote| Quote {
                message_id: quote.message_id,
                sender_username: quote.sender_username,
                preview: quote.preview,
                picture: quote.picture.map(Into::into),
            }),
            link,
        }
    }
}

/// Everything needed to join a call's LiveKit room with end-to-end encryption.
#[derive(uniffi::Record)]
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

impl From<core::CallJoin> for CallJoin {
    fn from(join: core::CallJoin) -> Self {
        Self {
            conversation_id: join.conversation_id,
            call_id: join.call_id,
            url: join.url,
            token: join.token,
            room: join.room,
            identity: join.identity,
            key: join.key,
            key_index: join.key_index,
            started: join.started,
        }
    }
}

#[derive(uniffi::Record)]
pub struct CallKey {
    pub key: Vec<u8>,
    pub key_index: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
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
    NotSent,
}

/// What to put in a notification. It follows the settings, so all of it may
/// be shown.
#[derive(uniffi::Record)]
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

impl From<core::Announcement> for Announcement {
    fn from(announcement: core::Announcement) -> Self {
        Self {
            conversation_id: announcement.conversation_id,
            id: announcement.id,
            kind: match announcement.kind {
                core::AnnouncementKind::Message => AnnouncementKind::Message,
                core::AnnouncementKind::Request => AnnouncementKind::Request,
                core::AnnouncementKind::Reaction => AnnouncementKind::Reaction,
                core::AnnouncementKind::MissedCall { video } => AnnouncementKind::MissedCall { video },
                core::AnnouncementKind::CallStarted { video } => AnnouncementKind::CallStarted { video },
                core::AnnouncementKind::NotSent => AnnouncementKind::NotSent,
            },
            message_id: announcement.message_id,
            sender_user_id: announcement.sender_user_id,
            sender_username: announcement.sender_username,
            title: announcement.title,
            group: announcement.group,
            text: announcement.text,
            picture: announcement.picture.map(Into::into),
            can_reply: announcement.can_reply,
            mention: announcement.mention,
            at: announcement.at,
        }
    }
}

/// What to do to the notifications after catching up; see
/// `sync_for_notifications`.
#[derive(uniffi::Record)]
pub struct News {
    /// To notify about, oldest first.
    pub announced: Vec<Announcement>,
    /// To update where they still show, without a sound.
    pub changed: Vec<Announcement>,
    /// To take away.
    pub gone: Vec<GoneAnnouncement>,
}

#[derive(uniffi::Record)]
pub struct GoneAnnouncement {
    pub conversation_id: String,
    /// `Announcement.id`.
    pub id: String,
}

/// How much a notification gives away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum NotificationContent {
    Everything,
    /// Who it's from, but not what.
    Sender,
    /// Only that there's something.
    Nothing,
}

/// What this device notifies about, and how.
#[derive(Clone, Copy, uniffi::Record)]
pub struct NotificationSettings {
    pub content: NotificationContent,
    /// Tell when someone reacts to a message of yours.
    pub reactions: bool,
    /// Tell about replies to you and messages with your name even from
    /// muted groups.
    pub mentions: bool,
}

impl From<core::NotificationSettings> for NotificationSettings {
    fn from(settings: core::NotificationSettings) -> Self {
        Self {
            content: match settings.content {
                core::NotificationContent::Everything => NotificationContent::Everything,
                core::NotificationContent::Sender => NotificationContent::Sender,
                core::NotificationContent::Nothing => NotificationContent::Nothing,
            },
            reactions: settings.reactions,
            mentions: settings.mentions,
        }
    }
}

impl From<NotificationSettings> for core::NotificationSettings {
    fn from(settings: NotificationSettings) -> Self {
        Self {
            content: match settings.content {
                NotificationContent::Everything => core::NotificationContent::Everything,
                NotificationContent::Sender => core::NotificationContent::Sender,
                NotificationContent::Nothing => core::NotificationContent::Nothing,
            },
            reactions: settings.reactions,
            mentions: settings.mentions,
        }
    }
}

// Events are short-lived, and UniFFI can't carry a Box across.
#[allow(clippy::large_enum_variant)]
#[derive(uniffi::Enum)]
pub enum Event {
    ConversationsChanged,
    Message {
        message: Message,
        /// Another of your devices was in use when it came, so this one
        /// needn't notify you.
        silent: bool,
    },
    /// Something to notify about, unless it's on screen. Comes after the
    /// events of what it's about.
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
        /// `Announcement.id`.
        id: String,
    },
    MessageChanged {
        conversation_id: String,
        message_id: String,
    },
    /// Someone started a call here, or wants you in a group's; ring.
    Ring {
        conversation_id: String,
        call_id: String,
        from_user_id: String,
        video: bool,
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
    /// Who's typing here changed; ask `typing`.
    Typing {
        conversation_id: String,
    },
    /// Someone read further here.
    Seen {
        conversation_id: String,
    },
    /// Someone's profile picture, or a group's picture, changed or arrived;
    /// ask `picture` with this id (a user id or a conversation id).
    PictureChanged {
        id: String,
    },
    /// What an emoji looks like that somebody made is here now, or can't be
    /// had: ask `emoji_picture` with this id.
    EmojiChanged {
        id: String,
    },
    /// This account's own emoji changed: ask `own_emojis`.
    OwnEmojisChanged,
    /// This device isn't part of the account any more: `signed_out`.
    SignedOut,
}

impl From<core::Event> for Event {
    fn from(event: core::Event) -> Self {
        match event {
            core::Event::ConversationsChanged => Self::ConversationsChanged,
            core::Event::SignedOut => Self::SignedOut,
            core::Event::Message { message, silent } => Self::Message { message: message.into(), silent },
            core::Event::Announced { announcement } => Self::Announced { announcement: announcement.into() },
            core::Event::AnnouncementChanged { announcement } => {
                Self::AnnouncementChanged { announcement: announcement.into() }
            }
            core::Event::AnnouncementGone { conversation_id, id } => Self::AnnouncementGone { conversation_id, id },
            core::Event::CallHandled { call_id } => Self::CallHandled { call_id },
            core::Event::MessageChanged { conversation_id, message_id } => {
                Self::MessageChanged { conversation_id, message_id }
            }
            core::Event::Ring { conversation_id, call_id, from_user_id, video } => {
                Self::Ring { conversation_id, call_id, from_user_id, video }
            }
            core::Event::Rung { conversation_id, call_id, user_ids } => {
                Self::Rung { conversation_id, call_id, user_ids }
            }
            core::Event::TurnedDown { conversation_id, call_id, user_id } => {
                Self::TurnedDown { conversation_id, call_id, user_id }
            }
            core::Event::CallEnded { conversation_id, call_id, declined } => {
                Self::CallEnded { conversation_id, call_id, declined }
            }
            core::Event::EpochChanged { conversation_id, epoch } => Self::EpochChanged { conversation_id, epoch },
            core::Event::Typing { conversation_id } => Self::Typing { conversation_id },
            core::Event::Seen { conversation_id } => Self::Seen { conversation_id },
            core::Event::PictureChanged { id } => Self::PictureChanged { id },
            core::Event::EmojiChanged { id } => Self::EmojiChanged { id },
            core::Event::OwnEmojisChanged => Self::OwnEmojisChanged,
        }
    }
}

/// A message that was searched for.
#[derive(uniffi::Record)]
pub struct Hit {
    pub message: Message,
    /// The part of it with the words, on one line.
    pub snippet: Vec<Piece>,
}

#[derive(uniffi::Record)]
pub struct Piece {
    pub text: String,
    /// One of the words that were searched for.
    pub hit: bool,
}

impl From<core::Hit> for Hit {
    fn from(hit: core::Hit) -> Self {
        Self {
            message: hit.message.into(),
            snippet: hit.snippet.into_iter().map(|piece| Piece { text: piece.text, hit: piece.hit }).collect(),
        }
    }
}

/// What to list of a conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SharedKind {
    /// Photos and videos.
    Media,
    /// Everything else, but voice messages.
    Files,
}

impl From<SharedKind> for core::SharedKind {
    fn from(kind: SharedKind) -> Self {
        match kind {
            SharedKind::Media => Self::Media,
            SharedKind::Files => Self::Files,
        }
    }
}

/// A link in a message.
#[derive(uniffi::Record)]
pub struct SharedLink {
    pub message: Message,
    pub url: String,
    /// The page's, if the message has a preview of it.
    pub title: Option<String>,
}

impl From<core::SharedLink> for SharedLink {
    fn from(link: core::SharedLink) -> Self {
        Self { message: link.message.into(), url: link.url, title: link.title }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_text() {
        let span = |text: &str, link: Option<&str>| TextSpan {
            text: text.into(),
            bold: false,
            italic: false,
            strike: false,
            code: false,
            link: link.map(Into::into),
            mention: false,
            emoji: None,
        };
        assert_eq!(
            format_text("see https://a.example, ok".into(), vec!["bob".into()], Vec::new()),
            [TextBlock::Paragraph {
                spans: vec![
                    span("see ", None),
                    span("https://a.example", Some("https://a.example")),
                    span(", ok", None)
                ]
            }]
        );
        assert_eq!(format_text("```\nx\n```".into(), Vec::new(), Vec::new()), [TextBlock::Code { text: "x".into() }]);
        let toast = CustomEmoji { id: "0a".repeat(32), name: "toast".into() };
        assert_eq!(
            format_text("a :toast:".into(), Vec::new(), vec![toast.clone()]),
            [TextBlock::Paragraph {
                spans: vec![span("a ", None), TextSpan { emoji: Some(toast.id), ..span(":toast:", None) }]
            }]
        );
    }
}
