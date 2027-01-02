//! The server somebody types in: is there a Tether server at that address?

use std::time::Duration;

use reqwest::{StatusCode, Url};
use tether_proto::ServerInfo;

use crate::{Error, Result};

/// How long it may take to answer: whoever typed it waits for that.
const ANSWER: Duration = Duration::from_secs(10);
/// A Tether server says it in fewer bytes.
const LONGEST: usize = 10_000;
const ABOUT: &str = "/v1/server";

/// A Tether server that answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundServer {
    pub url: String,
    /// What people call it, see [`server_name`].
    pub name: String,
    /// Signing up there needs an invite code.
    pub invite_only: bool,
}

/// The address of the server somebody typed: people leave the `https://` out.
pub fn server_url(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let whole = typed.contains("://");
    let url = Url::parse(&if whole { typed.to_owned() } else { format!("https://{typed}") }).ok()?;
    let nothing_else = url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && matches!(url.scheme(), "https" | "http");
    // A single word is hardly ever one: they aren't done typing.
    let complete = whole || url.port().is_some() || url.host_str()?.trim_end_matches('.').contains(['.', ':']);
    (nothing_else && complete).then(|| url.as_str().trim_end_matches('/').to_owned())
}

/// A server as people see it, and could type it in again.
pub fn server_name(url: &str) -> &str {
    url.strip_prefix("https://").unwrap_or(url).trim_end_matches('/')
}

pub(crate) fn not_an_address() -> Error {
    Error::Invalid("That isn't a server's address.".into())
}

pub(crate) fn no_server(url: &str) -> Error {
    Error::Invalid(format!("There's no Tether server at {}.", server_name(url)))
}

/// See whether there's a Tether server at the address somebody typed.
pub async fn find_server(typed: &str) -> Result<FoundServer> {
    let url = server_url(typed).ok_or_else(not_an_address)?;
    let http = reqwest::Client::builder().user_agent(crate::api::USER_AGENT).timeout(ANSWER).build()?;
    let found = |url: String, invite_only| FoundServer { name: server_name(&url).to_owned(), url, invite_only };
    let (at, status, answer) = ask(&http, &url, ABOUT).await?;
    if let Ok(info) = serde_json::from_slice::<ServerInfo>(&answer) {
        return Ok(found(at.ok_or_else(|| no_server(&url))?, info.invite_only));
    }
    if status.is_server_error() {
        return Err(Error::Invalid(format!("{} has a problem right now. Try again later.", server_name(&url))));
    }
    // One from before they said so.
    match ask(&http, &url, "/v1/health").await? {
        (Some(at), _, answer) if answer == b"ok" => Ok(found(at, false)),
        _ => Err(no_server(&url)),
    }
}

/// What's answered at a path, and by which server: it may send you on to
/// another, but not to one that anybody can listen in on.
async fn ask(http: &reqwest::Client, url: &str, path: &str) -> Result<(Option<String>, StatusCode, Vec<u8>)> {
    let mut response = http.get(format!("{url}{path}")).send().await.map_err(|error| out_of_reach(url, error))?;
    let at = response.url().as_str().strip_suffix(path).filter(|at| at.starts_with("https://") || *at == url);
    let (at, status) = (at.map(str::to_owned), response.status());
    let mut answer = Vec::new();
    while let Some(piece) = response.chunk().await.map_err(|error| out_of_reach(url, error))? {
        answer.extend_from_slice(&piece);
        if answer.len() > LONGEST {
            return Err(no_server(url));
        }
    }
    Ok((at, status, answer))
}

fn out_of_reach(url: &str, error: reqwest::Error) -> Error {
    let (name, mut cause) = (server_name(url), Some(&error as &dyn std::error::Error));
    while let Some(why) = cause {
        // Whoever has just set up their own may run into it.
        if why.to_string().contains("certificate") {
            return Error::Invalid(format!(
                "{name} has no valid certificate, so nobody can be sure that it's the one."
            ));
        }
        cause = why.source();
    }
    tracing::info!("couldn't look for a server: {error:?}");
    Error::Invalid(format!("{name} doesn't answer. Is the address right, and are you online?"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_people_type() {
        for (typed, url) in [
            ("chat.example.org", "https://chat.example.org"),
            (" Chat.Example.org ", "https://chat.example.org"),
            ("https://chat.example.org/", "https://chat.example.org"),
            ("chat.example.org:8443", "https://chat.example.org:8443"),
            ("chat.example.org:443", "https://chat.example.org"),
            ("example.org/tether/", "https://example.org/tether"),
            ("http://127.0.0.1:8095", "http://127.0.0.1:8095"),
            ("http://server:8095", "http://server:8095"),
            ("server:8095", "https://server:8095"),
            ("[fd00::1]", "https://[fd00::1]"),
        ] {
            assert_eq!(server_url(typed).as_deref(), Some(url), "{typed}");
        }
        for typed in [
            "",
            "chat",
            "chat.",
            "https://",
            "two words.org",
            "@sam",
            "sam@example.org",
            "ftp://example.org",
            "example.org?a=b",
            "example.org#top",
            "file:///etc/passwd",
            "mailto:sam@example.org",
        ] {
            assert_eq!(server_url(typed), None, "{typed}");
        }
    }

    #[test]
    fn how_a_server_is_called() {
        assert_eq!(server_name("https://chat.example.org"), "chat.example.org");
        assert_eq!(server_name("https://example.org/tether/"), "example.org/tether");
        assert_eq!(server_name("http://127.0.0.1:8095"), "http://127.0.0.1:8095");
    }
}
