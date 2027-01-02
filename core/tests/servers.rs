//! Servers that somebody else runs: finding one by what's typed, and getting
//! an account there.

mod common;

use axum::{Router, http::StatusCode, response::Redirect, routing::get};
use common::{TestServer, server};
use tether_core::{Client, Error, find_server};
use tokio::net::TcpListener;

/// A web server that isn't Tether's.
async fn website(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });
    url
}

async fn refusal(typed: &str) -> String {
    find_server(typed).await.unwrap_err().to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_is_found_by_its_address() {
    let open = server("").await;
    let found = find_server(&format!(" {}/ ", open.url)).await.unwrap();
    assert_eq!((found.url.as_str(), found.name.as_str(), found.invite_only), (&*open.url, &*open.url, false));
    let closed = server("[signup]\ninvite_only = true\n").await;
    assert!(find_server(&closed.url).await.unwrap().invite_only);
    // What `admin signups` says counts more.
    closed.database().execute("INSERT INTO settings (key, value) VALUES ('invite_only', 'false')", []).unwrap();
    assert!(!find_server(&closed.url).await.unwrap().invite_only);

    // From before servers said so.
    let older = website(Router::new().route("/v1/health", get(|| async { "ok" }))).await;
    assert_eq!(find_server(&older).await.unwrap().url, older);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_isnt_a_server_isnt_taken_for_one() {
    for typed in ["", "chat", "sam@example.org", "two words.org"] {
        assert_eq!(refusal(typed).await, "That isn't a server's address.", "{typed}");
    }
    let page = || async { "<html>Welcome</html>" };
    let site = website(Router::new().fallback(page)).await;
    assert_eq!(refusal(&site).await, format!("There's no Tether server at {site}."));
    let empty = website(Router::new()).await;
    assert_eq!(refusal(&empty).await, format!("There's no Tether server at {empty}."));
    let long = format!("{{\"tether\":\"1\"{}}}", " ".repeat(20_000));
    let endless = website(Router::new().fallback(|| async { long })).await;
    assert_eq!(refusal(&endless).await, format!("There's no Tether server at {endless}."));
    let down = website(Router::new().fallback(|| async { StatusCode::BAD_GATEWAY })).await;
    assert_eq!(refusal(&down).await, format!("{down} has a problem right now. Try again later."));
    // Another server isn't what was typed, unless nobody can have changed that on the way.
    let real = server("").await;
    let to = format!("{}/v1/server", real.url);
    let sends_on =
        website(Router::new().route("/v1/server", get(move || async move { Redirect::temporary(&to) }))).await;
    assert_eq!(refusal(&sends_on).await, format!("There's no Tether server at {sends_on}."));

    let nobody = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let answer = refusal(&format!("http://{nobody}")).await;
    assert_eq!(answer, format!("http://{nobody} doesn't answer. Is the address right, and are you online?"));

    // Nor can an account be made there.
    let config = |url: &str| tether_core::ClientConfig { server_url: url.into(), ..real.client_config("sam") };
    for (url, why) in
        [(&*site, format!("There's no Tether server at {site}.")), ("chat", "That isn't a server's address.".into())]
    {
        let made = Client::register(config(url), "sam", "phone", "cli", None).await;
        assert_eq!(made.unwrap_err().to_string(), why);
        let linked = Client::begin_link(config(url), "phone", "cli").await;
        assert_eq!(linked.err().unwrap().to_string(), why);
        let key = "0000-0000-0000-0000-0000-0000-0000-0000";
        let restored = Client::recover(config(url), "sam", key, "phone", "cli").await;
        assert_eq!(restored.unwrap_err().to_string(), why);
    }
}

fn invite(server: &TestServer, code: &str) {
    server.database().execute("INSERT INTO invites (code, created_at) VALUES (?1, 0)", [code]).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_can_want_an_invite_code() {
    let server = server("[signup]\ninvite_only = true\n").await;
    invite(&server, "come-in");
    let register = async |name: &str, code: Option<&str>| {
        Client::register(server.client_config(name), name, "phone", "cli", code).await
    };
    for (code, why) in [
        (None, "Signing up needs an invite code."),
        (Some(" "), "Signing up needs an invite code."),
        (Some("let-me-in"), "That invite code isn't right, or it was used already."),
    ] {
        let refused = register("sam", code).await.unwrap_err();
        assert!(matches!(&refused, Error::Server { code, .. } if code == "invite_needed"), "{refused:?}");
        assert!(refused.to_string().contains(why), "{refused}");
    }
    // Copied with what was around it, and begun like a sentence.
    assert_eq!(register("sam", Some(" Come-in\n")).await.unwrap().username(), "sam");
    assert!(register("mira", Some("come-in")).await.is_err(), "it's good once");
    // Nothing came of it, so it's still good.
    invite(&server, "k7f2-m9qd-x4tw");
    let typed = Some("K7F2 m9qdx4tw");
    let other = Client::register(server.client_config("other"), "sam", "phone", "cli", typed).await;
    assert!(matches!(other, Err(Error::Server { code, .. }) if code == "username_taken"));
    register("mira", typed).await.unwrap();
    assert!(register("annie", typed).await.is_err(), "it's good once");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_server_is_named_unless_its_the_usual_one() {
    let server = server("").await;
    // Typed by hand, as people do.
    let config = tether_core::ClientConfig { server_url: format!("{}/ ", server.url), ..server.client_config("sam") };
    let sam = Client::register(config, "sam", "phone", "cli", None).await.unwrap();
    assert_eq!(sam.account().server_url, server.url);
    let same = format!("{}/", server.url);
    assert_eq!(sam.other_server(&same), None);
    let usual = sam.invitation(&same);
    assert!(usual.starts_with("Write to me on Tether: I'm sam there. It's"), "{usual}");
    assert!(!usual.contains(&server.url) && !sam.how_to_link(&same).contains(&server.url), "{usual}");
    assert_eq!(sam.other_server("https://tether.example"), Some(&*server.url));
    let link = sam.how_to_link("https://tether.example");
    assert!(link.contains(&format!("“Use Another Server” and enter {}, then", server.url)), "{link}");
    let own = sam.invitation("https://tether.example");
    assert!(own.starts_with(&format!("Write to me on Tether: I'm sam on the server {}. It's", server.url)), "{own}");
    assert!(own.ends_with(&format!("choose \"Use Another Server\" and type {}.", server.url)), "{own}");
}
