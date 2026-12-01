use std::os::fd::{AsRawFd, OwnedFd};

use anyhow::Context;
use ashpd::desktop::{
    PersistMode,
    screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType},
};
use gtk::prelude::IsA;

use super::{SOUND_CHUNK, Sound};
use crate::call::{
    capture::{Capture, Outputs},
    engine::Cancelled,
};

/// The portal asks what to share, so there's nothing to choose beforehand.
pub struct Choice;

pub async fn pick(_parent: &impl IsA<gtk::Widget>) -> Option<Choice> {
    Some(Choice)
}

/// The portal session; the share lasts as long as it does.
pub struct Session {
    _fd: OwnedFd,
    session: ashpd::desktop::Session<Screencast>,
    _portal: Screencast,
}

impl Session {
    pub async fn close(self) {
        let _ = self.session.close().await;
    }
}

pub async fn start(_choice: Choice, outputs: Outputs) -> anyhow::Result<(Capture, Session)> {
    let portal = Screencast::new().await.context("Screen sharing isn't available here")?;
    let session = portal.create_session(Default::default()).await?;
    let options = SelectSourcesOptions::default()
        .set_cursor_mode(CursorMode::EMBEDDED)
        .set_sources(SourceType::MONITOR | SourceType::WINDOW)
        .set_multiple(false)
        .set_persist_mode(PersistMode::DoNot);
    portal.select_sources(&session, options).await?.response()?;
    let streams = match portal.start(&session, None, Default::default()).await?.response() {
        Ok(streams) => streams,
        Err(ashpd::Error::Response(ashpd::desktop::ResponseError::Cancelled)) => {
            let _ = session.close().await;
            return Err(Cancelled.into());
        }
        Err(error) => return Err(error.into()),
    };
    let node = streams.streams().first().ok_or_else(|| anyhow::anyhow!("Nothing was picked to share."))?;
    let node = node.pipe_wire_node_id();
    let fd = portal.open_pipe_wire_remote(&session, Default::default()).await?;
    let raw = fd.as_raw_fd();
    match tokio::task::spawn_blocking(move || Capture::screen(raw, node, outputs)).await? {
        Ok(capture) => Ok((capture, Session { _fd: fd, session, _portal: portal })),
        Err(error) => {
            let _ = session.close().await;
            Err(error)
        }
    }
}

/// Start tether-sound, which hears every app except this one.
pub async fn sound() -> anyhow::Result<Sound> {
    let helper = std::env::current_exe()?.with_file_name("tether-sound");
    let mut child = tokio::process::Command::new(&helper)
        .arg("--exclude-pid")
        .arg(std::process::id().to_string())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .with_context(|| format!("couldn't start {}", helper.display()))?;
    let mut stdout = child.stdout.take().ok_or_else(|| anyhow::anyhow!("no output"))?;
    let (sender, chunks) = tokio::sync::mpsc::channel(50);
    tokio::spawn(async move {
        use tokio::io::AsyncReadExt;
        // 16-bit samples.
        let mut bytes = vec![0u8; SOUND_CHUNK * 2];
        while stdout.read_exact(&mut bytes).await.is_ok() {
            let chunk = bytes.as_chunks::<2>().0.iter().map(|pair| i16::from_le_bytes(*pair)).collect();
            if sender.send(chunk).await.is_err() {
                break;
            }
        }
    });
    // Killed when dropped; its stdin closing also tells it to stop.
    Ok(Sound { _keep: Box::new(child), chunks })
}
