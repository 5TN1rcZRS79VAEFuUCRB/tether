//! Link previews. The device that sends a link looks at the page and sends
//! what it found along, encrypted like everything else: the people who get
//! the message never contact the site, and the Tether server never learns
//! what was linked.
//!
//! Only https pages on the public internet are looked at, so sending a link
//! can't reach into the sender's own network.

use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    ops::Range,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use reqwest::{
    Url,
    dns::{Addrs, Name, Resolve, Resolving},
    header::CONTENT_TYPE,
};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{
    Client,
    error::{Error, Result},
    payload::{Body, LONGEST_ABOUT, LONGEST_SITE, LONGEST_TITLE, LinkPreview},
    todo::{self, Task},
    views::{Event, MessageBody},
};

/// Some pages (YouTube's) keep their details most of a megabyte in.
const MAX_PAGE: usize = 2 * 1024 * 1024;
const MAX_PICTURE: usize = 5 * 1024 * 1024;
const MAX_VIDEO: usize = 20 * 1024 * 1024;
/// For all of it: the page, then its picture.
const TIMEOUT: Duration = Duration::from_secs(45);

/// Where the web links in a text are, in bytes.
pub fn links(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = next_link(text, from) {
        let rest = &text[start..];
        let end = rest
            .find(|character: char| character.is_whitespace() || matches!(character, '<' | '>' | '"' | '`'))
            .unwrap_or(rest.len());
        let link = trim_link(&rest[..end]);
        from = start + end.max(1);
        if Url::parse(link).is_ok_and(|url| url.host_str().is_some_and(|host| !host.is_empty())) {
            found.push(start..start + link.len());
        }
    }
    found
}

fn next_link(text: &str, from: usize) -> Option<usize> {
    text[from..].char_indices().map(|(at, _)| from + at).find(|&at| {
        let starts = |scheme: &str| {
            text.as_bytes()[at..].get(..scheme.len()).is_some_and(|start| start.eq_ignore_ascii_case(scheme.as_bytes()))
        };
        (starts("https://") || starts("http://")) && !text[..at].ends_with(|before: char| before.is_alphanumeric())
    })
}

/// Punctuation after a link belongs to the sentence, and so does a closing
/// bracket that wasn't opened inside it.
fn trim_link(mut link: &str) -> &str {
    let mut unopened = [(')', '('), (']', '[')].map(|(closes, opens)| {
        let count = |bracket: char| link.matches(bracket).count();
        (closes, count(closes).saturating_sub(count(opens)))
    });
    loop {
        let Some(last) = link.chars().next_back() else { return link };
        let extra = match unopened.iter_mut().find(|(closes, _)| *closes == last) {
            Some((_, many)) if *many > 0 => {
                *many -= 1;
                true
            }
            Some(_) => false,
            None => matches!(last, '.' | ',' | '!' | '?' | ':' | ';' | '\'' | '*' | '…' | '’' | '”'),
        };
        if !extra {
            return link;
        }
        link = &link[..link.len() - last.len_utf8()];
    }
}

/// Whether an address is on the public internet.
fn is_public(address: IpAddr) -> bool {
    let v4 = |address: Ipv4Addr| {
        let [a, b, c, _] = address.octets();
        !(address.is_private()
            || address.is_loopback()
            || address.is_link_local()
            || address.is_documentation()
            || a == 0
            || a >= 224
            || (a == 100 && (64..128).contains(&b))
            || (a == 192 && b == 0 && c == 0)
            || (a == 198 && (18..20).contains(&b)))
    };
    match address {
        IpAddr::V4(address) => v4(address),
        IpAddr::V6(address) => {
            let parts = address.segments();
            // Phone networks without IPv4 reach it through 64:ff9b::/96.
            if parts[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
                let [.., a, b, c, d] = address.octets();
                return v4(Ipv4Addr::new(a, b, c, d));
            }
            // Public addresses, minus the ones that tunnel somewhere else.
            parts[0] & 0xe000 == 0x2000
                && parts[0] != 0x2002
                && !(parts[0] == 0x2001 && (parts[1] == 0 || parts[1] == 0xdb8))
                && address != Ipv6Addr::UNSPECIFIED
        }
    }
}

/// Finds only public addresses.
struct PublicOnly;

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found: Vec<SocketAddr> =
                tokio::net::lookup_host((name.as_str(), 0)).await?.filter(|address| is_public(address.ip())).collect();
            if found.is_empty() {
                return Err("not on the public internet".into());
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

/// `local` (tests only) allows this computer's own addresses.
fn allowed(url: &Url, local: bool) -> bool {
    local || (url.scheme() == "https" && url.domain().is_some() && url.port().is_none())
}

struct Fetcher {
    http: reqwest::Client,
    local: bool,
}

/// What a link leads to.
#[derive(Debug, Default, PartialEq)]
struct Found {
    title: Option<String>,
    description: Option<String>,
    site: Option<String>,
    media: Option<Media>,
}

#[derive(Debug, PartialEq)]
struct Media {
    bytes: Vec<u8>,
    mime: &'static str,
}

impl Fetcher {
    fn new(local: bool) -> Result<Self> {
        let mut http = reqwest::Client::builder()
            // Says nothing about who's asking, or that it's Tether.
            .user_agent("Mozilla/5.0 (compatible; LinkPreview/1.0)")
            .referer(false)
            .connect_timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::custom(move |attempt| {
                if attempt.previous().len() > 5 || !allowed(attempt.url(), local) {
                    attempt.stop()
                } else {
                    attempt.follow()
                }
            }));
        if !local {
            // A proxy would do its own looking up, past the check.
            http = http.no_proxy().dns_resolver(Arc::new(PublicOnly));
        }
        Ok(Self { http: http.build()?, local })
    }

    async fn open(&self, url: Url) -> Option<reqwest::Response> {
        if !allowed(&url, self.local) {
            return None;
        }
        let response = self.http.get(url).header("Accept-Language", "en").send().await.ok()?;
        response.status().is_success().then_some(response)
    }

    async fn look(&self, url: Url) -> Option<Found> {
        let response = self.open(url).await?;
        let kind = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|kind| kind.to_str().ok())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if kind.starts_with("image/") || kind.starts_with("video/") {
            return Some(Found { media: Some(read_media(response).await?), ..Found::default() });
        }
        if !kind.starts_with("text/html") && !kind.starts_with("application/xhtml") {
            return None;
        }
        // Relative addresses on the page start from where it ended up.
        let base = response.url().clone();
        let page = read(response, MAX_PAGE, true).await?;
        let page = Page::parse(&String::from_utf8_lossy(&page));
        let mut found = Found {
            title: page
                .first(&["og:title", "twitter:title"])
                .or(page.title.as_deref())
                .and_then(|text| tidy(text, LONGEST_TITLE)),
            description: page
                .first(&["og:description", "twitter:description", "description"])
                .and_then(|text| tidy(text, LONGEST_ABOUT)),
            site: page.first(&["og:site_name"]).and_then(|text| tidy(text, LONGEST_SITE)),
            media: None,
        };
        // A short clip, such as a GIF site's, rather than its still picture.
        // Most sites' "video" is a web page with their player on it.
        let clip = page
            .first(&["og:video:secure_url", "og:video:url", "og:video"])
            .and_then(|address| base.join(address).ok())
            .filter(|address| address.path().to_ascii_lowercase().ends_with(".mp4"));
        let picture = page
            .first(&["og:image:secure_url", "og:image:url", "og:image", "twitter:image", "twitter:image:src"])
            .and_then(|address| base.join(address).ok());
        for address in [clip, picture].into_iter().flatten() {
            if let Some(response) = self.open(address).await
                && let Some(media) = read_media(response).await
            {
                found.media = Some(media);
                break;
            }
        }
        (found.title.is_some() || found.media.is_some()).then_some(found)
    }
}

/// A body of at most `limit` bytes; `part`: the beginning of a longer one will do.
async fn read(mut response: reqwest::Response, limit: usize, part: bool) -> Option<Vec<u8>> {
    if !part && response.content_length().is_some_and(|length| length > limit as u64) {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > limit {
            return part.then_some(bytes);
        }
        bytes.extend_from_slice(&chunk);
    }
    Some(bytes)
}

/// A picture or video, going by what it is rather than what the site says.
async fn read_media(response: reqwest::Response) -> Option<Media> {
    let video = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|kind| kind.to_str().ok())
        .is_some_and(|kind| kind.starts_with("video/"));
    let bytes = read(response, if video { MAX_VIDEO } else { MAX_PICTURE }, false).await?;
    let mime = media_type(&bytes)?;
    Some(Media { bytes, mime })
}

fn media_type(bytes: &[u8]) -> Option<&'static str> {
    let at = |from: usize, wanted: &[u8]| bytes.get(from..from + wanted.len()) == Some(wanted);
    Some(match () {
        _ if at(0, b"\xff\xd8\xff") => "image/jpeg",
        _ if at(0, b"\x89PNG\r\n\x1a\n") => "image/png",
        _ if at(0, b"GIF8") => "image/gif",
        _ if at(0, b"RIFF") && at(8, b"WEBP") => "image/webp",
        // Pictures in the same container as MP4.
        _ if at(4, b"ftypavif") || at(4, b"ftypheic") || at(4, b"ftypmif1") => return None,
        _ if at(4, b"ftyp") => "video/mp4",
        _ if at(0, b"\x1a\x45\xdf\xa3") => "video/webm",
        _ => return None,
    })
}

/// One line, at most `limit` characters.
fn tidy(text: &str, limit: usize) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return None;
    }
    if text.chars().count() <= limit {
        return Some(text);
    }
    Some(text.chars().take(limit - 1).collect::<String>().trim_end().to_owned() + "…")
}

/// What a page says about itself in its head.
#[derive(Default)]
struct Page {
    title: Option<String>,
    details: Vec<(String, String)>,
}

impl Page {
    /// Reads only `<title>` and `<meta>`; everything else is skipped over.
    fn parse(html: &str) -> Self {
        let mut page = Self::default();
        let mut rest = html;
        while let Some(open) = rest.find('<') {
            rest = &rest[open + 1..];
            if let Some(after) = rest.strip_prefix("!--") {
                rest = after.find("-->").map_or("", |end| &after[end + 3..]);
                continue;
            }
            let name_end = rest.find(|character: char| !character.is_ascii_alphanumeric()).unwrap_or(rest.len());
            let name = rest[..name_end].to_ascii_lowercase();
            match name.as_str() {
                "meta" => {
                    let (attributes, after) = attributes(&rest[name_end..]);
                    rest = after;
                    let get = |wanted: &str| {
                        attributes.iter().find(|(name, _)| name == wanted).map(|(_, value)| value.as_str())
                    };
                    if let (Some(key), Some(content)) = (get("property").or(get("name")), get("content"))
                        && !content.trim().is_empty()
                    {
                        page.details.push((key.to_ascii_lowercase(), content.to_owned()));
                    }
                }
                // Text that isn't markup, up to its closing tag.
                "title" | "script" | "style" | "noscript" | "svg" => {
                    let (_, inside) = attributes(&rest[name_end..]);
                    let end = find_close(inside, &name);
                    if name == "title" && page.title.is_none() {
                        page.title = Some(unescape(&inside[..end]));
                    }
                    rest = &inside[end..];
                }
                _ => {}
            }
        }
        page
    }

    fn first(&self, keys: &[&str]) -> Option<&str> {
        keys.iter().find_map(|key| self.details.iter().find(|(name, _)| name == key)).map(|(_, value)| value.as_str())
    }
}

/// Where `</name` starts, or the end.
fn find_close(text: &str, name: &str) -> usize {
    let mut from = 0;
    while let Some(at) = text[from..].find("</") {
        let start = from + at;
        let after = &text.as_bytes()[start + 2..];
        if after.get(..name.len()).is_some_and(|tag| tag.eq_ignore_ascii_case(name.as_bytes())) {
            return start;
        }
        from = start + 2;
    }
    text.len()
}

/// A tag's attributes, and what follows the tag.
fn attributes(mut rest: &str) -> (Vec<(String, String)>, &str) {
    let mut found = Vec::new();
    loop {
        rest = rest.trim_start_matches(|character: char| character.is_whitespace() || character == '/');
        if rest.is_empty() {
            return (found, rest);
        }
        if let Some(after) = rest.strip_prefix('>') {
            return (found, after);
        }
        let end = rest
            .char_indices()
            .skip(1)
            .find(|(_, character)| character.is_whitespace() || matches!(character, '=' | '>' | '/'))
            .map_or(rest.len(), |(at, _)| at);
        let name = rest[..end].to_ascii_lowercase();
        rest = rest[end..].trim_start();
        let Some(value) = rest.strip_prefix('=') else {
            found.push((name, String::new()));
            continue;
        };
        let value = value.trim_start();
        let (value, after) = match value.chars().next() {
            Some(quote @ ('"' | '\'')) => value[1..].split_once(quote).unwrap_or((&value[1..], "")),
            _ => value.split_at(
                value.find(|character: char| character.is_whitespace() || character == '>').unwrap_or(value.len()),
            ),
        };
        found.push((name, unescape(value)));
        rest = after;
    }
}

/// `&amp;` and friends.
fn unescape(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        plain.push_str(&rest[..at]);
        rest = &rest[at..];
        let known = rest.bytes().take(11).position(|byte| byte == b';').and_then(|end| {
            let character = match &rest[1..end] {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => ' ',
                "ndash" => '–',
                "mdash" => '—',
                "hellip" => '…',
                "lsquo" => '‘',
                "rsquo" => '’',
                "ldquo" => '“',
                "rdquo" => '”',
                "middot" => '·',
                "bull" => '•',
                number => {
                    let number = number.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((character, end + 1))
        });
        let (character, length) = known.unwrap_or(('&', 1));
        plain.push(character);
        rest = &rest[length..];
    }
    plain.push_str(rest);
    plain
}

/// Put a preview with the message it belongs to: one `sender` sent, with
/// that link in it.
pub(crate) fn apply_preview(
    connection: &Connection,
    conversation_id: &str,
    message_id: &str,
    sender: &str,
    preview: &LinkPreview,
) -> Result<bool> {
    let body: Option<String> = connection
        .query_row(
            "SELECT body FROM messages WHERE group_id = ?1 AND id = ?2 AND sender_user_id = ?3 AND deleted = 0",
            params![conversation_id, message_id, sender],
            |row| row.get(0),
        )
        .optional()?;
    let Some(Ok(MessageBody::Text { text, reply_to, emojis, .. })) = body.map(|body| serde_json::from_str(&body))
    else {
        return Ok(false);
    };
    if !has_link(&text, &preview.url) {
        return Ok(false);
    }
    let link = Some(Box::new(preview.clone()));
    let body = serde_json::to_string(&MessageBody::Text { text, reply_to, link, emojis })
        .map_err(|error| Error::Invalid(error.to_string()))?;
    connection.execute(
        "UPDATE messages SET body = ?3 WHERE group_id = ?1 AND id = ?2",
        params![conversation_id, message_id, body],
    )?;
    Ok(true)
}

pub(crate) fn has_link(text: &str, url: &str) -> bool {
    links(text).into_iter().any(|link| &text[link] == url)
}

impl Client {
    /// Look at the first link in a message just sent, and send what's there
    /// after it. The message itself never waits for this.
    pub(crate) fn preview_link(&self, conversation_id: &str, message_id: &str, text: &str) {
        let Some(link) = links(text).into_iter().next() else { return };
        let (url, conversation_id, message_id) =
            (text[link].to_owned(), conversation_id.to_owned(), message_id.to_owned());
        let client = self.clone();
        tokio::spawn(async move {
            match tokio::time::timeout(TIMEOUT, client.send_preview(&conversation_id, &message_id, url)).await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => tracing::info!("no preview for a link: {error}"),
                Err(_) => tracing::info!("no preview for a link: the site took too long"),
            }
        });
    }

    async fn send_preview(&self, conversation_id: &str, message_id: &str, url: String) -> Result<()> {
        let address = Url::parse(&url).map_err(|error| Error::Invalid(error.to_string()))?;
        let fetcher = Fetcher::new(self.inner.local_links.load(Ordering::Relaxed))?;
        let Some(found) = fetcher.look(address).await else { return Ok(()) };
        let media = match found.media {
            Some(Media { bytes, mime }) => {
                let name = format!("preview.{}", mime.rsplit('/').next().unwrap_or_default());
                Some(self.upload_attachment(&bytes, mime, &name).await?)
            }
            None => None,
        };
        let preview = LinkPreview { url, title: found.title, description: found.description, site: found.site, media };
        let me = self.account().user_id.clone();
        {
            let mut connection = self.db();
            let transaction = connection.transaction()?;
            // Not if it was deleted or changed in the meantime.
            if !apply_preview(&transaction, conversation_id, message_id, &me, &preview)? {
                return Ok(());
            }
            let body = Body::Preview { target: message_id.to_owned(), preview };
            todo::say(&transaction, conversation_id, message_id, body)?;
            transaction.commit()?;
        }
        self.emit(Event::MessageChanged {
            conversation_id: conversation_id.to_owned(),
            message_id: message_id.to_owned(),
        });
        let _op = self.inner.op.lock().await;
        self.do_soon(Task::Say, conversation_id).await
    }

    /// For tests: look at links on this computer too.
    #[doc(hidden)]
    pub fn allow_local_links(&self) {
        self.inner.local_links.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_links() {
        let found = |text: &'static str| links(text).into_iter().map(|link| &text[link]).collect::<Vec<_>>();
        assert_eq!(found("look (https://a.example/b_(c)). ok"), ["https://a.example/b_(c)"]);
        assert_eq!(
            found("HTTPS://A.example/x?y=1&z=2, http://b.example!"),
            ["HTTPS://A.example/x?y=1&z=2", "http://b.example"]
        );
        assert_eq!(
            found("é https://a.example/é… and <https://b.example>"),
            ["https://a.example/é", "https://b.example"]
        );
        assert_eq!(
            found("(https://a.example/[b]]).) https://c.example/(d)) https://e.example/)("),
            ["https://a.example/[b]", "https://c.example/(d)", "https://e.example/)(",]
        );
        assert!(found("https:// xhttps://a.example ftp://b.example javascript:alert(1) https://").is_empty());
    }

    #[test]
    fn only_the_public_internet() {
        for private in [
            "10.0.0.1",
            "127.0.0.1",
            "192.168.1.1",
            "172.16.0.1",
            "169.254.1.1",
            "100.79.136.93",
            "0.0.0.0",
            "224.0.0.1",
            "::1",
            "::",
            "fe80::1",
            "fd7a:115c:a1e0::1",
            "::ffff:192.168.1.1",
            "64:ff9b::c0a8:101",
            "2002:c0a8:101::",
            "ff02::1",
        ] {
            assert!(!is_public(private.parse().unwrap()), "{private}");
        }
        for public in ["1.1.1.1", "100.128.0.1", "2606:4700::1111", "64:ff9b::101:101"] {
            assert!(is_public(public.parse().unwrap()), "{public}");
        }
        let allowed = |url: &str| allowed(&Url::parse(url).unwrap(), false);
        assert!(allowed("https://a.example/b"));
        assert!(!allowed("http://a.example/b"));
        assert!(!allowed("https://192.168.1.1/"));
        assert!(!allowed("https://[::1]/"));
        assert!(!allowed("https://a.example:8443/"));
    }

    #[test]
    fn reads_pages() {
        let page = Page::parse(
            "<!-- <title>no</title> --><head><script>\"<meta property='og:title' content='no'>\"</script>\
             <TITLE>Plain &amp; simple</TITLE><meta content=\"It&#39;s &quot;here&quot; > there\" property=og:title>\
             <meta name='description' content='One\n two'/><meta property=\"og:image\" content=/a.png></head>",
        );
        assert_eq!(page.title.as_deref(), Some("Plain & simple"));
        assert_eq!(page.first(&["og:title"]), Some("It's \"here\" > there"));
        assert_eq!(page.first(&["description"]).and_then(|text| tidy(text, 5)).as_deref(), Some("One…"));
        assert_eq!(page.first(&["og:image"]), Some("/a.png"));
        // However it's made, it takes no time (a second here, but a computer may be busy),
        let began = std::time::Instant::now();
        for part in ["&", "<title>&", "<meta x='&", "<!--", "</title", "&amp;"] {
            Page::parse(&("<title>".to_owned() + &part.repeat(MAX_PAGE / part.len())));
            assert!(began.elapsed() < Duration::from_secs(30), "{part}");
        }
        // and cut off or malformed anywhere, it still ends.
        let whole = "<title>a</title><meta property=\"og:title\" content='é &amp; &#x1F600; &bad; &'><script>é</script><!-- -->";
        for (at, _) in whole.char_indices() {
            Page::parse(&whole[..at]);
            Page::parse(&whole[at..]);
        }
    }
}
