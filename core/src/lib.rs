//! tether-core: everything the Tether apps share.
//!
//! Accounts and device keys, end-to-end encrypted conversations (MLS, via
//! OpenMLS), the encrypted local database, talking to the server, and call
//! keys. The desktop app uses it directly; the phone apps through UniFFI.

mod api;
mod attachments;
mod backup;
mod behind;
pub mod call;
mod client;
mod devices;
mod drafts;
mod error;
mod face;
mod find;
mod groups;
mod history;
mod hue;
mod link;
mod loudness;
pub mod markup;
mod merge;
mod notify;
mod ongoing;
mod outbox;
pub mod payload;
mod place;
mod profile;
mod provider;
mod recovery;
mod safely;
pub mod seal;
pub mod shape;
mod signals;
mod store;
mod sync;
mod todo;
mod update;
mod views;
mod volumes;

pub use client::{Client, ClientConfig, PendingLink};
pub use drafts::Draft;
pub use error::{Error, Result};
pub use face::{Face, face};
pub use groups::{MAX_FILE_SIZE, MAX_TEXT_SIZE, pasted_as_file};
pub use hue::{HUES, Hues, Tone, hue, hue_of_picture, tone};
pub use link::links;
pub use loudness::swings;
pub use payload::{Album, Attachment, LinkPreview};
pub use safely::{go_on, why};
pub use tether_proto::Release;
pub use views::*;
pub use volumes::{LOUDEST_VOLUME, NORMAL_VOLUME, volume_of};

/// Milliseconds since the Unix epoch.
pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or_default()
}
