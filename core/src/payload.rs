//! What travels inside encrypted MLS application messages.
//!
//! CBOR, so old apps can skip kinds of messages they don't know yet.

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

pub const VERSION: u8 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    pub v: u8,
    /// Random id, chosen by the sender. Edits, reactions and replies point at it.
    pub id: String,
    /// The sender's clock, milliseconds since the Unix epoch.
    pub sent_at: i64,
    pub body: Body,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Body {
    Text {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reply_to: Option<String>,
    },
    Attachment(Attachment),
    Edit {
        target: String,
        text: String,
    },
    Delete {
        target: String,
    },
    Reaction {
        target: String,
        emoji: String,
        #[serde(default)]
        remove: bool,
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
    },
    Call {
        call_id: String,
        action: CallAction,
    },
    /// Anything this version doesn't understand.
    #[serde(other)]
    Unknown,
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
    Start { video: bool },
    /// Everyone left, or the caller gave up.
    End,
    /// This person won't join.
    Decline,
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
}

impl Attachment {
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
        }
    }
}

/// Write byte vectors as CBOR byte strings rather than arrays of numbers.
mod serde_bytes_compat {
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
        Self { v: VERSION, id: uuid::Uuid::new_v4().simple().to_string(), sent_at: crate::now_ms(), body }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::new();
        ciborium::into_writer(self, &mut bytes).expect("writing to a Vec can't fail");
        bytes
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        ciborium::from_reader(bytes).map_err(|error| Error::Invalid(format!("unreadable message: {error}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let envelopes = [
            Envelope::new(Body::Text { text: "hi".into(), reply_to: None }),
            Envelope::new(Body::Meta { kind: ConversationKind::Group, name: Some("Friends".into()) }),
            Envelope::new(Body::Call { call_id: "ab".repeat(16), action: CallAction::Start { video: true } }),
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
            })),
        ];
        for envelope in envelopes {
            assert_eq!(Envelope::decode(&envelope.encode()).unwrap(), envelope);
        }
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
