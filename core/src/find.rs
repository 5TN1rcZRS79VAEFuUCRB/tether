//! Finding things again: messages by their words, a conversation's photos,
//! files and links, and how far back a message is. All of it on this device:
//! the server couldn't search if it wanted to.

use std::{collections::HashSet, ops::Range};

use rusqlite::{OptionalExtension, params};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::{
    Client, MessageBody,
    error::Result,
    views::{Hit, Message, Piece, SharedKind, SharedLink},
};

/// Looked through at once, so that the rest of the app gets its turn.
const CHUNK: usize = 1000;
/// A search result shows about this much of its message.
const SNIPPET: usize = 160;
/// So much of it before the first word that was found.
const LEAD: usize = 32;

/// Which messages have a file, and which could have a link: word for word as
/// in the indexes in store.rs, or SQLite reads the whole conversation instead.
const HAS_FILE: &str = r#"deleted = 0 AND substr(body, 1, 20) = '{"type":"attachment"'"#;
const HAS_LINK: &str = r#"deleted = 0 AND substr(body, 1, 14) = '{"type":"text"' AND instr(body, '://') > 0"#;

/// A text to search in: without case or accents, and where in the text each
/// of the characters came from.
fn folded(text: &str) -> Vec<(char, usize)> {
    let mut characters = Vec::with_capacity(text.len());
    for (at, character) in text.char_indices() {
        if character.is_ascii() {
            characters.push((character.to_ascii_lowercase(), at));
        } else {
            let parts = character.nfkd().filter(|part| !is_combining_mark(*part)).flat_map(char::to_lowercase);
            characters.extend(parts.map(|part| (part, at)));
        }
    }
    characters
}

/// Something to look for: a word, or a part of one.
struct Word {
    characters: Vec<char>,
    text: String,
}

/// The words of what someone is looking for.
fn words(query: &str) -> Vec<Word> {
    query
        .split_whitespace()
        .map(|word| folded(word).into_iter().map(|(character, _)| character).collect::<Vec<_>>())
        .filter(|word| !word.is_empty())
        .map(|characters| Word { text: characters.iter().collect(), characters })
        .collect()
}

/// Where the words are in a text, in bytes and in order. Nothing unless all
/// of them are.
fn find(text: &str, words: &[Word]) -> Option<Vec<Range<usize>>> {
    let mut found: Vec<Range<usize>> = Vec::new();
    if text.is_ascii() {
        // Every character is where it was, so there's no need to go through
        // them one by one.
        let lower = text.to_ascii_lowercase();
        for word in words {
            let mut at = lower.find(&word.text)?;
            loop {
                found.push(at..at + word.text.len());
                let Some(next) = lower[at + 1..].find(&word.text) else { break };
                at += 1 + next;
            }
        }
    } else {
        let characters = folded(text);
        for word in words {
            let before = found.len();
            for (start, part) in characters.windows(word.characters.len()).enumerate() {
                if part.iter().map(|(character, _)| character).eq(&word.characters) {
                    let last = part[part.len() - 1].1;
                    let end = last + text[last..].chars().next().map_or(0, char::len_utf8);
                    found.push(characters[start].1..end);
                }
            }
            if found.len() == before {
                return None;
            }
        }
    }
    found.sort_by_key(|range| (range.start, range.end));
    // Overlapping ones as one.
    let mut joined: Vec<Range<usize>> = Vec::new();
    for range in found {
        match joined.last_mut() {
            Some(last) if range.start < last.end => last.end = last.end.max(range.end),
            _ => joined.push(range),
        }
    }
    Some(joined)
}

/// The part of a text around the first word that was found.
fn snippet(text: &str, found: &[Range<usize>]) -> Vec<Piece> {
    let first = found.first().map_or(0, |range| range.start);
    // From the start of a word, if there's one close by.
    let mut start = text[..first].char_indices().rev().nth(LEAD).map_or(0, |(at, _)| at);
    if start > 0 {
        let space = text[start..first].char_indices().find(|(_, character)| character.is_whitespace());
        start += space.map_or(0, |(at, space)| at + space.len_utf8());
    }
    let end = text[start..].char_indices().nth(SNIPPET).map_or(text.len(), |(at, _)| start + at);
    let mut pieces: Vec<Piece> = Vec::new();
    let mut push = |part: &str, hit: bool| {
        // One line of it.
        let text: String =
            part.chars().map(|character| if character.is_whitespace() { ' ' } else { character }).collect();
        if !text.is_empty() {
            pieces.push(Piece { text, hit });
        }
    };
    if start > 0 {
        push("…", false);
    }
    let mut at = start;
    for range in found.iter().filter(|range| range.start >= start && range.end <= end) {
        push(&text[at..range.start], false);
        push(&text[range.clone()], true);
        at = range.end;
    }
    push(&text[at..end], false);
    if end < text.len() {
        push("…", false);
    }
    pieces
}

/// What a message, as it's stored, is found by.
fn texts(stored: &str) -> Vec<String> {
    let plain = crate::markup::plain;
    if let Some(text) = simple_text(stored) {
        return vec![plain(text)];
    }
    match serde_json::from_str(stored) {
        Ok(MessageBody::Text { text, .. }) => vec![plain(&text)],
        Ok(MessageBody::Attachment(file)) => {
            let caption = file.caption.as_deref().map(plain);
            caption.into_iter().chain((!file.voice).then_some(file.name)).collect()
        }
        _ => Vec::new(),
    }
}

/// The text of a stored text message, if it can be read off as it is: most
/// can, and it's much faster than taking the whole message apart.
fn simple_text(stored: &str) -> Option<&str> {
    let text = stored.strip_prefix(r#"{"type":"text","text":""#)?;
    let end = text.find(['"', '\\'])?;
    text[end..].starts_with('"').then(|| &text[..end])
}

impl Client {
    /// Messages with all of these words (or parts of words) in them, the
    /// newest first; in one conversation, or in all of them.
    pub fn search(&self, query: &str, conversation_id: Option<&str>, limit: usize) -> Result<Vec<Hit>> {
        let words = words(query);
        if words.is_empty() {
            return Ok(Vec::new());
        }
        // Only the ones there are to open: nobody's that's blocked.
        let conversations: HashSet<String> = match conversation_id {
            Some(id) => [id.to_owned()].into(),
            None => self.conversations()?.into_iter().map(|conversation| conversation.id).collect(),
        };
        let which = if conversation_id.is_some() { "group_id = ?1" } else { "?1 IS NULL" };
        let page = format!(
            "SELECT received_at, rowid, group_id, id, body FROM messages
             WHERE {which} AND deleted = 0 AND (received_at, rowid) < (?2, ?3)
             ORDER BY received_at DESC, rowid DESC LIMIT {CHUNK}"
        );
        let mut hits = Vec::new();
        let mut before = Some((i64::MAX, i64::MAX));
        while let Some((time, row)) = before.take() {
            let mut found: Vec<(String, String, Vec<Piece>)> = Vec::new();
            {
                let connection = self.db();
                let mut statement = connection.prepare_cached(&page)?;
                let mut rows = statement.query(params![conversation_id, time, row])?;
                let mut read = 0;
                while let Some(row) = rows.next()? {
                    read += 1;
                    if read == CHUNK {
                        before = Some((row.get(0)?, row.get(1)?));
                    }
                    let conversation = row.get_ref(2)?.as_str().map_err(rusqlite::Error::from)?;
                    if !conversations.contains(conversation) {
                        continue;
                    }
                    let shown = texts(row.get_ref(4)?.as_str().map_err(rusqlite::Error::from)?)
                        .iter()
                        .find_map(|text| Some(snippet(text, &find(text, &words)?)));
                    if let Some(shown) = shown {
                        found.push((conversation.to_owned(), row.get(3)?, shown));
                        if hits.len() + found.len() == limit {
                            before = None;
                            break;
                        }
                    }
                }
            }
            for (conversation, id, snippet) in found {
                if let Some(message) = self.message(&conversation, &id)? {
                    hits.push(Hit { message, snippet });
                }
            }
        }
        Ok(hits)
    }

    /// One message, if it's here.
    pub fn message(&self, conversation_id: &str, message_id: &str) -> Result<Option<Message>> {
        let found = self.stored(conversation_id, "id = ?2 LIMIT 1", params![conversation_id, message_id])?;
        Ok(found.into_iter().next())
    }

    /// How many messages there are from this one to the newest: what to
    /// load to show it.
    pub fn depth(&self, conversation_id: &str, message_id: &str) -> Result<Option<u32>> {
        Ok(self
            .db()
            .query_row(
                "SELECT (SELECT count(*) FROM messages newer WHERE newer.group_id = ?1 AND newer.received_at >= m.received_at)
                 FROM messages m WHERE m.group_id = ?1 AND m.id = ?2",
                params![conversation_id, message_id],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// The oldest message you haven't read, if any: where you left off.
    pub fn first_unread(&self, conversation_id: &str) -> Result<Option<String>> {
        let me = self.account().user_id.clone();
        // Your own (from another device) may be among them.
        Ok(self
            .db()
            .query_row(
                &format!(
                    "SELECT m.id FROM messages m, conversations c
                     WHERE c.group_id = ?1 AND c.unread > 0 AND m.group_id = ?1 AND {}
                     ORDER BY m.received_at DESC
                     LIMIT 1 OFFSET (SELECT MAX(unread - 1, 0) FROM conversations WHERE group_id = ?1)",
                    crate::sync::to_read("m", "?2")
                ),
                params![conversation_id, me],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// A conversation's photos and videos, or its other files: the newest
    /// first, `limit` of them, from before `before` when given.
    pub fn shared(
        &self,
        conversation_id: &str,
        kind: SharedKind,
        before: Option<i64>,
        limit: u32,
    ) -> Result<Vec<Message>> {
        let seen = "(json_extract(body, '$.mime') LIKE 'image/%' OR json_extract(body, '$.mime') LIKE 'video/%')";
        let which = match kind {
            SharedKind::Media => seen.to_owned(),
            SharedKind::Files => format!("NOT {seen} AND json_extract(body, '$.voice') IS NOT 1"),
        };
        self.stored(
            conversation_id,
            &format!("{HAS_FILE} AND {which} AND received_at < ?2 ORDER BY received_at DESC LIMIT ?3"),
            params![conversation_id, before.unwrap_or(i64::MAX), limit],
        )
    }

    /// The links in a conversation, like `shared`; `limit` messages of them.
    pub fn shared_links(&self, conversation_id: &str, before: Option<i64>, limit: u32) -> Result<Vec<SharedLink>> {
        let messages = self.stored(
            conversation_id,
            &format!(
                "{HAS_LINK} AND (body LIKE '%http://%' OR body LIKE '%https://%')
                 AND received_at < ?2 ORDER BY received_at DESC LIMIT ?3"
            ),
            params![conversation_id, before.unwrap_or(i64::MAX), limit],
        )?;
        let mut found = Vec::new();
        for message in messages {
            let MessageBody::Text { text, link: preview, .. } = &message.body else { continue };
            for range in crate::links(text) {
                let url = text[range].to_owned();
                let title =
                    preview.as_ref().filter(|preview| preview.url == url).and_then(|preview| preview.title.clone());
                if !found.iter().any(|link: &SharedLink| link.message.id == message.id && link.url == url) {
                    found.push(SharedLink { message: message.clone(), url, title });
                }
            }
        }
        Ok(found)
    }

    /// Send messages on to another conversation, as your own.
    pub async fn forward(&self, conversation_id: &str, message_ids: &[String], to: &str) -> Result<()> {
        let mut messages = Vec::new();
        for id in message_ids {
            messages.extend(self.message(conversation_id, id)?);
        }
        let files = messages.iter().filter(|message| matches!(message.body, MessageBody::Attachment(_))).count() as u32;
        let album = (files > 1).then(|| uuid::Uuid::new_v4().simple().to_string());
        let mut index = 0;
        for message in messages {
            match message.body {
                MessageBody::Text { text, emojis, .. } => {
                    self.send_text_with(&emojis, None, to, &text, None).await?;
                }
                MessageBody::Attachment(file) => {
                    let album = album.clone().map(|id| crate::Album { id, index, count: files });
                    index += 1;
                    self.send_again(to, file, album).await?;
                }
                _ => {}
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str, query: &str) -> Option<String> {
        let found = find(text, &words(query))?;
        Some(
            snippet(text, &found)
                .into_iter()
                .map(|piece| if piece.hit { format!("[{}]", piece.text) } else { piece.text })
                .collect(),
        )
    }

    #[test]
    fn words_are_found_whatever_their_case_and_accents() {
        assert_eq!(shown("See you at the Café", "cafe").as_deref(), Some("See you at the [Café]"));
        assert_eq!(shown("Über die Brücke", "BRUCKE uber").as_deref(), Some("[Über] die [Brücke]"));
        assert_eq!(shown("the ridge above the lake", "lake ridge").as_deref(), Some("the [ridge] above the [lake]"));
        assert_eq!(shown("ПРИВЕТ всем", "привет").as_deref(), Some("[ПРИВЕТ] всем"));
        assert_eq!(shown("two\nlines here", "lines").as_deref(), Some("two [lines] here"));
        assert_eq!(shown("aaa", "aa").as_deref(), Some("[aaa]"));
        // İ becomes two characters, a ligature several.
        assert_eq!(shown("İstanbul ﬁne", "istanbul fine").as_deref(), Some("[İstanbul] [ﬁne]"));
        assert_eq!(shown("nothing like it", "cafe"), None);
        assert_eq!(shown("only one of them", "one two"), None);
        assert!(words("  \u{301} ").is_empty());
    }

    #[test]
    fn a_stored_text_is_read_off_only_if_it_is_simple() {
        let stored = |text: &str| {
            let (text, reply_to) = (text.into(), Some("1".into()));
            serde_json::to_string(&MessageBody::Text { text, reply_to, link: None, emojis: Vec::new() }).unwrap()
        };
        for text in ["", "hello", "{}", "Ünïcödé 🎉", "a, b: c"] {
            assert_eq!(simple_text(&stored(text)), Some(text));
        }
        for text in ["two\nlines", "\"said\"", "C:\\", "ends in \"", "\u{1}"] {
            assert_eq!(simple_text(&stored(text)), None, "{text:?}");
            assert_eq!(texts(&stored(text)), [text]);
        }
        assert_eq!(simple_text(r#"{"type":"notice","text":"Left"}"#), None);
        assert!(texts("not a message").is_empty());
    }

    #[test]
    fn files_and_links_are_found_without_reading_everything() {
        let dir = tempfile::tempdir().unwrap();
        let connection = crate::store::open(&dir.path().join("tether.db"), &[1; 32]).unwrap();
        for (which, index) in [(HAS_FILE, "messages_files"), (HAS_LINK, "messages_links")] {
            let plan: String = connection
                .query_row(
                    &format!(
                        "EXPLAIN QUERY PLAN SELECT id FROM messages WHERE group_id = ?1 AND {which}
                         AND received_at < ?2 ORDER BY received_at DESC LIMIT ?3"
                    ),
                    params!["", 1, 1],
                    |row| row.get(3),
                )
                .unwrap();
            assert!(plan.contains(index), "{plan}");
        }
    }

    #[test]
    fn long_messages_are_cut_around_the_word() {
        let long = format!("{}the needle in it{}", "some hay and ".repeat(40), " and more hay".repeat(40));
        let shown = shown(&long, "needle").unwrap();
        assert!(shown.starts_with("…") && shown.ends_with('…'), "{shown}");
        assert!(shown.contains("the [needle] in it"), "{shown}");
        assert!(shown.chars().count() < SNIPPET + 10, "{shown}");
        // Without spaces, too, and not in the middle of a character.
        let packed = format!("{}針{}", "草".repeat(400), "草".repeat(400));
        assert!(super::tests::shown(&packed, "針").unwrap().contains("草[針]草"));
    }

    /// The one that keeps words together, and the one of Chinese and Japanese.
    #[test]
    fn wide_spaces_are_spaces_too() {
        let long = format!("{}the needle", "some hay and ".repeat(40));
        let usual = shown(&long, "needle").unwrap();
        for space in ["\u{a0}", "\u{202f}", "\u{3000}"] {
            assert_eq!(shown(&long.replace(' ', space), "needle").unwrap(), usual, "{space:?}");
        }
    }
}
