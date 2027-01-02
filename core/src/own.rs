//! Emoji that people make themselves: a picture or a GIF, and a name.
//!
//! A message with one says `:toast:`, and beside its text is where the
//! picture is, encrypted on the server like an attachment. So others see it
//! without doing anything, and can keep it as one of theirs. Apps from before
//! that show its name. As the server keeps files for some weeks only, whoever
//! uses one puts its picture there again when it's been a while.
//!
//! This account's other devices hear of its own ones in a conversation that
//! they're in as well, in words that only they can read, and what they missed
//! is in the history they share (see backup.rs).

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::{
    Client,
    backup::{self, Use},
    emoji,
    error::{Error, Result},
    groups::{load_group, valid_reaction},
    payload::{Body, CustomEmoji, Envelope, Picture, serde_bytes_compat},
    provider::Provider,
    seal, shape, small,
    sync::sender_of,
    todo::{self, Task},
    views::{Event, Message, MessageBody},
};

/// How many an account can have of its own.
const MOST: usize = 500;
/// How many can be in one message. Of any others there are the names.
const MOST_IN_ONE: usize = 30;
/// How long the picture of one that's made here can be, and of one that's
/// fetched.
const LONGEST: usize = 512 * 1024;
const LONGEST_FETCHED: usize = 1024 * 1024;
/// As wide and as high as it can be at most.
pub(crate) const LARGEST_SIDE: u32 = 512;
/// The server drops files after 30 days. A picture this device put there
/// longer ago than this is put there again when it's used, so that everybody
/// has the time to fetch it.
const PUT_AGAIN_AFTER_MS: i64 = 3 * 24 * 60 * 60 * 1000;
/// How many of the emoji used last are remembered.
const USED: usize = 60;
/// In how many conversations to look for the account's other devices.
const LOOKED_IN: usize = 20;
/// In how many of a stranger's messages emoji are looked for once they're
/// accepted. Opening the conversation finds those before.
const MET_AGAIN: i64 = 50;
/// How long all pictures in a history can be together: of the account's own
/// ones, and of the others.
const OWN_IN_HISTORY: usize = 32 * 1024 * 1024;
const OTHERS_IN_HISTORY: usize = 4 * 1024 * 1024;

/// What an emoji looks like that somebody made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmojiPicture {
    Here {
        bytes: Vec<u8>,
        mime: &'static str,
    },
    /// `Event::EmojiChanged` says once it's here.
    Coming,
    /// It can't be had any more, or isn't fetched, as a stranger sent it. Its
    /// name has to do, until there's an `Event::EmojiChanged` after all.
    Gone,
}

/// An emoji to choose, for what's being written.
#[derive(Debug, Clone, PartialEq)]
pub struct Offered {
    /// What to put there: the emoji, or its name between colons if it's one of
    /// this account's own.
    pub text: String,
    /// The name of it that fits.
    pub name: String,
    pub custom: Option<CustomEmoji>,
    /// See [`emoji::Emoji::since`].
    pub since: f32,
}

impl Offered {
    fn own(emoji: CustomEmoji) -> Self {
        Self { text: format!(":{}:", emoji.name), name: emoji.name.clone(), custom: Some(emoji), since: 0.0 }
    }

    fn usual((emoji, name): (&'static emoji::Emoji, &str)) -> Self {
        Self { text: emoji.text.to_owned(), name: name.to_owned(), custom: None, since: emoji.since }
    }
}

/// What somebody reacts with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sign {
    /// The emoji, or its name between colons if somebody made it.
    pub emoji: String,
    pub custom: Option<CustomEmoji>,
}

impl Sign {
    fn custom(emoji: CustomEmoji) -> Self {
        Self { emoji: format!(":{}:", emoji.name), custom: Some(emoji) }
    }

    /// As it came. `None`: that isn't one.
    pub fn heard(emoji: &str, custom: Option<&CustomEmoji>) -> Option<Self> {
        match custom.and_then(|custom| sensible(std::slice::from_ref(custom)).pop()) {
            Some(custom) => Some(Self::custom(custom)),
            None => valid_reaction(emoji).then(|| Self { emoji: emoji.to_owned(), custom: None }),
        }
    }

    /// As it's stored: the column `emoji`, and `custom`.
    pub fn stored(emoji: String, custom: Option<String>) -> Self {
        Self { emoji, custom: custom.and_then(|custom| serde_json::from_str(&custom).ok()) }
    }

    /// The same one, whatever it's called.
    pub fn is(&self, emoji: &str, custom: Option<&CustomEmoji>) -> bool {
        match (&self.custom, custom) {
            (Some(this), Some(other)) => this.picture.sha256 == other.picture.sha256,
            (None, None) => self.emoji == emoji,
            _ => false,
        }
    }

    pub fn body(self, target: String, remove: bool) -> Body {
        // As much as apps from before take for one.
        let emoji = match &self.custom {
            Some(custom) => format!(":{}:", custom.name.chars().take(8).collect::<String>()),
            None => self.emoji,
        };
        Body::Reaction { target, emoji, remove, custom: self.custom }
    }
}

/// Why one can't be called that. It has to stand between two colons without
/// anything else being taken for one, such as the time in "at 10:30:45".
fn no_name(name: &str) -> Option<&'static str> {
    if name.bytes().any(|letter| !matches!(letter, b'a'..=b'z' | b'0'..=b'9' | b'_')) {
        Some("A name can only have letters, digits and underscores.")
    } else if name.len() < 2 {
        Some("A name needs at least 2 letters.")
    } else if name.len() > 32 {
        Some("A name can't have more than 32 letters.")
    } else if name.starts_with('_') || name.ends_with('_') {
        Some("A name can't begin or end with an underscore.")
    } else if !name.bytes().any(|letter| letter.is_ascii_lowercase()) {
        Some("A name needs at least one letter.")
    } else {
        None
    }
}

fn is_name(name: &str) -> bool {
    no_name(name).is_none()
}

fn is_taken(name: &str) -> String {
    format!("You have one called {name} already.")
}

fn is_full() -> String {
    format!("You have {MOST} already. Delete some of them first.")
}

fn checked_name(name: &str) -> Result<String> {
    let name = name.trim().trim_matches(':').to_lowercase();
    match no_name(&name) {
        Some(why) => Err(Error::Invalid(why.into())),
        None => Ok(name),
    }
}

/// What there's to say about a name while somebody writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Naming {
    pub says: String,
    /// It can't be that. Otherwise it may only not be finished.
    pub bad: bool,
    /// It can be called that from now on.
    pub fine: bool,
}

/// What to say about a name for one of the account's `own` emoji. `id`: the one
/// it's for, if it's there already.
pub fn naming(name: &str, own: &[CustomEmoji], id: Option<&str>) -> Naming {
    let this = id.and_then(|id| own.iter().find(|emoji| emoji.id() == id));
    let called = own.iter().find(|emoji| emoji.name == name);
    let (says, bad, fine) = if this.is_none() && own.len() >= MOST {
        (is_full(), true, false)
    } else if name.is_empty() {
        ("Give it a name.".into(), false, false)
    } else if let Some(why) = no_name(name) {
        (why.into(), false, false)
    } else if called.is_some() && called == this {
        (format!("Write :{name}: in any chat to use it."), false, false)
    } else if called.is_some() {
        (is_taken(name), true, false)
    } else {
        let instead = emoji::named(name).map_or(String::new(), |usual| format!(", in place of {}", usual.text));
        (format!("Write :{name}: in any chat to use it{instead}."), false, true)
    };
    Naming { says, bad, fine }
}

/// What's written as a name, as far as that can be in one: for an app to put
/// right as it's typed.
pub fn name_letters(written: &str) -> String {
    let plain = written.nfkd().flat_map(char::to_lowercase).filter_map(|letter| match letter {
        'a'..='z' | '0'..='9' | '_' => Some(letter),
        ' ' | '-' => Some('_'),
        _ => None,
    });
    plain.take(32).collect()
}

/// A name out of what the picture's file is called. Empty if that doesn't say
/// what's in it.
pub fn name_of_file(file: &str) -> String {
    // What cameras, computers and websites call theirs.
    const NOTHING: &str = "img image images mvimg fb picture photo pic pxl dsc screenshot at am pm download \
                           downsized unnamed untitled copy edited pasted received file gif giphy tenor whatsapp \
                           signal";
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    let words: Vec<String> = stem.split(|letter: char| !letter.is_alphanumeric()).map(name_letters).collect();
    let says = |word: &&String| {
        !word.is_empty()
            && word.bytes().all(|letter| letter.is_ascii_lowercase())
            && !NOTHING.split(' ').any(|nothing| nothing == *word)
    };
    let name = words.iter().filter(says).map(String::as_str).collect::<Vec<_>>().join("_");
    let name = name_letters(&name).trim_matches('_').to_owned();
    if is_name(&name) { name } else { String::new() }
}

/// Those that can be some, of what came with a message.
pub(crate) fn sensible(emojis: &[CustomEmoji]) -> Vec<CustomEmoji> {
    let mut kept: Vec<CustomEmoji> = Vec::new();
    for emoji in emojis {
        let Picture { blob_id, key, sha256, mime } = &emoji.picture;
        // It gets into an address.
        let plain = |letter: u8| letter.is_ascii_alphanumeric() || matches!(letter, b'-' | b'_');
        let there = (1..=64).contains(&blob_id.len()) && blob_id.bytes().all(plain);
        if there
            && is_name(&emoji.name)
            && (key.len(), sha256.len()) == (32, 32)
            && mime.len() < 64
            && !kept.iter().any(|one| one.name == emoji.name)
        {
            kept.push(emoji.clone());
        }
        if kept.len() == MOST_IN_ONE {
            break;
        }
    }
    kept
}

/// Those of `known` that are named in a text. Of two with the same name it's
/// the first.
pub fn in_text(text: &str, known: &[CustomEmoji]) -> Vec<CustomEmoji> {
    let called = |name: &str| known.iter().find(|emoji| emoji.name.eq_ignore_ascii_case(name));
    let mut found: Vec<CustomEmoji> = Vec::new();
    for name in emoji::names(text, |name| called(name).is_some()) {
        if let Some(emoji) = called(&text[name.start + 1..name.end - 1])
            && !found.contains(emoji)
            && found.len() < MOST_IN_ONE
        {
            found.push(emoji.clone());
        }
    }
    found
}

/// What takes the place of a name that has just been written out at the end of
/// `text`, and how many letters that has: its emoji. The name of one of this
/// account's `own` stays, and is a picture once it's sent.
pub fn in_place(text: &str, own: &[CustomEmoji]) -> Option<(&'static str, usize)> {
    let name = emoji::written(text)?;
    if own.iter().any(|own| own.name.eq_ignore_ascii_case(name)) {
        return None;
    }
    // With both colons.
    Some((emoji::named(name)?.text, name.len() + 2))
}

/// Out of its name, its id, and its columns `blob_id`, `key` and `mime`.
fn custom(row: &Row) -> rusqlite::Result<CustomEmoji> {
    let id: String = row.get(1)?;
    let sha256 = hex::decode(id).unwrap_or_default();
    Ok(CustomEmoji {
        name: row.get(0)?,
        picture: Picture { blob_id: row.get(2)?, key: row.get(3)?, sha256, mime: row.get(4)? },
    })
}

/// This account's own, the last one added first.
pub(crate) fn own(connection: &Connection) -> Result<Vec<CustomEmoji>> {
    let mut statement = connection.prepare_cached(
        "SELECT o.name, e.id, e.blob_id, e.key, e.mime FROM own_emojis o JOIN emojis e ON e.id = o.id
         WHERE o.removed = 0 ORDER BY o.added_at DESC, o.id",
    )?;
    Ok(statement.query_map([], custom)?.collect::<rusqlite::Result<_>>()?)
}

/// Those that a message has, and the reactions to it.
fn around(connection: &Connection, conversation_id: &str, message_id: &str) -> Result<Vec<CustomEmoji>> {
    let mut found = in_message(connection, conversation_id, message_id)?;
    let mut statement = connection.prepare_cached(
        "SELECT custom FROM reactions WHERE group_id = ?1 AND message_id = ?2 AND custom IS NOT NULL ORDER BY at",
    )?;
    let reactions = statement.query_map(params![conversation_id, message_id], |row| row.get::<_, String>(0))?;
    for custom in reactions {
        found.extend(serde_json::from_str::<CustomEmoji>(&custom?).ok());
    }
    Ok(found)
}

/// Those in a message's text or caption.
fn in_message(connection: &Connection, conversation_id: &str, message_id: &str) -> Result<Vec<CustomEmoji>> {
    let body: Option<String> = connection
        .prepare_cached("SELECT body FROM messages WHERE group_id = ?1 AND id = ?2")?
        .query_row(params![conversation_id, message_id], |row| row.get(0))
        .optional()?;
    let body = body.and_then(|body| serde_json::from_str::<MessageBody>(&body).ok());
    Ok(body.map(|body| body.emojis().to_vec()).unwrap_or_default())
}

/// Those that a changed text has: the message's that are still named in it,
/// and the account's own.
pub(crate) fn for_edit(
    connection: &Connection,
    conversation_id: &str,
    message_id: &str,
    text: &str,
) -> Result<Vec<CustomEmoji>> {
    Ok(in_text(text, &[in_message(connection, conversation_id, message_id)?, own(connection)?].concat()))
}

/// Somebody used these. What they look like is fetched if `fetch`, unless it's
/// here or can't be had.
pub(crate) fn met(connection: &Connection, emojis: &[CustomEmoji], fetch: bool) -> Result<()> {
    for emoji in emojis {
        let id = emoji.id();
        note(connection, &id, &emoji.picture, crate::now_ms())?;
        if fetch {
            want(connection, &id)?;
        }
    }
    Ok(())
}

/// Whoever writes in this conversation isn't a stranger any more: what the
/// emoji in its newest messages look like is fetched now.
pub(crate) fn met_in(connection: &Connection, conversation_id: &str) -> Result<()> {
    let messages = connection
        .prepare_cached("SELECT id FROM messages WHERE group_id = ?1 ORDER BY received_at DESC LIMIT ?2")?
        .query_map(params![conversation_id, MET_AGAIN], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for message in messages {
        met(connection, &sensible(&around(connection, conversation_id, &message)?), true)?;
    }
    Ok(())
}

fn note(connection: &Connection, id: &str, picture: &Picture, seen_at: i64) -> Result<()> {
    // Until it's here, the last one to say where it is may be right.
    connection
        .prepare_cached(
            "INSERT INTO emojis (id, blob_id, key, mime, seen_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (id) DO UPDATE SET
                 seen_at = MAX(seen_at, excluded.seen_at),
                 gone = gone AND blob_id = excluded.blob_id AND key = excluded.key,
                 blob_id = CASE WHEN sealed IS NULL THEN excluded.blob_id ELSE blob_id END,
                 key = CASE WHEN sealed IS NULL THEN excluded.key ELSE key END,
                 mime = CASE WHEN sealed IS NULL THEN excluded.mime ELSE mime END",
        )?
        .execute(params![id, picture.blob_id, picture.key, picture.mime, seen_at])?;
    Ok(())
}

/// Have it fetched, if it can be.
fn want(connection: &Connection, id: &str) -> Result<()> {
    let missing = connection
        .prepare_cached("SELECT 1 FROM emojis WHERE id = ?1 AND sealed IS NULL AND gone = 0")?
        .exists(params![id])?;
    if missing && !todo::is_there(connection, Task::Emoji, "", id)? {
        todo::add(connection, Task::Emoji, "", id, "")?;
    }
    Ok(())
}

/// These were used here just now, in this order: emoji, or the ids of those
/// that somebody made.
pub(crate) fn used<'a>(connection: &Connection, emoji: impl IntoIterator<Item = &'a str>) -> Result<()> {
    let mut last: Vec<&str> = Vec::new();
    for emoji in emoji {
        last.retain(|one| *one != emoji);
        last.push(emoji);
    }
    if last.is_empty() {
        return Ok(());
    }
    let last = &last[last.len().saturating_sub(USED)..];
    // A savepoint: it may be in a transaction already.
    connection.execute_batch("SAVEPOINT used")?;
    let noted = || {
        let mut note = connection.prepare_cached(
            "INSERT OR REPLACE INTO emoji_used (emoji, turn)
             SELECT ?1, COALESCE(MAX(turn), 0) + 1 FROM emoji_used",
        )?;
        for emoji in last {
            note.execute(params![emoji])?;
        }
        connection.execute(
            "DELETE FROM emoji_used WHERE emoji NOT IN (SELECT emoji FROM emoji_used ORDER BY turn DESC LIMIT ?1)",
            params![USED as i64],
        )
    };
    let noted = noted();
    connection.execute_batch(if noted.is_ok() { "RELEASE used" } else { "ROLLBACK TO used; RELEASE used" })?;
    noted?;
    Ok(())
}

/// The last one first.
fn used_last(connection: &Connection) -> Result<Vec<String>> {
    let mut statement = connection.prepare_cached("SELECT emoji FROM emoji_used ORDER BY turn DESC")?;
    Ok(statement.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?)
}

/// The picture of one out of a file: the same, or a small GIF of one that moves
/// (a GIF or WebP) and is larger, which takes a moment. Of any other picture an
/// app makes a small one first (PNG, at most 192 pixels a side).
pub fn emoji_out_of(file: &[u8]) -> Result<Vec<u8>> {
    Ok(made_of(file)?.0)
}

/// Also says which kind of picture it is then.
fn made_of(file: &[u8]) -> Result<(Vec<u8>, &'static str)> {
    let small = if shape::moves(file) { small::moving(file)? } else { file.to_vec() };
    let mime = check(&small, LONGEST)?;
    Ok((small, mime))
}

/// Whether what was put on the server then needn't be put there again. A clock
/// that was put back doesn't keep it from that.
fn is_still_there(put_at: i64, now: i64) -> bool {
    (0..PUT_AGAIN_AFTER_MS).contains(&(now - put_at))
}

/// Whether bytes that came from somewhere can be the picture of one.
fn check(bytes: &[u8], longest: usize) -> Result<&'static str> {
    let Some(mime) = shape::kind_of(bytes) else {
        return Err(Error::Invalid("That isn't a picture an emoji can be made of.".into()));
    };
    let fits = |(width, height): (u32, u32)| width.max(height) <= LARGEST_SIDE;
    if bytes.len() > longest || !shape::size_of(bytes).is_some_and(fits) {
        return Err(Error::Invalid("That picture is too large for an emoji.".into()));
    }
    Ok(mime)
}

/// Make one of the account's own out of one that's known here, or call it
/// something else. The others hear of it.
fn keep(connection: &Connection, id: &str, name: &str) -> Result<()> {
    let taken: Option<String> = connection
        .query_row("SELECT id FROM own_emojis WHERE name = ?1 AND removed = 0 AND id != ?2", params![name, id], |row| {
            row.get(0)
        })
        .optional()?;
    if taken.is_some() {
        return Err(Error::Invalid(is_taken(name)));
    }
    let others: usize =
        connection.query_row("SELECT COUNT(*) FROM own_emojis WHERE removed = 0 AND id != ?1", params![id], |row| {
            row.get(0)
        })?;
    if others >= MOST {
        return Err(Error::Invalid(is_full()));
    }
    connection.execute(
        "INSERT INTO own_emojis (id, name, added_at, changed_at) VALUES (?1, ?2, ?3, ?3)
         ON CONFLICT (id) DO UPDATE SET
             name = excluded.name, changed_at = MAX(excluded.changed_at, changed_at + 1), removed = 0,
             added_at = CASE WHEN removed THEN excluded.added_at ELSE added_at END",
        params![id, name, crate::now_ms()],
    )?;
    todo::add(connection, Task::Own, "", id, "")
}

/// What an account's devices tell each other in a conversation.
#[derive(Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum Told {
    /// What became of one of its own emoji.
    Emoji {
        emoji: CustomEmoji,
        added_at: i64,
        changed_at: i64,
        #[serde(default)]
        removed: bool,
    },
    /// Anything this version doesn't understand.
    #[serde(other)]
    Unknown,
}

/// One that's known on the device a history is from.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct KnownRow {
    picture: Picture,
    seen_at: i64,
    /// As it is on the server. Empty: it isn't there either, or there was no
    /// room for it.
    #[serde(default, with = "serde_bytes_compat")]
    sealed: Vec<u8>,
}

/// One of the account's own, or one that was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct OwnRow {
    pub id: String,
    pub name: String,
    pub added_at: i64,
    pub changed_at: i64,
    pub removed: bool,
}

/// For a history: all that are known, and which are the account's own. For one
/// with what came after `since`, without what they look like: whoever takes
/// it in gets that from the server.
pub(crate) fn pack(connection: &Connection, since: Option<i64>) -> Result<(Vec<KnownRow>, Vec<OwnRow>)> {
    let own = connection
        .prepare("SELECT id, name, added_at, changed_at, removed FROM own_emojis")?
        .query_map([], |row| {
            Ok(OwnRow {
                id: row.get(0)?,
                name: row.get(1)?,
                added_at: row.get(2)?,
                changed_at: row.get(3)?,
                removed: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut room = if since.is_some() { [0, 0] } else { [OTHERS_IN_HISTORY, OWN_IN_HISTORY] };
    let mut sealed = connection.prepare("SELECT sealed FROM emojis WHERE id = ?1")?;
    let known = connection
        .prepare(
            "SELECT '', e.id, e.blob_id, e.key, e.mime, e.seen_at, COALESCE(LENGTH(e.sealed), 0), o.id IS NOT NULL
             FROM emojis e LEFT JOIN own_emojis o ON o.id = e.id AND o.removed = 0
             WHERE ?1 IS NULL OR e.seen_at > ?1 OR e.id IN (SELECT id FROM own_emojis)
             ORDER BY e.seen_at DESC",
        )?
        .query_map([since], |row| {
            let (id, long): (String, usize) = (row.get(1)?, row.get(6)?);
            let room = &mut room[row.get::<_, usize>(7)?];
            // Only those there's room for are read.
            let fits = 0 < long && long <= *room;
            let picture = if fits { sealed.query_row([id], |row| row.get(0))? } else { Vec::new() };
            *room -= picture.len();
            Ok(KnownRow { picture: custom(row)?.picture, seen_at: row.get(5)?, sealed: picture })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok((known, own))
}

/// Add those of a history to the ones here. Returns whether that changed the
/// account's own.
pub(crate) fn unpack(connection: &Connection, known: &[KnownRow], own: &[OwnRow]) -> Result<bool> {
    for KnownRow { picture, seen_at, sealed } in known {
        let id = hex::encode(&picture.sha256);
        note(connection, &id, picture, *seen_at)?;
        if !sealed.is_empty() {
            connection.execute(
                "UPDATE emojis SET sealed = ?2, gone = 0 WHERE id = ?1 AND sealed IS NULL",
                params![id, sealed],
            )?;
        }
    }
    let mut changed = false;
    for row in own {
        changed |= merge(connection, row)?;
    }
    Ok(changed)
}

/// What another of the account's devices knows about one of its own: whoever
/// changed it last is right.
fn merge(connection: &Connection, row: &OwnRow) -> Result<bool> {
    let known = connection.prepare_cached("SELECT 1 FROM emojis WHERE id = ?1")?.exists(params![row.id])?;
    if !known || !is_name(&row.name) {
        return Ok(false);
    }
    let changed = connection.execute(
        "INSERT INTO own_emojis (id, name, added_at, changed_at, removed) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (id) DO UPDATE SET
             name = excluded.name, added_at = excluded.added_at, changed_at = excluded.changed_at,
             removed = excluded.removed
         WHERE excluded.changed_at > changed_at",
        params![row.id, row.name, row.added_at, row.changed_at, row.removed],
    )?;
    if !row.removed {
        want(connection, &row.id)?;
    }
    Ok(changed > 0)
}

impl Client {
    /// This account's own, the last one added first.
    pub fn own_emojis(&self) -> Result<Vec<CustomEmoji>> {
        own(&self.db())
    }

    /// Make one: `:name:` is it from now on, on all of the account's devices.
    /// For the picture see [`emoji_out_of`]; one that's from there already is
    /// taken as it is.
    pub fn add_emoji(&self, name: &str, picture: &[u8]) -> Result<CustomEmoji> {
        let name = checked_name(name)?;
        let (small, mime) = made_of(picture)?;
        let (sealed, key, sha256) = seal::encrypt_attachment(&small)?;
        // Not on the server yet.
        let picture = Picture { blob_id: String::new(), key, sha256, mime: mime.to_owned() };
        let emoji = CustomEmoji { name, picture };
        self.change_own(|connection| {
            let id = emoji.id();
            note(connection, &id, &emoji.picture, crate::now_ms())?;
            connection.execute("UPDATE emojis SET sealed = ?2 WHERE id = ?1", params![id, sealed])?;
            keep(connection, &id, &emoji.name)
        })?;
        Ok(emoji)
    }

    /// Keep one that somebody else made (`id`) as one of this account's own,
    /// under this name, or call one that is something else.
    pub fn save_emoji(&self, id: &str, name: &str) -> Result<()> {
        let name = checked_name(name)?;
        self.change_own(|connection| {
            if !connection.prepare("SELECT 1 FROM emojis WHERE id = ?1 AND gone = 0")?.exists(params![id])? {
                return Err(Error::NotFound("That emoji isn't there any more.".into()));
            }
            keep(connection, id, &name)?;
            // Whoever it's from: a stranger's isn't, by itself.
            want(connection, id)
        })
    }

    /// It isn't one of this account's own any more. Where it was used it stays.
    pub fn remove_emoji(&self, id: &str) -> Result<()> {
        self.change_own(|connection| {
            connection.execute(
                "UPDATE own_emojis SET removed = 1, changed_at = MAX(?2, changed_at + 1) WHERE id = ?1 AND removed = 0",
                params![id, crate::now_ms()],
            )?;
            todo::add(connection, Task::Own, "", id, "")
        })
    }

    fn change_own(&self, change: impl FnOnce(&Connection) -> Result<()>) -> Result<()> {
        {
            let mut connection = self.db();
            let transaction = connection.transaction()?;
            change(&transaction)?;
            transaction.commit()?;
        }
        self.emit(Event::OwnEmojisChanged);
        // For those of the account's devices that can't be told otherwise.
        self.backup_soon()?;
        self.inner.news.notify_one();
        Ok(())
    }

    /// What one looks like that somebody made (`CustomEmoji::id`).
    pub fn emoji_picture(&self, id: &str) -> Result<EmojiPicture> {
        let (sealed, key) = {
            let connection = self.db();
            let row: Option<(Option<Vec<u8>>, Vec<u8>)> = connection
                .prepare_cached("SELECT sealed, key FROM emojis WHERE id = ?1")?
                .query_row(params![id], |row| Ok((row.get(0)?, row.get(1)?)))
                .optional()?;
            match row {
                Some((Some(sealed), key)) => (sealed, key),
                _ if todo::is_there(&connection, Task::Emoji, "", id)? => return Ok(EmojiPicture::Coming),
                _ => return Ok(EmojiPicture::Gone),
            }
        };
        let bytes = seal::decrypt_attachment(&sealed, &key, &hex::decode(id).unwrap_or_default())?;
        let mime = shape::kind_of(&bytes).unwrap_or_default();
        Ok(EmojiPicture::Here { bytes, mime })
    }

    /// The emoji that `written` could be the start of, for an app to show while
    /// a name is typed (see [`emoji::before`]): at most `most`. This account's
    /// own come first.
    pub fn find_emoji(&self, written: &str, most: usize) -> Result<Vec<Offered>> {
        let written = written.to_lowercase();
        let (own, recent) = {
            let connection = self.db();
            (own(&connection)?, used_last(&connection)?)
        };
        let mut found: Vec<_> = own
            .into_iter()
            .enumerate()
            .filter_map(|(place, emoji)| {
                let near = match emoji.name.find(&written)? {
                    0 if emoji.name == written => 0,
                    0 => 1,
                    // The start of another word in it.
                    _ if emoji.name.contains(&format!("_{written}")) => 2,
                    _ => return None,
                };
                let used = recent.iter().position(|id| *id == emoji.id()).unwrap_or(usize::MAX);
                Some(((near, used, place), Offered::own(emoji)))
            })
            .collect();
        found.sort_by_key(|(order, _)| *order);
        let mut found: Vec<Offered> = found.into_iter().map(|(_, own)| own).collect();
        let usual = emoji::find(&written, &recent, most);
        // Some room is left for the others.
        found.truncate(most - usual.len().min(most / 3));
        let room = most - found.len();
        found.extend(usual.into_iter().take(room).map(Offered::usual));
        Ok(found)
    }

    /// Those used last on this device, the last one first.
    pub fn recent_emoji(&self, most: usize) -> Result<Vec<Offered>> {
        let (own, recent) = {
            let connection = self.db();
            (own(&connection)?, used_last(&connection)?)
        };
        let offered = recent.into_iter().filter_map(|used| match own.iter().find(|emoji| emoji.id() == used) {
            Some(emoji) => Some(Offered::own(emoji.clone())),
            // Not one of theirs, which can't be written.
            None if is_id(&used) => None,
            None => {
                let known = emoji::about(&used);
                let name = known.map(|known| known.names[0].to_owned()).unwrap_or_default();
                Some(Offered { text: used, name, custom: None, since: known.map_or(0.0, |known| known.since) })
            }
        });
        Ok(offered.take(most).collect())
    }

    /// What to react to a message with: an emoji, or the id of one that
    /// somebody made. That's one of this account's own, or one that's there.
    pub(crate) fn sign(&self, conversation_id: &str, message_id: &str, emoji: &str) -> Result<Sign> {
        if !is_id(emoji) {
            let sign = Sign::heard(emoji, None);
            return sign.ok_or_else(|| Error::Invalid("Reactions are a single emoji.".into()));
        }
        let connection = self.db();
        let known = [own(&connection)?, around(&connection, conversation_id, message_id)?].concat();
        let known = known.into_iter().find(|known| known.id() == emoji);
        known.map(Sign::custom).ok_or_else(|| Error::NotFound("That emoji isn't there any more.".into()))
    }

    /// Fetch what one looks like.
    pub(crate) async fn fetch_emoji(&self, id: &str) -> Result<()> {
        let missing = self
            .db()
            .query_row(
                "SELECT '', id, blob_id, key, mime FROM emojis WHERE id = ?1 AND sealed IS NULL AND gone = 0",
                params![id],
                custom,
            )
            .optional()?;
        let Some(CustomEmoji { picture, .. }) = missing else { return Ok(()) };
        let fetched = async {
            let path = format!("/v1/blobs/{}", picture.blob_id);
            let sealed = self.api().download_at_most(&path, LONGEST_FETCHED + 1024).await?;
            check(&seal::decrypt_attachment(&sealed, &picture.key, &picture.sha256)?, LONGEST_FETCHED)?;
            Ok::<_, Error>(sealed)
        };
        match fetched.await {
            Ok(sealed) => {
                self.db().execute("UPDATE emojis SET sealed = ?2 WHERE id = ?1", params![id, sealed])?;
            }
            Err(error) if error.is_temporary() => return Err(error),
            // Until somebody says where else it is.
            Err(error) => {
                tracing::info!("an emoji can't be had: {error}");
                self.db().execute(
                    "UPDATE emojis SET gone = 1 WHERE id = ?1 AND sealed IS NULL AND blob_id = ?2",
                    params![id, picture.blob_id],
                )?;
            }
        }
        self.emit(Event::EmojiChanged { id: id.to_owned() });
        Ok(())
    }

    /// Fetch what's in these messages and isn't known: they came with a
    /// history, or from somebody who was a stranger then.
    pub(crate) async fn fetch_emojis_of(&self, messages: &[Message]) -> Result<()> {
        let all = messages.iter().flat_map(|message| {
            let reactions = message.reactions.iter().filter_map(|reaction| reaction.custom.as_ref());
            message.body.emojis().iter().chain(reactions)
        });
        let mut unknown = false;
        {
            let connection = self.db();
            for emoji in all {
                let known: Option<bool> = connection
                    .prepare_cached("SELECT sealed IS NOT NULL OR gone AND blob_id = ?2 FROM emojis WHERE id = ?1")?
                    .query_row(params![emoji.id(), emoji.picture.blob_id], |row| row.get(0))
                    .optional()?;
                if known != Some(true) {
                    met(&connection, &sensible(std::slice::from_ref(emoji)), true)?;
                    unknown = true;
                }
            }
        }
        if unknown { self.fetch_looks().await } else { Ok(()) }
    }

    /// See that the picture of one that's about to be used is on the server and
    /// stays there for a while, and say where it is.
    pub(crate) async fn put_emoji(&self, emoji: &mut CustomEmoji) -> Result<()> {
        let id = emoji.id();
        let there: Option<(String, i64, bool)> = self
            .db()
            .query_row("SELECT blob_id, put_at, sealed IS NOT NULL FROM emojis WHERE id = ?1", params![id], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .optional()?;
        let Some((blob_id, put_at, here)) = there else { return Ok(()) };
        emoji.picture.blob_id = blob_id;
        if !here || is_still_there(put_at, crate::now_ms()) {
            return Ok(());
        }
        let sealed = self.db().query_row("SELECT sealed FROM emojis WHERE id = ?1", params![id], |row| row.get(0))?;
        match self.upload_blob(sealed).await {
            Ok(blob_id) => {
                self.db().execute(
                    "UPDATE emojis SET blob_id = ?2, put_at = ?3 WHERE id = ?1",
                    params![id, blob_id, crate::now_ms()],
                )?;
                emoji.picture.blob_id = blob_id;
                Ok(())
            }
            Err(error) if error.is_temporary() => Err(error),
            // It may still be there from before. Else they see its name.
            Err(error) => {
                tracing::warn!("an emoji's picture wasn't taken: {error}");
                Ok(())
            }
        }
    }

    /// The same before anything waits for what's to be sent.
    pub(crate) async fn put_emojis(&self, emojis: &[CustomEmoji]) -> Result<()> {
        for emoji in emojis {
            self.put_emoji(&mut emoji.clone()).await?;
        }
        Ok(())
    }

    /// Tell this account's other devices what became of one of its own.
    /// Caller holds the op lock.
    pub(crate) async fn tell_own(&self, id: &str) -> Result<()> {
        let row = self
            .db()
            .query_row(
                "SELECT o.name, e.id, e.blob_id, e.key, e.mime, o.added_at, o.changed_at, o.removed
                 FROM own_emojis o JOIN emojis e ON e.id = o.id WHERE o.id = ?1",
                params![id],
                |row| Ok((custom(row)?, row.get(5)?, row.get(6)?, row.get::<_, bool>(7)?)),
            )
            .optional()?;
        // Those that are nowhere with this one have it from the history.
        let (Some((mut emoji, added_at, changed_at, removed)), Some(conversation_id)) = (row, self.with_own_devices()?)
        else {
            return Ok(());
        };
        if !removed {
            self.put_emoji(&mut emoji).await?;
        }
        let mut told = Vec::new();
        ciborium::into_writer(&Told::Emoji { emoji, added_at, changed_at, removed }, &mut told)
            .map_err(|error| Error::Invalid(error.to_string()))?;
        let sealed = backup::encrypt(&self.inner.identity.to_bytes(), Use::Said, &self.account().user_id, &told)?;
        self.send_envelope_with(&conversation_id, &Envelope::new(Body::Own { sealed }), false, true).await.map(drop)
    }

    /// The conversation that most of this account's other devices are in, if
    /// any of them is in one.
    fn with_own_devices(&self) -> Result<Option<String>> {
        let connection = self.db();
        let provider = Provider::new(self.crypto(), &connection);
        // Rather where fewer people get something they can't do anything with.
        let conversations: Vec<String> = connection
            .prepare(
                "SELECT group_id FROM conversations WHERE state = 'active' AND merged_into IS NULL AND dm_peer IS NULL
                 ORDER BY kind != 'dm', last_activity DESC LIMIT ?1",
            )?
            .query_map(params![LOOKED_IN as i64], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let me = self.account();
        let mut most = (0, None);
        for id in conversations {
            if crate::behind::is_behind(&connection, &id)? {
                continue;
            }
            let Ok(group) = load_group(&provider, &id) else { continue };
            if !group.is_active() {
                continue;
            }
            let mine = |(user, device): &(String, String)| *user == me.user_id && *device != me.device_id;
            let others = group.members().filter_map(|member| sender_of(&member.credential)).filter(mine).count();
            if others > most.0 {
                most = (others, Some(id));
            }
        }
        Ok(most.1)
    }

    /// Another of this account's devices said something to the others.
    pub(crate) fn hear_own(&self, connection: &Connection, sealed: &[u8], events: &mut Vec<Event>) -> Result<()> {
        let told = backup::decrypt(&self.inner.identity.to_bytes(), Use::Said, &self.account().user_id, sealed)?;
        let told: Told = ciborium::from_reader(told.as_slice()).map_err(|error| Error::Invalid(error.to_string()))?;
        let Told::Emoji { emoji, added_at, changed_at, removed } = told else { return Ok(()) };
        met(connection, std::slice::from_ref(&emoji), false)?;
        let row = OwnRow { id: emoji.id(), name: emoji.name, added_at, changed_at, removed };
        if merge(connection, &row)? {
            events.push(Event::OwnEmojisChanged);
        }
        Ok(())
    }
}

/// Of an emoji that somebody made, as opposed to an emoji itself.
fn is_id(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|letter| letter.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn emoji(name: &str, number: u8) -> CustomEmoji {
        let picture = Picture {
            blob_id: format!("b{number}"),
            key: vec![number; 32],
            sha256: vec![number; 32],
            mime: "image/png".into(),
        };
        CustomEmoji { name: name.into(), picture }
    }

    fn database(folder: &tempfile::TempDir, name: &str) -> Connection {
        crate::store::open(&folder.path().join(name), &[7; 32]).unwrap()
    }

    fn names(connection: &Connection) -> Vec<String> {
        own(connection).unwrap().into_iter().map(|emoji| emoji.name).collect()
    }

    /// One that's here, with its picture.
    fn have(connection: &Connection, emoji: &CustomEmoji) {
        note(connection, &emoji.id(), &emoji.picture, 1).unwrap();
        connection.execute("UPDATE emojis SET sealed = x'0102' WHERE id = ?1", params![emoji.id()]).unwrap();
    }

    fn waits(connection: &Connection, emoji: &CustomEmoji) -> bool {
        todo::is_there(connection, Task::Emoji, "", &emoji.id()).unwrap()
    }

    #[test]
    fn a_name_can_stand_between_colons() {
        for (written, name) in [("toast", "toast"), (" :Big_Toast: ", "big_toast"), ("a1", "a1"), ("8ball", "8ball")] {
            assert_eq!(checked_name(written).unwrap(), name);
        }
        let long = "a".repeat(33);
        for written in ["", "a", "10", "30_45", "_toast", "toast_", "big toast", "töst", "to:st", &long] {
            assert!(checked_name(written).is_err(), "{written:?}");
        }
        assert_eq!(name_letters("Big Toast-2!"), "big_toast_2");
        assert_eq!(name_letters("Crème Brûlée"), "creme_brulee");
        assert_eq!(name_letters("тост"), "");
        assert_eq!(name_letters(&long).len(), 32);
    }

    #[test]
    fn a_name_thats_written_out_becomes_its_emoji() {
        let own = [emoji("fire", 1)];
        assert_eq!(in_place("so good :tada:", &own), Some(("🎉", 6)));
        assert_eq!(in_place(":TADA:", &own), Some(("🎉", 6)));
        // Somebody's own is what's meant then.
        assert_eq!(in_place(":fire:", &[]), Some(("🔥", 6)));
        assert_eq!(in_place(":fire:", &own), None);
        assert_eq!(in_place(":Fire:", &own), None);
        for text in ["", ":tada", ":tada: ", ":notone:", "at 10:tada:", "::"] {
            assert_eq!(in_place(text, &own), None, "{text}");
        }
    }

    #[test]
    fn it_says_what_a_name_means_while_its_written() {
        let own = [emoji("toast", 1), emoji("crab", 2)];
        let says = |name: &str, id: Option<&str>| {
            let Naming { says, bad, fine } = naming(name, &own, id);
            (says, bad, fine)
        };
        let use_it = |name: &str| format!("Write :{name}: in any chat to use it.");
        assert_eq!(says("big_toast", None), (use_it("big_toast"), false, true));
        // Somebody's own is what's meant from then on.
        assert_eq!(says("duck", None), ("Write :duck: in any chat to use it, in place of 🦆.".into(), false, true));
        assert_eq!(says("toast", None), ("You have one called toast already.".into(), true, false));
        // It can keep its own name, which changes nothing, but not get another's.
        let toast = own[0].id();
        assert_eq!(says("toast", Some(&toast)), (use_it("toast"), false, false));
        assert_eq!(says("crab", Some(&toast)), ("You have one called crab already.".into(), true, false));
        assert_eq!(says("bread_slice", Some(&toast)), (use_it("bread_slice"), false, true));
        // What isn't finished isn't wrong yet.
        for (name, why) in
            [("", "Give it"), ("t", "at least 2"), ("30", "one letter"), ("big_", "underscore"), ("Big", "only")]
        {
            let (says, bad, fine) = says(name, None);
            assert!(says.contains(why) && !bad && !fine, "{name}: {says}");
        }
    }

    #[test]
    fn there_can_only_be_so_many() {
        let numbered = |number: usize| {
            let mut one = emoji(&format!("a{number}"), 0);
            one.picture.sha256[..2].copy_from_slice(&(number as u16).to_be_bytes());
            one
        };
        let all: Vec<_> = (0..MOST).map(numbered).collect();
        for name in ["", "big_toast"] {
            assert_eq!(naming(name, &all, None), Naming { says: is_full(), bad: true, fine: false });
        }
        assert!(naming("big_toast", &all, Some(&all[7].id())).fine);
        assert!(naming("big_toast", &all[1..], None).fine);
    }

    #[test]
    fn a_files_name_says_whats_in_it_or_nothing() {
        for (file, name) in [
            ("toast.png", "toast"),
            ("party-parrot.gif", "party_parrot"),
            ("Dancing Crab (1).gif", "dancing_crab"),
            ("tenor-cat-jam-2831.gif", "cat_jam"),
            ("IMG_2831.HEIC", ""),
            ("Screenshot 2026-12-30 at 10.30.45 AM.png", ""),
            ("toast copy 2.png", "toast"),
            ("8f3a21c0.webp", ""),
            ("x.png", ""),
            ("", ""),
        ] {
            assert_eq!(name_of_file(file), name, "{file}");
        }
    }

    #[test]
    fn only_those_that_can_be_some_are_kept() {
        let broken = |change: &dyn Fn(&mut CustomEmoji)| {
            let mut emoji = emoji("fine", 1);
            change(&mut emoji);
            sensible(&[emoji])
        };
        assert_eq!(broken(&|_| {}).len(), 1);
        for change in [
            &(|emoji: &mut CustomEmoji| emoji.name = "10".into()) as &dyn Fn(&mut CustomEmoji),
            &|emoji| emoji.name = "Fine".into(),
            &|emoji| emoji.picture.blob_id.clear(),
            &|emoji| emoji.picture.blob_id = "../users".into(),
            &|emoji| emoji.picture.key.clear(),
            &|emoji| emoji.picture.sha256.truncate(31),
            &|emoji| emoji.picture.mime = "a".repeat(64),
        ] {
            assert_eq!(broken(change), []);
        }
        // The first of two with one name, and not too many.
        assert_eq!(sensible(&[emoji("aa", 1), emoji("aa", 2)]), [emoji("aa", 1)]);
        let many: Vec<_> = (0..60).map(|number| emoji(&format!("a{number}"), number)).collect();
        assert_eq!(sensible(&many).len(), MOST_IN_ONE);
    }

    #[test]
    fn those_named_in_a_text_are_found() {
        let known = [emoji("toast", 1), emoji("crab", 2), emoji("toast", 3)];
        assert_eq!(in_text("a :crab: on :TOAST: :crab:", &known), [emoji("crab", 2), emoji("toast", 1)]);
        assert_eq!(in_text("no crab, :fire:, 10:30:45, toast:", &known), []);
        let known: Vec<_> = (0..60).map(|number| emoji(&format!("a{number}"), number)).collect();
        let text: String = known.iter().map(|emoji| format!(":{}:", emoji.name)).collect();
        assert_eq!(in_text(&text, &known).len(), MOST_IN_ONE);
    }

    #[test]
    fn a_reaction_is_an_emoji_or_one_that_somebody_made() {
        assert_eq!(Sign::heard("👍", None), Some(Sign { emoji: "👍".into(), custom: None }));
        assert_eq!(Sign::heard("", None), None);
        assert_eq!(Sign::heard("not one emoji", None), None);
        let toast = Sign::heard(":toa:", Some(&emoji("toast", 1))).unwrap();
        assert_eq!(toast.emoji, ":toast:");
        // One that can't be, or from a later version: what an app from before
        // shows.
        let broken = Sign::heard(":toa:", Some(&emoji("Toast!", 1))).unwrap();
        assert_eq!(broken, Sign { emoji: ":toa:".into(), custom: None });
        // The same picture is the same one, whatever it's called.
        assert!(toast.is(":bread:", Some(&emoji("bread", 1))));
        assert!(!toast.is(":toast:", Some(&emoji("toast", 2))));
        assert!(!toast.is(":toast:", None));
        assert!(!Sign::heard("👍", None).unwrap().is("👎", None));
        let Body::Reaction { emoji, custom, .. } =
            Sign::custom(super::tests::emoji("a_very_long_name_for_one", 1)).body("m".into(), false)
        else {
            panic!()
        };
        // As much as apps from before take.
        assert_eq!(emoji, ":a_very_l:");
        assert!(valid_reaction(&emoji) && custom.is_some());
    }

    #[test]
    fn those_used_last_come_first() {
        let folder = tempfile::tempdir().unwrap();
        let connection = database(&folder, "db");
        used(&connection, ["👍", "🎉", "👍"]).unwrap();
        assert_eq!(used_last(&connection).unwrap(), ["👍", "🎉"]);
        used(&connection, []).unwrap();
        used(&connection, ["🎉"]).unwrap();
        assert_eq!(used_last(&connection).unwrap(), ["🎉", "👍"]);
        // In something larger that isn't kept.
        {
            let transaction = connection.unchecked_transaction().unwrap();
            used(&transaction, ["🔥"]).unwrap();
            assert_eq!(used_last(&transaction).unwrap()[0], "🔥");
        }
        assert_eq!(used_last(&connection).unwrap(), ["🎉", "👍"]);
        // As often as one is there, it's one.
        used(&connection, ["🔥"].into_iter().chain([":a:"; 100])).unwrap();
        assert_eq!(used_last(&connection).unwrap()[..3], [":a:", "🔥", "🎉"]);
        let many: Vec<String> = (0..100).map(|number| number.to_string()).collect();
        used(&connection, many.iter().map(String::as_str)).unwrap();
        let last = used_last(&connection).unwrap();
        assert_eq!((last.len(), last[0].as_str(), last[USED - 1].as_str()), (USED, "99", "40"));
    }

    #[test]
    fn a_name_is_one_emoji() {
        let folder = tempfile::tempdir().unwrap();
        let connection = database(&folder, "db");
        let (toast, crab) = (emoji("toast", 1), emoji("crab", 2));
        have(&connection, &toast);
        have(&connection, &crab);
        keep(&connection, &toast.id(), "toast").unwrap();
        keep(&connection, &crab.id(), "crab").unwrap();
        let taken = keep(&connection, &crab.id(), "toast").unwrap_err();
        assert_eq!(taken.to_string(), "You have one called toast already.");
        // Called something else, the first name is free again.
        keep(&connection, &toast.id(), "bread").unwrap();
        keep(&connection, &crab.id(), "toast").unwrap();
        let mut now = names(&connection);
        now.sort();
        assert_eq!(now, ["bread", "toast"]);
        assert!(todo::is_there(&connection, Task::Own, "", &crab.id()).unwrap());
        // Taken away, its name is free, and it can come back, as the newest.
        connection.execute("UPDATE own_emojis SET added_at = 1", []).unwrap();
        connection.execute("UPDATE own_emojis SET removed = 1 WHERE id = ?1", params![toast.id()]).unwrap();
        keep(&connection, &crab.id(), "bread").unwrap();
        assert_eq!(names(&connection), ["bread"]);
        keep(&connection, &toast.id(), "toast").unwrap();
        assert_eq!(names(&connection), ["toast", "bread"]);
        // Another name doesn't make it any newer.
        keep(&connection, &crab.id(), "crab").unwrap();
        assert_eq!(names(&connection), ["toast", "crab"]);
    }

    #[test]
    fn where_it_is_now_counts_until_its_here() {
        let folder = tempfile::tempdir().unwrap();
        let connection = database(&folder, "db");
        let mut toast = emoji("toast", 1);
        let blob = |connection: &Connection| -> (String, u8, bool) {
            let row = |row: &Row| Ok((row.get(0)?, row.get::<_, Vec<u8>>(1)?[0], row.get(2)?));
            connection.query_row("SELECT blob_id, key, gone FROM emojis", [], row).unwrap()
        };
        let nobody_waits = |connection: &Connection| connection.execute("DELETE FROM todo", []).unwrap();
        met(&connection, &[toast.clone()], false).unwrap();
        assert!(!waits(&connection, &toast));
        met(&connection, &[toast.clone()], true).unwrap();
        assert!(waits(&connection, &toast));
        // It couldn't be had there: not tried again, unless it's elsewhere.
        connection.execute("UPDATE emojis SET gone = 1", []).unwrap();
        nobody_waits(&connection);
        met(&connection, &[toast.clone()], true).unwrap();
        assert!(!waits(&connection, &toast));
        assert_eq!(blob(&connection), ("b1".into(), 1, true));
        // Whoever said so may only have been wrong about its key.
        toast.picture.key = vec![2; 32];
        met(&connection, &[toast.clone()], true).unwrap();
        assert!(waits(&connection, &toast));
        assert_eq!(blob(&connection), ("b1".into(), 2, false));
        connection.execute("UPDATE emojis SET gone = 1", []).unwrap();
        nobody_waits(&connection);
        toast.picture.blob_id = "b2".into();
        met(&connection, &[toast.clone()], true).unwrap();
        assert!(waits(&connection, &toast));
        assert_eq!(blob(&connection), ("b2".into(), 2, false));
        // Once it's here nobody can say it's somewhere else.
        have(&connection, &toast);
        nobody_waits(&connection);
        (toast.picture.blob_id, toast.picture.key) = ("b3".into(), vec![3; 32]);
        met(&connection, &[toast.clone()], true).unwrap();
        assert!(!waits(&connection, &toast));
        assert_eq!(blob(&connection), ("b2".into(), 2, false));
    }

    #[test]
    fn the_last_time_it_was_seen_counts() {
        let folder = tempfile::tempdir().unwrap();
        let connection = database(&folder, "db");
        let toast = emoji("toast", 1);
        for (at, last) in [(5, 5), (3, 5), (9, 9)] {
            note(&connection, &toast.id(), &toast.picture, at).unwrap();
            let seen: i64 = connection.query_row("SELECT seen_at FROM emojis", [], |row| row.get(0)).unwrap();
            assert_eq!(seen, last);
        }
    }

    #[test]
    fn its_put_there_again_after_a_while() {
        const HOUR: i64 = 60 * 60 * 1000;
        let now = 1_800_000_000_000;
        assert!([0, 1, HOUR, 71 * HOUR].iter().all(|ago| is_still_there(now - ago, now)));
        // Never, too long ago, or before the clock was put back.
        assert!([0, now - 72 * HOUR, now - 700 * HOUR, now + HOUR].iter().all(|put_at| !is_still_there(*put_at, now)));
    }

    #[test]
    fn another_device_gets_them_with_the_history() {
        let folder = tempfile::tempdir().unwrap();
        let (phone, laptop) = (database(&folder, "phone"), database(&folder, "laptop"));
        let (toast, crab, hat) = (emoji("toast", 1), emoji("crab", 2), emoji("hat", 3));
        for emoji in [&toast, &crab, &hat] {
            have(&phone, emoji);
        }
        keep(&phone, &toast.id(), "toast").unwrap();
        keep(&phone, &crab.id(), "crab").unwrap();
        let move_over = |from: &Connection, to: &Connection| {
            let (known, own) = pack(from, None).unwrap();
            // As it's sent.
            let mut bytes = Vec::new();
            ciborium::into_writer(&(known, own), &mut bytes).unwrap();
            let (known, own): (Vec<KnownRow>, Vec<OwnRow>) = ciborium::from_reader(bytes.as_slice()).unwrap();
            unpack(to, &known, &own).unwrap()
        };
        assert!(move_over(&phone, &laptop));
        assert!(!move_over(&phone, &laptop));
        assert_eq!(names(&laptop), names(&phone));
        let here = |connection: &Connection| -> usize {
            connection.query_row("SELECT COUNT(*) FROM emojis WHERE sealed = x'0102'", [], |row| row.get(0)).unwrap()
        };
        // Somebody else's too.
        assert_eq!(here(&laptop), 3);
        // Whoever changed one last is right, in either direction.
        keep(&laptop, &toast.id(), "bread").unwrap();
        phone
            .execute("UPDATE own_emojis SET removed = 1, changed_at = changed_at + 5 WHERE id = ?1", params![crab.id()])
            .unwrap();
        assert!(move_over(&phone, &laptop));
        assert!(move_over(&laptop, &phone));
        assert_eq!(names(&phone), ["bread"]);
        assert_eq!(names(&laptop), ["bread"]);
    }

    #[test]
    fn a_history_has_room_for_some_pictures_only() {
        let folder = tempfile::tempdir().unwrap();
        let (phone, laptop) = (database(&folder, "phone"), database(&folder, "laptop"));
        for number in 0..6 {
            let emoji = emoji(&format!("a{number}"), number);
            have(&phone, &emoji);
            let (big, seen) = (OTHERS_IN_HISTORY / 4 + 1, i64::from(number));
            phone
                .execute(
                    "UPDATE emojis SET sealed = zeroblob(?2), seen_at = ?3 WHERE id = ?1",
                    params![emoji.id(), big as i64, seen],
                )
                .unwrap();
        }
        // The account's own don't take that room away.
        keep(&phone, &emoji("a0", 0).id(), "a0").unwrap();
        let (known, own) = pack(&phone, None).unwrap();
        let with: Vec<i64> = known.iter().filter(|row| !row.sealed.is_empty()).map(|row| row.seen_at).collect();
        assert_eq!(with, [5, 4, 3, 0]);
        // Those without are fetched if they're the account's own.
        let mut without = known;
        without.iter_mut().for_each(|row| row.sealed.clear());
        unpack(&laptop, &without, &own).unwrap();
        assert!(waits(&laptop, &emoji("a0", 0)) && !waits(&laptop, &emoji("a5", 5)));
        // Not one that was taken away, nor is one kept that nobody could write.
        let row = |number: u8, name: &str, removed: bool| {
            let id = emoji("", number).id();
            OwnRow { id, name: name.into(), added_at: 1, changed_at: 1, removed }
        };
        assert!(unpack(&laptop, &[], &[row(4, "a4", true), row(3, "a:3", false)]).unwrap());
        assert!(!waits(&laptop, &emoji("a4", 4)) && !waits(&laptop, &emoji("a3", 3)));
        assert_eq!(names(&laptop), ["a0"]);
    }
}
