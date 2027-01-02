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
pub mod emoji;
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
mod missed;
mod notify;
mod ongoing;
mod outbox;
mod own;
pub mod payload;
mod place;
mod profile;
mod provider;
mod push;
mod recovery;
mod safely;
pub mod seal;
mod server;
pub mod shape;
mod signals;
mod small;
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
pub use hue::{Colours, HUES, Hues, Tone, colours, hue, hues_of_picture, way};
pub use link::links;
pub use loudness::swings;
pub use own::{
    EmojiPicture, Naming, Offered, emoji_out_of, in_place as emoji_in_place, in_text as emojis_in, name_letters,
    name_of_file, naming,
};
pub use payload::{Album, Attachment, CustomEmoji, LinkPreview};
pub use safely::{go_on, why};
pub use server::{FoundServer, find_server, server_name, server_url};
pub use small::{Sheet as EmojiSheet, sheet as emoji_sheet};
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
