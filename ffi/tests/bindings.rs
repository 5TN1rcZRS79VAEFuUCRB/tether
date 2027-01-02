//! The phone apps' view of the core: the same calls the generated Kotlin
//! and Swift make, against a real server.

use std::{sync::Arc, time::Duration};

use tether_ffi::{ClientConfig, ConversationState, Event, EventListener, MessageBody, TetherError};
use tokio::{net::TcpListener, sync::mpsc};

struct Forward(mpsc::UnboundedSender<Event>);

impl EventListener for Forward {
    fn on_event(&self, event: Event) {
        let _ = self.0.send(event);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phone_signs_up_chats_and_hears_messages_live() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("tether.toml");
    let data = dir.path().join("server");
    std::fs::write(&config_path, format!("data_dir = {:?}\n", data.display().to_string())).unwrap();
    let state = tether_server::state(tether_server::config::Config::load(&config_path).unwrap()).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(tether_server::serve(state, listener));
    let config = |name: &str, key: u8| ClientConfig {
        server_url: url.clone(),
        data_dir: dir.path().join(name).display().to_string(),
        db_key: vec![key; 32],
    };

    let short_key = ClientConfig { db_key: vec![1; 16], ..config("bad", 1) };
    assert!(matches!(tether_ffi::open(short_key).await, Err(TetherError::Invalid { .. })));
    assert!(!tether_ffi::account_exists(config("phone", 1)).unwrap());

    let found = tether_ffi::find_server(format!("{url}/")).await.unwrap();
    assert_eq!((found.url, found.invite_only), (url.clone(), false));
    let register = async |config, name: &str, device: &str, platform: &str| {
        tether_ffi::register(config, name.into(), device.into(), platform.into(), None).await.unwrap()
    };
    let phone = register(config("phone", 1), "alice", "Pixel", "android").await;
    let laptop = register(config("laptop", 2), "bob", "Laptop", "cli").await;
    assert!(tether_ffi::account_exists(config("phone", 1)).unwrap());
    assert_eq!(phone.account().username, "alice");

    let (sender, mut events) = mpsc::unbounded_channel();
    phone.listen(Arc::new(Forward(sender)));
    phone.connect();

    let dm = laptop.start_dm("alice".into()).await.unwrap();
    laptop.send_text(dm.clone(), "hi from the laptop".into()).await.unwrap();

    // Arrives over the live connection, without the phone asking.
    let message = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Some(Event::Message { message, .. }) = events.recv().await {
                break message;
            }
        }
    })
    .await
    .expect("the message arrived live");
    assert!(matches!(&message.body, MessageBody::Text { text, .. } if text == "hi from the laptop"));
    assert_eq!(message.preview, "hi from the laptop");

    let conversation = phone.conversation(dm.clone()).unwrap();
    assert_eq!(conversation.state, ConversationState::Request);
    phone.accept_request(dm.clone()).unwrap();
    phone.send_text(dm.clone(), "hello back".into()).await.unwrap();
    phone.disconnect();
    laptop.sync().await.unwrap();
    let texts: Vec<String> = laptop
        .messages(dm.clone(), None, 10)
        .unwrap()
        .into_iter()
        .filter_map(|message| match message.body {
            MessageBody::Text { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(texts, ["hi from the laptop", "hello back"]);

    // Reopening finds the same account.
    drop(phone);
    let reopened = tether_ffi::open(config("phone", 1)).await.unwrap();
    assert_eq!(reopened.conversations().unwrap().len(), 1);
}
