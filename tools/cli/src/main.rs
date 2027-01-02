//! A Tether client for the terminal: for testing servers and debugging.
//!
//! Each `--data` folder is one device. Its database key is kept in a file
//! next to it, so this is for testing, not for keeping real secrets.

use std::{
    io::Write,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use rand::RngCore;
mod rpc;

use tether_core::{CallJoin, Client, ClientConfig, Conversation, EmojiPicture, Event, Message, MessageBody};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// The folder for this device's data.
    #[arg(long, env = "TETHER_DATA", default_value = "tether-device")]
    data: PathBuf,
    /// The server, used when setting up this device.
    #[arg(long, env = "TETHER_SERVER", default_value = "https://t.3500000.xyz")]
    server: String,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create an account with this device as its first.
    Register {
        username: String,
        #[arg(long, default_value = "terminal")]
        device: String,
        /// Some servers want one.
        #[arg(long)]
        invite_code: Option<String>,
    },
    /// Add this device to an account you have on another device.
    Link {
        #[arg(long, default_value = "terminal")]
        device: String,
    },
    /// Bring an account back with its recovery key, which is read from stdin. Its other devices are signed out.
    Restore {
        username: String,
        #[arg(long, default_value = "terminal")]
        device: String,
    },
    /// Make a recovery key for the account, and print it. An older one stops working.
    RecoveryKey,
    /// Approve a new device, given the code it shows.
    Approve {
        code: String,
    },
    /// Show this device's account.
    Whoami,
    /// List the account's devices.
    Devices,
    /// Sign one of the account's other devices out.
    RemoveDevice {
        device: String,
    },
    /// List conversations.
    List,
    /// Show a conversation's messages.
    Read {
        conversation: String,
        #[arg(long, default_value_t = 50)]
        limit: u32,
    },
    /// Start (or open) a conversation with one person.
    Dm {
        username: String,
    },
    /// Start a group.
    Group {
        name: String,
        usernames: Vec<String>,
    },
    /// Add people to a group.
    Add {
        conversation: String,
        usernames: Vec<String>,
    },
    /// Remove someone from a group.
    Remove {
        conversation: String,
        username: String,
    },
    /// Rename a group.
    Rename {
        conversation: String,
        name: String,
    },
    /// Leave a conversation.
    Leave {
        conversation: String,
    },
    /// Accept a message request.
    Accept {
        conversation: String,
    },
    /// Send a text.
    Send {
        conversation: String,
        text: Vec<String>,
    },
    /// Answer a message (given by the start of its id, as `read` shows it).
    Reply {
        conversation: String,
        message: String,
        text: Vec<String>,
    },
    /// React to a message, also with the :name: of one of your own emoji;
    /// leave out the emoji to take yours back.
    React {
        conversation: String,
        message: String,
        emoji: Option<String>,
    },
    /// Change a text you sent.
    Edit {
        conversation: String,
        message: String,
        text: Vec<String>,
    },
    /// Delete a message you sent, for everyone.
    Delete {
        conversation: String,
        message: String,
    },
    /// Say you're typing for a while, then that you stopped.
    Typing {
        conversation: String,
        #[arg(long, default_value_t = 10)]
        seconds: u64,
    },
    /// Send an Ogg Opus (or .m4a) recording as a voice message.
    Voice {
        conversation: String,
        path: PathBuf,
        /// How long it lasts.
        #[arg(long)]
        ms: u64,
        /// How loud it is in all its moments, as amplitudes of 1: 0.2,0.01,...
        #[arg(long, value_delimiter = ',')]
        loudness: Vec<f32>,
    },
    /// Send a file; several are sent together, as an album.
    SendFile {
        conversation: String,
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        /// Goes with the last one.
        #[arg(long)]
        caption: Option<String>,
    },
    /// Save a file someone sent.
    GetFile {
        conversation: String,
        message_id: String,
        output: PathBuf,
    },
    /// Set your profile picture (a small square PNG or JPEG), or remove it with --remove.
    Picture {
        path: Option<PathBuf>,
        #[arg(long, conflicts_with = "path")]
        remove: bool,
    },
    /// Change this account's username (once a week at most).
    Username {
        username: String,
    },
    /// Save someone's profile picture (yours too), if this device has it.
    GetPicture {
        username: String,
        output: PathBuf,
    },
    /// List your own emoji.
    Emojis,
    /// Make an emoji of a small PNG, JPEG or WebP, or of a GIF.
    AddEmoji {
        name: String,
        path: PathBuf,
    },
    /// Keep somebody's emoji (`read` shows its id) as one of yours, or give one
    /// of yours another name.
    SaveEmoji {
        id: String,
        name: String,
    },
    /// Take one away from yours.
    RemoveEmoji {
        name: String,
    },
    /// Save what an emoji looks like.
    GetEmoji {
        id: String,
        output: PathBuf,
    },
    /// Fetch everything waiting on the server.
    Sync,
    /// Stay connected and print what happens.
    Listen,
    /// Serve line-delimited JSON-RPC on stdin and stdout, for other programs.
    Rpc,
    /// Show the safety number to compare with someone.
    Safety {
        username: String,
    },
    /// Mark someone's safety number as compared.
    Verify {
        username: String,
    },
    Block {
        username: String,
    },
    Unblock {
        username: String,
    },
    /// Start a call and print what's needed to join its room.
    Call {
        conversation: String,
        #[arg(long)]
        video: bool,
    },
    /// Join a call someone started.
    Join {
        conversation: String,
        call_id: String,
    },
    /// Ring somebody who isn't in a group's call yet.
    Ring {
        conversation: String,
        call_id: String,
        username: String,
    },
}

fn config(cli: &Cli) -> Result<ClientConfig> {
    std::fs::create_dir_all(&cli.data).with_context(|| format!("creating {}", cli.data.display()))?;
    Ok(ClientConfig {
        server_url: read_server(&cli.data).unwrap_or_else(|| cli.server.clone()),
        data_dir: cli.data.clone(),
        db_key: db_key(&cli.data)?,
    })
}

fn read_server(data: &Path) -> Option<String> {
    std::fs::read_to_string(data.join("server")).ok().map(|server| server.trim().to_owned())
}

fn db_key(data: &Path) -> Result<[u8; 32]> {
    let path = data.join("db.key");
    if let Ok(text) = std::fs::read_to_string(&path) {
        let bytes = hex::decode(text.trim()).context("db.key is damaged")?;
        return bytes.try_into().map_err(|_| anyhow::anyhow!("db.key is damaged"));
    }
    let mut key = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut key);
    let mut file = std::fs::OpenOptions::new();
    file.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut file, 0o600);
    file.open(&path)?.write_all(hex::encode(key).as_bytes())?;
    Ok(key)
}

/// Find a conversation by id, id prefix, or title.
fn resolve(client: &Client, wanted: &str) -> Result<String> {
    let conversations = client.conversations()?;
    let lower = wanted.to_lowercase();
    let matches: Vec<&Conversation> = conversations
        .iter()
        .filter(|conversation| {
            conversation.id == wanted
                || conversation.id.starts_with(&lower)
                || conversation.title.to_lowercase() == lower
        })
        .collect();
    match matches.as_slice() {
        [one] => Ok(one.id.clone()),
        [] => bail!("No conversation matches {wanted:?}. `list` shows them."),
        _ => bail!("{wanted:?} matches more than one conversation; use more of the id."),
    }
}

fn print_message(message: &Message) {
    let when = message.received_at / 1000;
    let body = match &message.body {
        MessageBody::Text { text, .. } => text.clone(),
        MessageBody::Attachment(attachment) => {
            let album = match &attachment.album {
                Some(album) => format!(" album {} {}/{}", album.id, album.index + 1, album.count),
                None => String::new(),
            };
            let caption = attachment.caption.as_ref().map(|caption| format!(" \"{caption}\"")).unwrap_or_default();
            format!(
                "[file {} ({} bytes, {}) id {}{album}]{caption}",
                attachment.name, attachment.size, attachment.mime, message.id
            )
        }
        MessageBody::Call { call_id, video, ended, .. } => {
            format!(
                "[{} call {call_id}{}]",
                if *video { "video" } else { "voice" },
                if *ended { ", ended" } else { "" }
            )
        }
        MessageBody::Notice { text } => format!("* {text}"),
        MessageBody::Deleted => "[deleted]".into(),
    };
    let edited = if message.edited { " (edited)" } else { "" };
    let sender = if message.sender_username.is_empty() { "" } else { &message.sender_username };
    let reply = message
        .reply
        .as_ref()
        .map(|quote| format!("(re {}: {}) ", quote.sender_username, quote.preview))
        .unwrap_or_default();
    let mut extras = String::new();
    for reaction in &message.reactions {
        extras.push_str(&format!(
            " {}{}",
            reaction.emoji,
            if reaction.count > 1 { reaction.count.to_string() } else { String::new() }
        ));
    }
    let theirs = message.reactions.iter().filter_map(|reaction| reaction.custom.as_ref());
    for emoji in message.body.emojis().iter().chain(theirs) {
        extras.push_str(&format!(" [emoji {} id {}]", emoji.name, emoji.id()));
    }
    if message.seen_by > 0 {
        extras.push_str(&format!(" [seen by {}]", message.seen_by));
    }
    let short = &message.id[..message.id.len().min(8)];
    println!("{when} {short} {sender}: {reply}{body}{edited}{extras}");
}

/// The message in a conversation whose id starts with `prefix`.
fn resolve_message(client: &Client, conversation_id: &str, prefix: &str) -> Result<String> {
    client
        .messages(conversation_id, None, 1000)?
        .into_iter()
        .find(|message| message.id.starts_with(prefix))
        .map(|message| message.id)
        .ok_or_else(|| anyhow::anyhow!("no message starting with {prefix}"))
}

/// The id of one of this account's own emoji, if `emoji` is its name between
/// colons, as `Client::react` wants it.
fn sign(client: &Client, emoji: String) -> Result<String> {
    let own = client.own_emojis()?.into_iter().find(|own| format!(":{}:", own.name) == emoji);
    Ok(own.map_or(emoji, |own| own.id()))
}

/// Say so when the server couldn't be reached.
fn note_waiting(message: &Message) {
    if message.status == tether_core::MessageStatus::Sending {
        eprintln!("the server can't be reached; it goes with the next sync");
    }
}

fn print_call(call: &CallJoin) {
    println!("call_id    {}", call.call_id);
    println!("url        {}", call.url);
    println!("room       {}", call.room);
    println!("identity   {}", call.identity);
    println!("token      {}", call.token);
    println!("key        {}", hex::encode(&call.key));
    println!("key_index  {}", call.key_index);
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()))
        .with_writer(std::io::stderr)
        .init();
    let cli = Cli::parse();
    let config = config(&cli)?;

    match &cli.command {
        Command::Register { username, device, invite_code } => {
            let client = Client::register(config, username, device, "cli", invite_code.as_deref()).await?;
            std::fs::write(cli.data.join("server"), &cli.server)?;
            println!("Registered @{} on {}.", client.account().username, client.account().server_url);
            return Ok(());
        }
        Command::Link { device } => {
            let pending = Client::begin_link(config, device, "cli").await?;
            println!("On your other device, run:\n  tether-cli approve {}", pending.code());
            let client = pending.wait().await?;
            std::fs::write(cli.data.join("server"), &cli.server)?;
            println!("Linked to @{}.", client.account().username);
            return Ok(());
        }
        Command::Restore { username, device } => {
            let mut key = String::new();
            std::io::stdin().read_line(&mut key)?;
            let client = Client::recover(config, username, key.trim(), device, "cli").await?;
            std::fs::write(cli.data.join("server"), &cli.server)?;
            println!("@{} is back.", client.account().username);
            return Ok(());
        }
        _ => {}
    }

    if !Client::exists(&config) {
        bail!("No account in {}. Use `register` or `link` first.", cli.data.display());
    }
    let client = Client::open(config).await?;
    // Catch up first, so conversation names and ids are current.
    if !matches!(cli.command, Command::Approve { .. } | Command::Whoami | Command::Listen | Command::Rpc) {
        client.sync().await?;
    }
    let me = client.account().clone();
    match cli.command {
        Command::Register { .. } | Command::Link { .. } | Command::Restore { .. } => unreachable!(),
        Command::RecoveryKey => println!("{}", client.set_up_recovery().await?),
        Command::Approve { code } => {
            client.approve_link(&code).await?;
            println!("Approved. The new device finishes on its own.");
        }
        Command::Whoami => {
            println!("@{}  user {}  device {}  server {}", me.username, me.user_id, me.device_id, me.server_url);
        }
        Command::Devices => {
            for device in client.devices().await? {
                let current = if device.current { "  (this one)" } else { "" };
                println!("{}  {}  {}{current}", device.id, device.platform, device.name);
            }
        }
        Command::RemoveDevice { device } => {
            client.remove_device(&device).await?;
            println!("Signed out.");
        }
        Command::List => {
            client.sync().await?;
            for conversation in client.conversations()? {
                let state = match conversation.state {
                    tether_core::ConversationState::Active => "",
                    tether_core::ConversationState::Request => " [request]",
                    tether_core::ConversationState::Left => " [left]",
                };
                let unread =
                    if conversation.unread > 0 { format!(" ({} new)", conversation.unread) } else { String::new() };
                println!(
                    "{}  {}{state}{unread}  {}",
                    &conversation.id[..8],
                    conversation.title,
                    conversation.last_message.unwrap_or_default()
                );
                if let Some(warning) = conversation.warning {
                    println!("          ! {warning}");
                }
            }
        }
        Command::Read { conversation, limit } => {
            client.sync().await?;
            let id = resolve(&client, &conversation)?;
            for message in client.messages(&id, None, limit)? {
                print_message(&message);
            }
            client.mark_read(&id)?;
            client.send_read_receipt(&id).await?;
        }
        Command::Dm { username } => {
            let id = client.start_dm(&username).await?;
            println!("{id}");
        }
        Command::Group { name, usernames } => {
            let id = client.create_group(&name, &usernames).await?;
            println!("{id}");
        }
        Command::Add { conversation, usernames } => {
            let id = resolve(&client, &conversation)?;
            client.add_members(&id, &usernames).await?;
        }
        Command::Remove { conversation, username } => {
            let id = resolve(&client, &conversation)?;
            let person = client.find_user(&username).await?;
            client.remove_member(&id, &person.user_id).await?;
        }
        Command::Rename { conversation, name } => {
            let id = resolve(&client, &conversation)?;
            client.rename_group(&id, &name).await?;
        }
        Command::Leave { conversation } => {
            let id = resolve(&client, &conversation)?;
            client.leave(&id).await?;
        }
        Command::Accept { conversation } => {
            let id = resolve(&client, &conversation)?;
            client.accept_request(&id)?;
            // Tells your other devices.
            client.sync().await?;
        }
        Command::Send { conversation, text } => {
            let id = resolve(&client, &conversation)?;
            note_waiting(&client.send_text(&id, &text.join(" ")).await?);
        }
        Command::Reply { conversation, message, text } => {
            let id = resolve(&client, &conversation)?;
            let target = resolve_message(&client, &id, &message)?;
            note_waiting(&client.send_reply(&id, &text.join(" "), Some(&target)).await?);
        }
        Command::React { conversation, message, emoji } => {
            let id = resolve(&client, &conversation)?;
            let target = resolve_message(&client, &id, &message)?;
            let emoji = emoji.map(|emoji| sign(&client, emoji)).transpose()?;
            client.react(&id, &target, emoji.as_deref()).await?;
        }
        Command::Edit { conversation, message, text } => {
            let id = resolve(&client, &conversation)?;
            let target = resolve_message(&client, &id, &message)?;
            client.edit_message(&id, &target, &text.join(" ")).await?;
        }
        Command::Delete { conversation, message } => {
            let id = resolve(&client, &conversation)?;
            let target = resolve_message(&client, &id, &message)?;
            client.delete_message(&id, &target).await?;
        }
        Command::Typing { conversation, seconds } => {
            let id = resolve(&client, &conversation)?;
            let until = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
            while std::time::Instant::now() < until {
                client.set_typing(&id, true).await?;
                tokio::time::sleep(std::time::Duration::from_secs(1)).await;
            }
            client.set_typing(&id, false).await?;
        }
        Command::Voice { conversation, path, ms, loudness } => {
            let id = resolve(&client, &conversation)?;
            let bytes = std::fs::read(&path)?;
            let mime =
                if path.extension().is_some_and(|extension| extension == "m4a") { "audio/mp4" } else { "audio/ogg" };
            note_waiting(&client.send_voice(&id, &bytes, mime, ms, &loudness, None).await?);
        }
        Command::SendFile { conversation, paths, caption } => {
            let id = resolve(&client, &conversation)?;
            let album_id = format!("{:016x}", rand::random::<u64>());
            let count = paths.len() as u32;
            for (index, path) in paths.iter().enumerate() {
                let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
                let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("file");
                let last = index + 1 == paths.len();
                let album =
                    (count > 1).then(|| tether_core::Album { id: album_id.clone(), index: index as u32, count });
                let caption = caption.as_deref().filter(|_| last);
                note_waiting(&client.send_album_item(&id, &bytes, mime_for(name), name, caption, album).await?);
            }
        }
        Command::Picture { path, remove } => match (path, remove) {
            (Some(path), false) => {
                let bytes = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
                let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("picture");
                client.set_picture(Some(&bytes), mime_for(name)).await?;
                println!("picture set");
            }
            (None, true) => {
                client.set_picture(None, "").await?;
                println!("picture removed");
            }
            _ => anyhow::bail!("give a picture, or --remove"),
        },
        Command::Username { username } => {
            client.change_username(&username).await?;
            println!("You are now @{}.", client.username());
        }
        Command::GetPicture { username, output } => {
            let person = client.find_user(&username).await?;
            match client.picture(&person.user_id)? {
                Some(bytes) => {
                    std::fs::write(&output, &bytes).with_context(|| format!("writing {}", output.display()))?;
                    println!("saved {} bytes", bytes.len());
                }
                None => println!("no picture for @{username}"),
            }
        }
        Command::Emojis => {
            for emoji in client.own_emojis()? {
                println!(":{}:  {}", emoji.name, emoji.id());
            }
        }
        Command::AddEmoji { name, path } => {
            let bytes = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
            println!("{}", client.add_emoji(&name, &bytes)?.id());
        }
        Command::SaveEmoji { id, name } => client.save_emoji(&id, &name)?,
        Command::RemoveEmoji { name } => {
            let own = client.own_emojis()?.into_iter().find(|own| own.name == name);
            client.remove_emoji(&own.with_context(|| format!("none of yours is called {name}"))?.id())?;
        }
        Command::GetEmoji { id, output } => match client.emoji_picture(&id)? {
            EmojiPicture::Here { bytes, mime } => {
                std::fs::write(&output, &bytes).with_context(|| format!("writing {}", output.display()))?;
                println!("saved {} bytes, {mime}", bytes.len());
            }
            EmojiPicture::Coming => bail!("it isn't here yet"),
            EmojiPicture::Gone => bail!("it can't be had"),
        },
        Command::GetFile { conversation, message_id, output } => {
            let id = resolve(&client, &conversation)?;
            let message = client
                .messages(&id, None, 10_000)?
                .into_iter()
                .find(|message| message.id == message_id)
                .context("no message with that id")?;
            let MessageBody::Attachment(attachment) = message.body else {
                bail!("that message isn't a file");
            };
            std::fs::write(&output, client.download_attachment(&attachment).await?)?;
            println!("Saved {}.", output.display());
        }
        Command::Sync => {
            client.sync().await?;
            client.send_waiting().await?;
        }
        Command::Rpc => rpc::serve(client).await?,
        Command::Listen => {
            let mut events = client.events();
            let stream = client.spawn_stream();
            eprintln!("Listening as @{}. Ctrl+C to stop.", me.username);
            loop {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => break,
                    event = events.recv() => match event {
                        Ok(Event::Message { message, .. }) => {
                            print!("[{}] ", client.conversation(&message.conversation_id).map(|c| c.title).unwrap_or_default());
                            print_message(&message);
                        }
                        Ok(Event::Ring { conversation_id, call_id, video, .. }) => {
                            println!("Incoming {} call in {conversation_id}: join with `join {} {call_id}`",
                                if video { "video" } else { "voice" }, &conversation_id[..8]);
                        }
                        Ok(Event::CallHandled { call_id }) => println!("Call {call_id} answered or declined elsewhere."),
                        Ok(Event::CallEnded { call_id, .. }) => println!("Call {call_id} ended."),
                        Ok(Event::ConversationsChanged) => {}
                        Ok(Event::Typing { conversation_id }) => {
                            let names = client.typing(&conversation_id);
                            if names.is_empty() {
                                println!("[{}] nobody is typing", &conversation_id[..8]);
                            } else {
                                println!("[{}] typing: {}", &conversation_id[..8], names.join(", "));
                            }
                        }
                        Ok(other) => println!("{other:?}"),
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                        Err(_) => break,
                    },
                }
            }
            stream.abort();
        }
        Command::Safety { username } => {
            let person = client.find_user(&username).await?;
            println!("{}", client.safety_number(&person.user_id)?);
            if person.key_changed {
                println!("Their key changed since you first saw it.");
            }
        }
        Command::Verify { username } => {
            let person = client.find_user(&username).await?;
            client.set_verified(&person.user_id, true)?;
            println!("Marked @{} as verified.", person.username);
        }
        Command::Block { username } => {
            let person = client.find_user(&username).await?;
            client.block(&person.user_id).await?;
        }
        Command::Unblock { username } => {
            let person = client.find_user(&username).await?;
            client.unblock(&person.user_id).await?;
        }
        Command::Call { conversation, video } => {
            let id = resolve(&client, &conversation)?;
            print_call(&client.start_call(&id, video).await?);
        }
        Command::Join { conversation, call_id } => {
            let id = resolve(&client, &conversation)?;
            print_call(&client.join_call(&id, &call_id).await?);
        }
        Command::Ring { conversation, call_id, username } => {
            let id = resolve(&client, &conversation)?;
            let person = client.find_user(&username).await?;
            client.ring(&id, &call_id, &person.user_id).await?;
        }
    }
    Ok(())
}

/// A file's type from its extension, for the few kinds apps show inline.
fn mime_for(name: &str) -> &'static str {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase());
    match extension.as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("txt") => "text/plain",
        Some("pdf") => "application/pdf",
        Some("mp4") => "video/mp4",
        Some("mp3") => "audio/mpeg",
        _ => "application/octet-stream",
    }
}
