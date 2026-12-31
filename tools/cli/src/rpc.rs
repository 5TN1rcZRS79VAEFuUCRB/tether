//! `tether-cli rpc`: line-delimited JSON-RPC 2.0 over stdin and stdout, so
//! another program (such as a chat bot) can drive this device.
//!
//! One JSON object per line each way. Requests carry an `id`; replies echo it.
//! After `watch.subscribe`, new messages arrive as notifications:
//! `{"jsonrpc":"2.0","method":"message","params":{...}}`.
//!
//! Methods:
//! - `whoami` → `{username, user_id, device_id, server}`
//! - `chats.list` → `[{id, kind, title, state, members, unread}]`
//! - `watch.subscribe` / `watch.unsubscribe`
//! - `send {conversation_id, text, reply_to?}` → `{message_id, status}`; "sending"
//!   means it waits for the connection
//! - `send_file {conversation_id, path, caption?}` → `{message_id, status}`
//! - `get_file {conversation_id, message_id, output}` → `{path, size, mime}`
//! - `react {conversation_id, message_id, emoji?}`; one of your own is its `:name:`
//! - `emojis` → your own, `[{name, id}]`, `add_emoji {name, path}` → `{id}`, `save_emoji {id, name}`: somebody else's
//! - `typing {conversation_id, typing}`
//! - `mark_read {conversation_id}`
//! - `accept {conversation_id}`
//! - `dm {username}` → `{conversation_id}`
//! - `group {name, usernames}` → `{conversation_id}`
//! - `add` / `remove {conversation_id, username}`, `rename {conversation_id, name}`, `leave {conversation_id}`
//! - `messages {conversation_id, limit?}` → the newest ones, like `message` notifications
//! - `edit {conversation_id, message_id, text}`, `delete {conversation_id, message_id}`
//! - `send_voice {conversation_id, path, ms, loudness?}` → `{message_id, status}`; how loud it is in all its
//!   moments, as amplitudes of 1
//! - `picture {path?}`, or a group's with `conversation_id`; no path removes it
//! - `call {conversation_id, video?}` → `{call_id}`, `end_call {conversation_id, call_id, declined?}`
//! - `ring {conversation_id, call_id, username}`: somebody who isn't in a group's call yet
//!
//! Logs go to stderr; stdout carries only protocol lines.

use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::{Context, Result, anyhow, bail};
use serde::Deserialize;
use serde_json::{Value, json};
use tether_core::{
    Client, Conversation, ConversationKind, ConversationState, CustomEmoji, Event, Message, MessageBody,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    sync::mpsc,
};

pub async fn serve(client: Client) -> Result<()> {
    let (out, mut lines) = mpsc::unbounded_channel::<Value>();
    let writer = tokio::spawn(async move {
        let mut stdout = tokio::io::stdout();
        while let Some(value) = lines.recv().await {
            let mut line = value.to_string();
            line.push('\n');
            if stdout.write_all(line.as_bytes()).await.is_err() || stdout.flush().await.is_err() {
                break;
            }
        }
    });

    let watching = Arc::new(AtomicBool::new(false));
    let stream = client.spawn_stream();
    let forwarder = {
        let client = client.clone();
        let out = out.clone();
        let watching = watching.clone();
        let mut events = client.events();
        tokio::spawn(async move {
            loop {
                match events.recv().await {
                    Ok(Event::Message { message, silent }) => {
                        if watching.load(Ordering::Relaxed) {
                            let params = message_json(&client, &message, silent);
                            let _ = out.send(json!({"jsonrpc": "2.0", "method": "message", "params": params}));
                        }
                    }
                    Ok(_) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                        eprintln!("rpc: {skipped} events skipped");
                    }
                    Err(_) => break,
                }
            }
        })
    };

    let mut stdin = BufReader::new(tokio::io::stdin()).lines();
    while let Some(line) = stdin.next_line().await? {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let request: Value = match serde_json::from_str(line) {
            Ok(value) => value,
            Err(error) => {
                let _ = out.send(error_reply(Value::Null, -32700, &format!("parse error: {error}")));
                continue;
            }
        };
        let id = request.get("id").cloned().unwrap_or(Value::Null);
        let Some(method) = request.get("method").and_then(Value::as_str).map(str::to_owned) else {
            let _ = out.send(error_reply(id, -32600, "missing method"));
            continue;
        };
        let params = request.get("params").cloned().unwrap_or(Value::Null);
        let client = client.clone();
        let out = out.clone();
        let watching = watching.clone();
        // Each request runs on its own, so a slow upload doesn't hold up the rest.
        tokio::spawn(async move {
            let reply = match handle(&client, &watching, &method, params).await {
                Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
                Err(error) => error_reply(id, -32000, &format!("{error:#}")),
            };
            // Notifications (no id) get no reply.
            if reply.get("id").is_some_and(|id| !id.is_null()) {
                let _ = out.send(reply);
            }
        });
    }

    // stdin closed: the parent is gone.
    forwarder.abort();
    stream.abort();
    drop(out);
    let _ = writer.await;
    Ok(())
}

fn error_reply(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

#[derive(Deserialize)]
struct ConversationParams {
    conversation_id: String,
}

#[derive(Deserialize)]
struct SendParams {
    conversation_id: String,
    text: String,
    #[serde(default)]
    reply_to: Option<String>,
}

#[derive(Deserialize)]
struct SendFileParams {
    conversation_id: String,
    path: PathBuf,
    #[serde(default)]
    caption: Option<String>,
}

#[derive(Deserialize)]
struct GetFileParams {
    conversation_id: String,
    message_id: String,
    output: PathBuf,
}

#[derive(Deserialize)]
struct AddEmojiParams {
    name: String,
    path: PathBuf,
}

#[derive(Deserialize)]
struct SaveEmojiParams {
    id: String,
    name: String,
}

#[derive(Deserialize)]
struct ReactParams {
    conversation_id: String,
    message_id: String,
    #[serde(default)]
    emoji: Option<String>,
}

#[derive(Deserialize)]
struct TypingParams {
    conversation_id: String,
    typing: bool,
}

#[derive(Deserialize)]
struct DmParams {
    username: String,
}

#[derive(Deserialize)]
struct GroupParams {
    name: String,
    usernames: Vec<String>,
}

#[derive(Deserialize)]
struct MemberParams {
    conversation_id: String,
    username: String,
}

#[derive(Deserialize)]
struct RenameParams {
    conversation_id: String,
    name: String,
}

#[derive(Deserialize)]
struct MessagesParams {
    conversation_id: String,
    #[serde(default)]
    limit: Option<u32>,
}

#[derive(Deserialize)]
struct EditParams {
    conversation_id: String,
    message_id: String,
    text: String,
}

#[derive(Deserialize)]
struct DeleteParams {
    conversation_id: String,
    message_id: String,
}

#[derive(Deserialize)]
struct SendVoiceParams {
    conversation_id: String,
    path: PathBuf,
    ms: u64,
    #[serde(default)]
    loudness: Vec<f32>,
}

#[derive(Deserialize)]
struct PictureParams {
    #[serde(default)]
    conversation_id: Option<String>,
    #[serde(default)]
    path: Option<PathBuf>,
}

#[derive(Deserialize)]
struct CallParams {
    conversation_id: String,
    #[serde(default)]
    video: bool,
}

#[derive(Deserialize)]
struct RingParams {
    conversation_id: String,
    call_id: String,
    username: String,
}

#[derive(Deserialize)]
struct EndCallParams {
    conversation_id: String,
    call_id: String,
    #[serde(default)]
    declined: bool,
}

fn parse<T: for<'de> Deserialize<'de>>(params: Value) -> Result<T> {
    serde_json::from_value(params).context("invalid params")
}

/// The conversation must exist on this device; ids are exact, never guessed.
fn known(client: &Client, conversation_id: &str) -> Result<()> {
    client.conversation(conversation_id).map(|_| ()).map_err(|_| anyhow!("unknown conversation {conversation_id}"))
}

async fn handle(client: &Client, watching: &AtomicBool, method: &str, params: Value) -> Result<Value> {
    match method {
        "whoami" => {
            let me = client.account();
            Ok(json!({
                "username": me.username,
                "user_id": me.user_id,
                "device_id": me.device_id,
                "server": me.server_url,
            }))
        }
        "chats.list" => {
            client.sync().await?;
            Ok(Value::Array(client.conversations()?.iter().map(conversation_json).collect()))
        }
        "watch.subscribe" => {
            // Catch up first, so nothing that came while we were away is lost
            // (it arrives as message notifications once watching is on).
            watching.store(true, Ordering::Relaxed);
            client.sync().await?;
            Ok(json!({"subscribed": true}))
        }
        "watch.unsubscribe" => {
            watching.store(false, Ordering::Relaxed);
            Ok(json!({"subscribed": false}))
        }
        "send" => {
            let SendParams { conversation_id, text, reply_to } = parse(params)?;
            known(client, &conversation_id)?;
            let message = client.send_reply(&conversation_id, &text, reply_to.as_deref()).await?;
            Ok(json!({"message_id": message.id, "status": message.status}))
        }
        "send_file" => {
            let SendFileParams { conversation_id, path, caption } = parse(params)?;
            known(client, &conversation_id)?;
            let bytes = tokio::fs::read(&path).await.with_context(|| format!("reading {}", path.display()))?;
            let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("file").to_owned();
            let message = client
                .send_album_item(&conversation_id, &bytes, crate::mime_for(&name), &name, caption.as_deref(), None)
                .await?;
            Ok(json!({"message_id": message.id, "status": message.status}))
        }
        "get_file" => {
            let GetFileParams { conversation_id, message_id, output } = parse(params)?;
            known(client, &conversation_id)?;
            let message = client
                .messages(&conversation_id, None, 10_000)?
                .into_iter()
                .find(|message| message.id == message_id)
                .context("no message with that id")?;
            let MessageBody::Attachment(attachment) = message.body else {
                bail!("that message isn't a file");
            };
            let bytes = client.download_attachment(&attachment).await?;
            tokio::fs::write(&output, &bytes).await.with_context(|| format!("writing {}", output.display()))?;
            Ok(json!({"path": output, "size": bytes.len(), "mime": attachment.mime}))
        }
        "react" => {
            let ReactParams { conversation_id, message_id, emoji } = parse(params)?;
            known(client, &conversation_id)?;
            let emoji = emoji.map(|emoji| crate::sign(client, emoji)).transpose()?;
            client.react(&conversation_id, &message_id, emoji.as_deref()).await?;
            Ok(json!({"ok": true}))
        }
        "emojis" => Ok(emojis_json(&client.own_emojis()?)),
        "add_emoji" => {
            let AddEmojiParams { name, path } = parse(params)?;
            let bytes = tokio::fs::read(&path).await.with_context(|| format!("reading {}", path.display()))?;
            Ok(json!({"id": client.add_emoji(&name, &bytes)?.id()}))
        }
        "save_emoji" => {
            let SaveEmojiParams { id, name } = parse(params)?;
            client.save_emoji(&id, &name)?;
            Ok(json!({"ok": true}))
        }
        "typing" => {
            let TypingParams { conversation_id, typing } = parse(params)?;
            known(client, &conversation_id)?;
            client.set_typing(&conversation_id, typing).await?;
            Ok(json!({"ok": true}))
        }
        "mark_read" => {
            let ConversationParams { conversation_id } = parse(params)?;
            known(client, &conversation_id)?;
            client.mark_read(&conversation_id)?;
            client.send_read_receipt(&conversation_id).await?;
            Ok(json!({"ok": true}))
        }
        "accept" => {
            let ConversationParams { conversation_id } = parse(params)?;
            known(client, &conversation_id)?;
            client.accept_request(&conversation_id)?;
            Ok(json!({"ok": true}))
        }
        "dm" => {
            let DmParams { username } = parse(params)?;
            let conversation_id = client.start_dm(&username).await?;
            Ok(json!({"conversation_id": conversation_id}))
        }
        "group" => {
            let GroupParams { name, usernames } = parse(params)?;
            let conversation_id = client.create_group(&name, &usernames).await?;
            Ok(json!({"conversation_id": conversation_id}))
        }
        "add" => {
            let MemberParams { conversation_id, username } = parse(params)?;
            known(client, &conversation_id)?;
            client.add_members(&conversation_id, &[username]).await?;
            Ok(json!({"ok": true}))
        }
        "remove" => {
            let MemberParams { conversation_id, username } = parse(params)?;
            known(client, &conversation_id)?;
            let person = client.find_user(&username).await?;
            client.remove_member(&conversation_id, &person.user_id).await?;
            Ok(json!({"ok": true}))
        }
        "rename" => {
            let RenameParams { conversation_id, name } = parse(params)?;
            known(client, &conversation_id)?;
            client.rename_group(&conversation_id, &name).await?;
            Ok(json!({"ok": true}))
        }
        "leave" => {
            let ConversationParams { conversation_id } = parse(params)?;
            known(client, &conversation_id)?;
            client.leave(&conversation_id).await?;
            Ok(json!({"ok": true}))
        }
        "messages" => {
            let MessagesParams { conversation_id, limit } = parse(params)?;
            known(client, &conversation_id)?;
            let messages = client.messages(&conversation_id, None, limit.unwrap_or(50))?;
            Ok(Value::Array(messages.iter().map(|message| message_json(client, message, false)).collect()))
        }
        "edit" => {
            let EditParams { conversation_id, message_id, text } = parse(params)?;
            known(client, &conversation_id)?;
            client.edit_message(&conversation_id, &message_id, &text).await?;
            Ok(json!({"ok": true}))
        }
        "delete" => {
            let DeleteParams { conversation_id, message_id } = parse(params)?;
            known(client, &conversation_id)?;
            client.delete_message(&conversation_id, &message_id).await?;
            Ok(json!({"ok": true}))
        }
        "send_voice" => {
            let SendVoiceParams { conversation_id, path, ms, loudness } = parse(params)?;
            known(client, &conversation_id)?;
            let bytes = tokio::fs::read(&path).await.with_context(|| format!("reading {}", path.display()))?;
            let message = client.send_voice(&conversation_id, &bytes, "audio/ogg", ms, &loudness, None).await?;
            Ok(json!({"message_id": message.id, "status": message.status}))
        }
        "picture" => {
            let PictureParams { conversation_id, path } = parse(params)?;
            let bytes = match &path {
                Some(path) => Some(tokio::fs::read(path).await.with_context(|| format!("reading {}", path.display()))?),
                None => None,
            };
            let mime = path.as_ref().map_or("", |path| crate::mime_for(&path.to_string_lossy()));
            match conversation_id {
                Some(id) => client.set_group_picture(&id, bytes.as_deref(), mime).await?,
                None => client.set_picture(bytes.as_deref(), mime).await?,
            }
            Ok(json!({"ok": true}))
        }
        "call" => {
            let CallParams { conversation_id, video } = parse(params)?;
            known(client, &conversation_id)?;
            let call = client.start_call(&conversation_id, video).await?;
            Ok(json!({"call_id": call.call_id}))
        }
        "ring" => {
            let RingParams { conversation_id, call_id, username } = parse(params)?;
            known(client, &conversation_id)?;
            let person = client.find_user(&username).await?;
            client.ring(&conversation_id, &call_id, &person.user_id).await?;
            Ok(json!({"ok": true}))
        }
        "end_call" => {
            let EndCallParams { conversation_id, call_id, declined } = parse(params)?;
            known(client, &conversation_id)?;
            client.end_call(&conversation_id, &call_id, declined).await?;
            Ok(json!({"ok": true}))
        }
        other => bail!("unknown method {other}"),
    }
}

fn kind_str(kind: ConversationKind) -> &'static str {
    match kind {
        ConversationKind::Dm => "dm",
        ConversationKind::Group => "group",
        ConversationKind::Pending => "pending",
    }
}

fn state_str(state: ConversationState) -> &'static str {
    match state {
        ConversationState::Active => "active",
        ConversationState::Request => "request",
        ConversationState::Left => "left",
    }
}

fn conversation_json(conversation: &Conversation) -> Value {
    json!({
        "id": conversation.id,
        "kind": kind_str(conversation.kind),
        "title": conversation.title,
        "state": state_str(conversation.state),
        "members": conversation.members.iter().map(|person| json!({
            "user_id": person.user_id,
            "username": person.username,
            "verified": person.verified,
            "key_changed": person.key_changed,
        })).collect::<Vec<_>>(),
        "unread": conversation.unread,
    })
}

fn emojis_json(emojis: &[CustomEmoji]) -> Value {
    emojis.iter().map(|emoji| json!({"name": emoji.name, "id": emoji.id()})).collect()
}

/// A message as a notification. Attachment keys stay on this device; use
/// `get_file` to fetch the decrypted file.
fn message_json(client: &Client, message: &Message, silent: bool) -> Value {
    let conversation = client.conversation(&message.conversation_id).ok();
    let mut value = json!({
        "id": message.id,
        "conversation_id": message.conversation_id,
        "conversation_title": conversation.as_ref().map(|c| c.title.clone()),
        "conversation_kind": conversation.as_ref().map(|c| kind_str(c.kind)),
        "conversation_state": conversation.as_ref().map(|c| state_str(c.state)),
        "sender_user_id": message.sender_user_id,
        "sender_username": message.sender_username,
        "outgoing": message.outgoing,
        "sent_at": message.sent_at,
        "received_at": message.received_at,
        "silent": silent,
    });
    let body = match &message.body {
        MessageBody::Text { text, reply_to, .. } => json!({"type": "text", "text": text, "reply_to": reply_to}),
        MessageBody::Attachment(attachment) => json!({
            "type": "attachment",
            "name": attachment.name,
            "mime": attachment.mime,
            "size": attachment.size,
            "caption": attachment.caption,
            "voice": attachment.voice,
            "duration_ms": attachment.duration_ms,
        }),
        MessageBody::Call { call_id, video, ended, .. } => {
            json!({"type": "call", "call_id": call_id, "video": video, "ended": ended})
        }
        MessageBody::Notice { text } => json!({"type": "notice", "text": text}),
        MessageBody::Deleted => json!({"type": "deleted"}),
    };
    value["body"] = body;
    if !message.body.emojis().is_empty() {
        value["emojis"] = emojis_json(message.body.emojis());
    }
    if let Some(quote) = &message.reply {
        value["reply"] = json!({
            "message_id": quote.message_id,
            "sender_username": quote.sender_username,
            "preview": quote.preview,
        });
    }
    value
}
