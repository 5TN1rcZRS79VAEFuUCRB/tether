//! A device whose clock is hours off can't make keys others accept, so
//! setting it up must stop with a clear message, before any account exists.

use std::time::{Duration, SystemTime};

use tether_core::{Client, ClientConfig, Error};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

/// A server dated `offset` from now. It answers everything with 404, except
/// whether it is one.
async fn server_dated(offset: Duration, ahead: bool) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut request = [0u8; 4096];
            let _ = socket.read(&mut request).await;
            let (status, body) =
                if request.starts_with(b"GET /v1/health ") { ("200 OK", "ok") } else { ("404 Not Found", "") };
            let now = SystemTime::now();
            let date = httpdate::fmt_http_date(if ahead { now + offset } else { now - offset });
            let length = body.len();
            let response = format!(
                "HTTP/1.1 {status}\r\nDate: {date}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
            );
            let _ = socket.write_all(response.as_bytes()).await;
        }
    });
    format!("http://{address}")
}

fn config(server_url: String, data_dir: &std::path::Path) -> ClientConfig {
    ClientConfig { server_url, data_dir: data_dir.to_owned(), db_key: [7; 32] }
}

#[tokio::test]
async fn setup_stops_when_the_clock_is_hours_off() {
    let data = tempfile::tempdir().unwrap();
    // The server is 5 hours behind, so this device is 5 hours ahead.
    let url = server_dated(Duration::from_secs(5 * 3600), false).await;

    let error =
        Client::register(config(url.clone(), data.path()), "clocky", "laptop", "linux", None).await.err().unwrap();
    assert!(matches!(error, Error::ClockWrong(skew) if (5 * 3600 - 5..=5 * 3600 + 5).contains(&skew)), "{error:?}");
    assert!(error.to_string().starts_with("Your clock is 5 hours ahead."), "{error}");
    assert!(!data.path().join("tether.db").exists(), "no account should be started");

    let error = Client::begin_link(config(url, data.path()), "laptop", "linux").await.err().unwrap();
    assert!(matches!(error, Error::ClockWrong(_)), "{error:?}");
}

#[tokio::test]
async fn a_few_minutes_off_is_fine() {
    let data = tempfile::tempdir().unwrap();
    let url = server_dated(Duration::from_secs(10 * 60), true).await;
    // Past the clock check, the fake server's 404 is what stops it.
    let error = Client::register(config(url, data.path()), "clocky", "laptop", "linux", None).await.err().unwrap();
    assert!(matches!(error, Error::Server { status: 404, .. }), "{error:?}");
}
