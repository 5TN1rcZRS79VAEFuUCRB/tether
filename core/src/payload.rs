//! What travels inside encrypted MLS application messages.
//!
//! CBOR, so old apps can skip kinds of messages they don't know yet.

use serde::{Deserialize, Serialize};

use crate::{
    error::{Error, Result},
    groups::MAX_TEXT_SIZE,
};

pub const VERSION: u8 = 1;

/// How many letters a group's name can have, and what a page says about
/// itself: its title, what it's about, and what the site is called.
pub(crate) const LONGEST_NAME: usize = 80;
pub(crate) const LONGEST_TITLE: usize = 200;
pub(crate) const LONGEST_ABOUT: usize = 300;
pub(crate) const LONGEST_SITE: usize = 60;
/// A file's name is no longer than this anywhere, in bytes.
const LONGEST_FILE_NAME: usize = 1024;
/// How a recording sounds is told in fewer steps than this.
const MOST_LOUDNESS: usize = 256;
/// An id is 32 letters.
const LONGEST_ID: usize = 64;
/// Nothing that an app sends is nearly this large, in bytes: files go another
/// way.
const LARGEST: usize = 4 * MAX_TEXT_SIZE;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    pub v: u8,
    /// Random id, chosen by the sender. Edits, reactions and replies point at it.
    pub id: String,
    /// The sender's clock, milliseconds since the Unix epoch.
    pub sent_at: i64,
    pub body: Body,
    /// The sender's profile, carried on what they send so everyone in the
    /// conversation, and anyone who joins it later, learns it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<Profile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    /// When they last changed it: a newer profile replaces an older one.
    pub changed_at: i64,
    /// `None`: they have no picture (or removed it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<Picture>,
}

/// A profile picture, or an emoji's: encrypted on the server like an attachment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
    pub blob_id: String,
    #[serde(with = "serde_bytes_compat")]
    pub key: Vec<u8>,
    #[serde(with = "serde_bytes_compat")]
    pub sha256: Vec<u8>,
    pub mime: String,
}

/// An emoji that somebody made (see own.rs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomEmoji {
    /// What they call it: `toast`, for the `:toast:` that stands in the text.
    pub name: String,
    pub picture: Picture,
}

impl CustomEmoji {
    /// The same for everybody who has it, whatever they call it.
    pub fn id(&self) -> String {
        hex::encode(&self.picture.sha256)
    }

    /// As much of one as it takes to find it in a text: by its `id`, and what
    /// it's called there.
    pub fn called(name: String, id: &str) -> Self {
        let sha256 = hex::decode(id).unwrap_or_default();
        Self { name, picture: Picture { blob_id: String::new(), key: Vec::new(), sha256, mime: String::new() } }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Body {
    Text {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reply_to: Option<String>,
        /// Those in it that somebody made. Apps from before show their names.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        emojis: Vec<CustomEmoji>,
    },
    Attachment(Attachment),
    Edit {
        target: String,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        emojis: Vec<CustomEmoji>,
    },
    Delete {
        target: String,
    },
    Reaction {
        target: String,
        emoji: String,
        #[serde(default)]
        remove: bool,
        /// One that somebody made. `emoji` is as much of its name then as apps
        /// from before take for one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        custom: Option<CustomEmoji>,
    },
    /// The sender has read everything up to this server time.
    Read {
        until: i64,
    },
    /// What kind of conversation this is. Sent after every commit that adds
    /// devices, so new members learn it.
    Meta {
        kind: ConversationKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        /// When the group got that name (0: it's had it from the start), so
        /// an older Meta can't undo a newer one. Apps from before that don't
        /// say.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        named_at: Option<i64>,
        /// A group's picture (encrypted like an attachment), with when it was
        /// last changed so an older Meta can't undo a newer change. `None`
        /// until someone sets one; older apps ignore it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        picture: Option<Profile>,
    },
    Call {
        call_id: String,
        action: CallAction,
    },
    /// The sender joined a call on this device, so their others stop ringing.
    Answered {
        call_id: String,
    },
    /// Somebody in a group's call wants these people in it: it rings where
    /// they are, and only there.
    Ring {
        call_id: String,
        /// User ids.
        to: Vec<String>,
        #[serde(default)]
        video: bool,
    },
    /// The sender changed their profile (it's in `Envelope::profile`). Sent
    /// quietly; nothing is shown in the conversation.
    Profile,
    /// What a link in the sender's message `target` leads to.
    Preview {
        target: String,
        preview: LinkPreview,
    },
    /// A device of the sender's missed a change to a group and asks to be
    /// taken out of it and put back (see behind.rs).
    Behind {
        group_id: String,
        device_id: String,
        /// The epoch it's stuck at. Once it has come in with a later one,
        /// that's what this asked for.
        epoch: u64,
    },
    /// What only the sender's other devices can read, and is about them: that
    /// their own emoji changed (see own.rs).
    Own {
        #[serde(with = "serde_bytes_compat")]
        sealed: Vec<u8>,
    },
    /// The sender restored their account on a new device, which asks the
    /// others to say again what they said since a time (the server's): no
    /// device of the sender's could hear it (see missed.rs).
    Missed {
        since: i64,
        /// An X25519 key for the answers.
        #[serde(with = "serde_bytes_compat")]
        key: Vec<u8>,
    },
    /// The answer, for the device with the key `to`: where that is, and what
    /// opens it.
    Again {
        #[serde(with = "serde_bytes_compat")]
        to: Vec<u8>,
        #[serde(with = "serde_bytes_compat")]
        sealed: Vec<u8>,
    },
    /// Anything this version doesn't understand.
    #[serde(other)]
    Unknown,
}

impl Body {
    /// The emoji in it that somebody made.
    pub(crate) fn emojis_mut(&mut self) -> &mut [CustomEmoji] {
        match self {
            Self::Text { emojis, .. } | Self::Edit { emojis, .. } | Self::Attachment(Attachment { emojis, .. }) => {
                emojis
            }
            Self::Reaction { custom, .. } => custom.as_mut_slice(),
            _ => &mut [],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConversationKind {
    Dm,
    Group,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallAction {
    /// Starts the call and rings everyone else.
    Start {
        video: bool,
        /// Except that it doesn't: whoever wants to comes in. That's how it is
        /// in groups. Apps from before that ring.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        waits: bool,
    },
    /// Everyone left, or the caller gave up.
    End,
    /// This person won't join.
    Decline,
}

/// What a link leads to, as the sender's device found it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkPreview {
    /// The link, exactly as it is in the message.
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    /// A picture or a short video, encrypted on the server like any file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<Attachment>,
}

/// An encrypted file on the server, and what's needed to read it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub blob_id: String,
    /// The AES-256-GCM key.
    #[serde(with = "serde_bytes_compat")]
    pub key: Vec<u8>,
    /// SHA-256 of the encrypted bytes on the server.
    #[serde(with = "serde_bytes_compat")]
    pub sha256: Vec<u8>,
    /// Size of the file before encryption.
    pub size: u64,
    pub mime: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    /// Recorded in the app to be played there, rather than a file.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub voice: bool,
    /// How long a recording lasts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    /// How loud a recording is from its start to its end, each of 255. Apps
    /// from before that don't say it.
    #[serde(default, skip_serializing_if = "Vec::is_empty", with = "serde_bytes_compat")]
    pub loudness: Vec<u8>,
    /// How big a picture or video is in pixels, the right way up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// One of several photos, videos or files sent together, shown together.
    /// Apps from before albums show each on its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<Album>,
    /// The message it answers; the first has it for a whole album. Apps from
    /// before that show the file without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<String>,
    /// Those in its caption that somebody made.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub emojis: Vec<CustomEmoji>,
}

/// Where an attachment belongs among those sent together.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Album {
    /// The same for every item, made up by the sender.
    pub id: String,
    /// This one's place, from 0.
    pub index: u32,
    /// How many there are.
    pub count: u32,
}

/// Anybody can send anything, and whoever gets it still has to be able to open
/// that chat: what's longer than any app makes it is cut off.
fn shorten(text: &mut String, bytes: usize) {
    text.truncate(text.floor_char_boundary(bytes));
}

fn shorten_to(text: &mut String, letters: usize) {
    if let Some((end, _)) = text.char_indices().nth(letters) {
        text.truncate(end);
    }
}

impl Body {
    fn shorten(&mut self) {
        match self {
            Self::Text { text, .. } | Self::Edit { text, .. } => shorten(text, MAX_TEXT_SIZE),
            Self::Attachment(file) => file.shorten(),
            Self::Meta { name: Some(name), .. } => shorten_to(name, LONGEST_NAME),
            Self::Preview { preview: LinkPreview { url: _, title, description, site, media }, .. } => {
                for (text, longest) in [(title, LONGEST_TITLE), (description, LONGEST_ABOUT), (site, LONGEST_SITE)] {
                    text.iter_mut().for_each(|text| shorten_to(text, longest));
                }
                media.iter_mut().for_each(Attachment::shorten);
            }
            _ => {}
        }
    }
}

impl Attachment {
    fn shorten(&mut self) {
        shorten(&mut self.mime, LONGEST_FILE_NAME);
        self.caption.iter_mut().for_each(|caption| shorten(caption, MAX_TEXT_SIZE));
        self.loudness.truncate(MOST_LOUDNESS);
        if self.name.len() > LONGEST_FILE_NAME {
            // What it is stands at the end.
            let end = self.name.ceil_char_boundary(self.name.len() - 100);
            let end = self.name.split_off(end);
            shorten(&mut self.name, LONGEST_FILE_NAME - 200);
            self.name += "…";
            self.name += &end;
        }
    }

    /// Names the file on this device. Unlike `blob_id`, it's the same before
    /// and after the upload.
    pub fn file_id(&self) -> String {
        hex::encode(&self.sha256)
    }

    /// The same with nothing in its name that turns the direction of what comes
    /// after it: "annex\u{202e}fdp.exe" would look like "annexexe.pdf".
    pub(crate) fn plainly_named(&self) -> Self {
        let turns =
            |c| matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
        let name = self.name.chars().filter(|c| !turns(*c) && !c.is_control()).collect();
        Self { name, ..self.clone() }
    }

    /// A file, as opposed to a voice message.
    pub fn file(blob_id: String, key: Vec<u8>, sha256: Vec<u8>, size: u64, mime: &str, name: &str) -> Self {
        Self {
            blob_id,
            key,
            sha256,
            size,
            mime: mime.to_owned(),
            name: name.to_owned(),
            caption: None,
            voice: false,
            duration_ms: None,
            loudness: Vec::new(),
            width: None,
            height: None,
            album: None,
            reply_to: None,
            emojis: Vec::new(),
        }
    }

    /// What it is in a few words, with `caption` in place of its name.
    pub(crate) fn summary(&self, caption: Option<&str>) -> String {
        let caption = caption.filter(|caption| !caption.is_empty());
        let (sign, what) = match self.mime.split('/').next() {
            _ if self.voice => {
                return match self.duration_ms {
                    Some(duration) => format!("🎤 Voice message ({})", crate::views::format_duration(duration)),
                    None => "🎤 Voice message".into(),
                };
            }
            Some("image") if self.mime == "image/gif" => ("🎞️", "GIF"),
            Some("image") => ("📷", "Photo"),
            Some("video") => ("🎥", "Video"),
            Some("audio") => ("🎵", self.name.as_str()),
            _ => ("📎", self.name.as_str()),
        };
        format!("{sign} {}", caption.unwrap_or(what))
    }

    /// Like `summary`, for `count` of them that were sent together, of which
    /// `files` are here.
    pub(crate) fn summary_of_all(files: &[&Self], count: usize, caption: Option<&str>) -> String {
        if let ([file], 0..=1) = (files, count) {
            return file.summary(caption);
        }
        let of_kind = |kind| files.iter().filter(|file| file.mime.split('/').next() == Some(kind)).count();
        let (photos, videos) = (of_kind("image"), of_kind("video"));
        let (sign, what) = match files.len() {
            all if all == photos => ("📷", "photos"),
            all if all == videos => ("🎥", "videos"),
            all if all == photos + videos => ("📷", "photos and videos"),
            _ => ("📎", "files"),
        };
        match caption.filter(|caption| !caption.is_empty()) {
            Some(caption) => format!("{sign} {caption}"),
            None => format!("{sign} {count} {what}"),
        }
    }

    /// Width and height, if it came with them.
    pub fn dimensions(&self) -> Option<(u32, u32)> {
        crate::shape::sensible(self.width?, self.height?)
    }
}

/// Write byte vectors as CBOR byte strings rather than arrays of numbers.
pub(crate) mod serde_bytes_compat {
    use serde::{Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(bytes)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Vec<u8>;
            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("bytes")
            }
            fn visit_bytes<E: serde::de::Error>(self, value: &[u8]) -> Result<Vec<u8>, E> {
                Ok(value.to_vec())
            }
            fn visit_byte_buf<E: serde::de::Error>(self, value: Vec<u8>) -> Result<Vec<u8>, E> {
                Ok(value)
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<u8>, A::Error> {
                let mut bytes = Vec::new();
                while let Some(byte) = seq.next_element()? {
                    bytes.push(byte);
                }
                Ok(bytes)
            }
        }
        deserializer.deserialize_byte_buf(Visitor)
    }
}

impl Envelope {
    pub fn new(body: Body) -> Self {
        Self {
            v: VERSION,
            id: uuid::Uuid::new_v4().simple().to_string(),
            sent_at: crate::now_ms(),
            body,
            profile: None,
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        ciborium::into_writer(self, &mut bytes).expect("writing to a Vec can't fail");
        bytes
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut envelope: Self =
            ciborium::from_reader(bytes).map_err(|error| Error::Invalid(format!("unreadable message: {error}")))?;
        if bytes.len() > LARGEST || envelope.id.len() > LONGEST_ID {
            return Err(Error::Invalid("a message no app makes".into()));
        }
        envelope.body.shorten();
        Ok(envelope)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_files_name_shows_what_it_is() {
        for (name, plain) in
            [("annex\u{202e}fdp.exe", "annexfdp.exe"), ("one\ntwo.txt", "onetwo.txt"), ("קובץ.pdf", "קובץ.pdf")]
        {
            let file = Attachment::file(String::new(), Vec::new(), Vec::new(), 0, "", name);
            assert_eq!(file.plainly_named().name, plain);
        }
    }

    #[test]
    fn nothing_is_longer_than_an_app_makes_it() {
        let come = |body: Body| Envelope::decode(&Envelope::new(body).encode()).unwrap().body;
        let (long, most, some) = ("é".repeat(40_000), "é".repeat(MAX_TEXT_SIZE / 2), "é".repeat(2000));
        for text in [&long, &(long.clone() + "a"), &("a".to_owned() + &long)] {
            let there = come(Body::Text { text: text.clone(), emojis: Vec::new(), reply_to: None });
            let Body::Text { text: there, .. } = there else { panic!("{there:?}") };
            assert!(text.starts_with(&there) && (MAX_TEXT_SIZE - 1..=MAX_TEXT_SIZE).contains(&there.len()));
        }
        assert_eq!(
            come(Body::Edit { target: "a".into(), text: long.clone(), emojis: Vec::new() }),
            Body::Edit { target: "a".into(), text: most.clone(), emojis: Vec::new() }
        );
        let group = |name: &str| Body::Meta {
            kind: ConversationKind::Group,
            name: Some(name.into()),
            named_at: None,
            picture: None,
        };
        assert_eq!(come(group(&some)), group(&"é".repeat(80)));
        assert_eq!(come(group("Friends")), group("Friends"));

        let mut file = Attachment::file("b".into(), vec![1; 32], vec![2; 32], 10, &some, &(some.clone() + ".exe"));
        file.caption = Some(long);
        file.loudness = vec![9; 1000];
        let Body::Attachment(there) = come(Body::Attachment(file.clone())) else { panic!() };
        assert!(there.name.starts_with("éé") && there.name.contains("é…é") && there.name.ends_with("é.exe"));
        assert!(there.name.len() <= LONGEST_FILE_NAME && there.mime.len() <= LONGEST_FILE_NAME);
        assert_eq!((there.caption, there.loudness.len()), (Some(most), MOST_LOUDNESS));

        let preview = LinkPreview {
            url: "https://example.com".into(),
            title: Some(some.clone()),
            description: Some(some.clone()),
            site: Some(some.clone()),
            media: Some(file),
        };
        let Body::Preview { preview, .. } = come(Body::Preview { target: "a".into(), preview }) else { panic!() };
        let letters = |text: Option<String>| text.unwrap().chars().count();
        assert_eq!((letters(preview.title), letters(preview.description), letters(preview.site)), (200, 300, 60));
        assert!(preview.media.unwrap().name.len() <= LONGEST_FILE_NAME);

        // Where there's nothing to cut off, it's not a message.
        let there = |body: Body, id: &str| {
            Envelope::decode(&Envelope { id: id.into(), ..Envelope::new(body) }.encode()).is_ok()
        };
        let gone = |target: &str| Body::Delete { target: target.into() };
        assert!(there(gone("a"), &"b".repeat(64)) && !there(gone("a"), &"b".repeat(65)));
        assert!(there(gone(&"a".repeat(200_000)), "b") && !there(gone(&"a".repeat(300_000)), "b"));
    }

    #[test]
    fn round_trips() {
        let envelopes = [
            Envelope::new(Body::Text { text: "hi".into(), reply_to: None, emojis: Vec::new() }),
            Envelope::new(Body::Meta {
                kind: ConversationKind::Group,
                name: Some("Friends".into()),
                named_at: Some(1),
                picture: None,
            }),
            Envelope::new(Body::Call {
                call_id: "ab".repeat(16),
                action: CallAction::Start { video: true, waits: false },
            }),
            Envelope::new(Body::Attachment(Attachment {
                blob_id: "b".into(),
                key: vec![1; 32],
                sha256: vec![2; 32],
                size: 10,
                mime: "image/png".into(),
                name: "a.png".into(),
                caption: None,
                voice: false,
                duration_ms: None,
                loudness: Vec::new(),
                width: Some(640),
                height: Some(480),
                album: Some(Album { id: "x1".into(), index: 1, count: 3 }),
                reply_to: Some("ab".repeat(16)),
                emojis: Vec::new(),
            })),
            Envelope::new(Body::Attachment(Attachment {
                blob_id: "v".into(),
                key: vec![1; 32],
                sha256: vec![2; 32],
                size: 4000,
                mime: "audio/ogg".into(),
                name: "Voice message.ogg".into(),
                caption: None,
                voice: true,
                duration_ms: Some(3200),
                loudness: vec![0, 23, 24, 200, 255],
                width: None,
                height: None,
                album: None,
                reply_to: None,
                emojis: Vec::new(),
            })),
        ];
        for envelope in envelopes {
            assert_eq!(Envelope::decode(&envelope.encode()).unwrap(), envelope);
        }
        let mut with_profile = Envelope::new(Body::Profile);
        with_profile.profile = Some(Profile {
            changed_at: 5,
            picture: Some(Picture {
                blob_id: "p".into(),
                key: vec![3; 32],
                sha256: vec![4; 32],
                mime: "image/png".into(),
            }),
        });
        assert_eq!(Envelope::decode(&with_profile.encode()).unwrap(), with_profile);
    }

    #[test]
    fn old_apps_skip_profiles() {
        // What an app from before profiles reads: the same fields, minus the profile.
        #[derive(Deserialize)]
        struct Old {
            id: String,
            body: Body,
        }
        let mut envelope = Envelope::new(Body::Text { text: "hi".into(), reply_to: None, emojis: Vec::new() });
        envelope.profile = Some(Profile { changed_at: 1, picture: None });
        let old: Old = ciborium::from_reader(envelope.encode().as_slice()).unwrap();
        assert_eq!(old.id, envelope.id);
        assert_eq!(old.body, envelope.body);
    }

    #[test]
    fn old_apps_skip_how_loud_it_is() {
        #[derive(Deserialize)]
        struct Old {
            blob_id: String,
            voice: bool,
            duration_ms: Option<u64>,
        }
        let mut voice = Attachment::file("v".into(), vec![1; 32], vec![2; 32], 9, "audio/ogg", "a.ogg");
        (voice.voice, voice.duration_ms, voice.loudness) = (true, Some(3), vec![0, 255, 7]);
        let mut bytes = Vec::new();
        ciborium::into_writer(&voice, &mut bytes).unwrap();
        let old: Old = ciborium::from_reader(bytes.as_slice()).unwrap();
        assert_eq!((old.blob_id.as_str(), old.voice, old.duration_ms), ("v", true, Some(3)));
        // In the database it's text.
        let text = serde_json::to_string(&voice).unwrap();
        assert_eq!(serde_json::from_str::<Attachment>(&text).unwrap(), voice);
        // One they've sent says nothing about it.
        voice.loudness.clear();
        let text = serde_json::to_string(&voice).unwrap();
        assert!(!text.contains("loudness"));
        assert_eq!(serde_json::from_str::<Attachment>(&text).unwrap(), voice);
    }

    #[test]
    fn unknown_kinds_are_skippable() {
        #[derive(Serialize)]
        struct Future {
            v: u8,
            id: String,
            sent_at: i64,
            body: FutureBody,
        }
        #[derive(Serialize)]
        #[serde(tag = "t")]
        enum FutureBody {
            #[serde(rename = "hologram")]
            Hologram { depth: u32 },
        }
        let mut bytes = Vec::new();
        ciborium::into_writer(
            &Future { v: 2, id: "x".into(), sent_at: 1, body: FutureBody::Hologram { depth: 3 } },
            &mut bytes,
        )
        .unwrap();
        assert_eq!(Envelope::decode(&bytes).unwrap().body, Body::Unknown);
    }
}
