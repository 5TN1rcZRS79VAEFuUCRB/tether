//! Link previews, end to end: a local site, two people, and a late device.

mod common;

use std::time::Duration;

use axum::{Router, http::header::CONTENT_TYPE, response::Html, routing::get};
use tether_core::{Client, LinkPreview, MessageBody};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot really a picture";

async fn site() -> String {
    let page = r#"<head><title>x</title><meta property="og:title" content="A &amp; B">
        <meta property="og:image" content="/picture"></head>"#;
    let app = Router::new()
        .route("/page", get(move || async move { Html(page) }))
        .route("/picture", get(|| async { ([(CONTENT_TYPE, "image/png")], PNG) }))
        .route("/empty", get(|| async { Html("<p>nothing to say") }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    url
}

fn preview(client: &Client, conversation: &str, id: &str) -> Option<LinkPreview> {
    let messages = client.messages(conversation, None, 100).unwrap();
    match messages.into_iter().find(|message| message.id == id)?.body {
        MessageBody::Text { link, .. } => link.map(|link| *link),
        _ => None,
    }
}

async fn wait_for_preview(client: &Client, conversation: &str, id: &str) -> LinkPreview {
    for _ in 0..100 {
        client.sync().await.unwrap();
        if let Some(found) = preview(client, conversation, id) {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("no preview came");
}

#[tokio::test(flavor = "multi_thread")]
async fn links_get_previews() {
    let server = common::server("").await;
    let site = site().await;
    let alice = server.register("alice", "laptop").await;
    let bob = server.register("bob", "phone").await;
    let dm = alice.start_dm("bob").await.unwrap();

    // On this computer, so not looked at unless a test says so.
    let ignored = alice.send_text(&dm, &format!("{site}/page")).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(preview(&alice, &dm, &ignored.id), None);

    alice.allow_local_links();
    let sent = alice.send_text(&dm, &format!("see {site}/page.")).await.unwrap();
    let found = wait_for_preview(&bob, &dm, &sent.id).await;
    assert_eq!(found.url, format!("{site}/page"));
    assert_eq!(found.title.as_deref(), Some("A & B"));
    assert_eq!(bob.download_attachment(found.media.as_ref().unwrap()).await.unwrap(), PNG);
    assert_eq!(preview(&alice, &dm, &sent.id), Some(found.clone()));

    // A device linked later gets it with the history.
    let tablet = server.link(&bob, "tablet").await;
    assert_eq!(preview(&tablet, &dm, &sent.id), Some(found));

    // It goes when an edit takes the link out.
    alice.edit_message(&dm, &sent.id, "never mind").await.unwrap();
    bob.sync().await.unwrap();
    assert_eq!(preview(&bob, &dm, &sent.id), None);
    assert_eq!(preview(&alice, &dm, &sent.id), None);

    // A link straight to a picture shows the picture.
    let direct = alice.send_text(&dm, &format!("{site}/picture")).await.unwrap();
    let found = wait_for_preview(&bob, &dm, &direct.id).await;
    assert_eq!((found.title, found.media.unwrap().mime.as_str()), (None, "image/png"));
}
