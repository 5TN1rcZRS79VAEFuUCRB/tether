use std::os::fd::{AsRawFd, OwnedFd};

use anyhow::Context;
use ashpd::desktop::{
    PersistMode,
    screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType},
};
use gtk::prelude::IsA;

use super::{SOUND_CHUNK, Sound, owner};
use crate::{
    call::{
        capture::{Capture, Outputs},
        engine::Cancelled,
    },
    share_picker,
};

/// The portal asks what to share, so there's nothing to choose beforehand,
/// except when a share carries on: then it's what was picked before.
#[derive(Clone)]
pub struct Choice {
    again: Option<String>,
}

pub async fn pick(_parent: &impl IsA<gtk::Widget>) -> Option<Choice> {
    Some(Choice { again: None })
}

/// The portal session; the share lasts as long as it does.
pub struct Session {
    /// Missing in test rigs.
    portal: Option<(ashpd::desktop::Session<Screencast>, Screencast, OwnedFd)>,
    /// What was picked, when it was Tether's own picker that asked.
    picked: Option<String>,
    /// The app whose window this is, when the desktop says.
    app: Option<owner::App>,
}

impl Session {
    pub async fn close(self) {
        if let Some((session, _portal, _fd)) = self.portal {
            let _ = session.close().await;
        }
    }

    /// The same screen or window once more, without asking. Only Tether's
    /// own picker can do that.
    pub fn again(&self) -> Option<Choice> {
        self.picked.clone().map(|line| Choice { again: Some(line) })
    }

    /// Whose sound to share: a window's app, or with `None`, every app.
    pub fn app(&self) -> Option<owner::App> {
        self.app.clone()
    }
}

/// How long the portal may take when it needn't ask anyone.
const ANSWER_WITHIN: std::time::Duration = std::time::Duration::from_secs(2);

pub async fn start(choice: Choice, mut outputs: Outputs) -> anyhow::Result<(Capture, Session)> {
    // Test rigs share whatever the GStreamer source named in this file gives,
    // as nobody's there to answer the portal.
    if let Some(file) = std::env::var_os("TETHER_TEST_SCREEN") {
        let source = std::fs::read_to_string(file)?;
        outputs.on_stall = None;
        let capture =
            tokio::task::spawn_blocking(move || Capture::screen_from(source.trim(), true, Default::default(), outputs))
                .await??;
        return Ok((capture, Session { portal: None, picked: None, app: None }));
    }
    if let Err(error) = ready_picker().await {
        tracing::info!("couldn't check the screen-share portal: {error}");
    }
    let portal = Screencast::new().await.context("Screen sharing isn't available here")?;
    let session = portal.create_session(Default::default()).await?;
    let options = SelectSourcesOptions::default()
        .set_cursor_mode(CursorMode::EMBEDDED)
        .set_sources(SourceType::MONITOR | SourceType::WINDOW)
        .set_multiple(false)
        .set_persist_mode(PersistMode::DoNot);
    if let Err(error) = share_picker::prepare(choice.again.as_deref())
        && choice.again.is_some()
    {
        let _ = session.close().await;
        return Err(error.into());
    }
    // A picker closed without choosing is reported by either call.
    let answer = async {
        portal.select_sources(&session, options).await?.response()?;
        portal.start(&session, None, Default::default()).await?.response()
    };
    // Nobody is asked when it's the same again, so it's quick, or the portal
    // crashed and will never answer.
    let answer = if choice.again.is_some() {
        tokio::time::timeout(ANSWER_WITHIN, answer).await.ok()
    } else {
        Some(answer.await)
    };
    let picked = share_picker::picked();
    let Some(answer) = answer else {
        let _ = tokio::time::timeout(ANSWER_WITHIN, session.close()).await;
        anyhow::bail!("the screen-share portal didn't answer");
    };
    if picked.is_none() {
        // It can't be opened again without asking.
        outputs.on_stall = None;
    }
    let streams = match answer {
        Ok(streams) => streams,
        Err(ashpd::Error::Response(ashpd::desktop::ResponseError::Cancelled)) => {
            let _ = session.close().await;
            return Err(Cancelled.into());
        }
        Err(error) => {
            let _ = session.close().await;
            return Err(error.into());
        }
    };
    let stream = streams.streams().first().ok_or_else(|| anyhow::anyhow!("Nothing was picked to share."))?;
    let node = stream.pipe_wire_node_id();
    let window = stream.source_type() == Some(SourceType::WINDOW);
    let app = match picked.as_deref().and_then(share_picker::window).filter(|_| window) {
        Some((id, title)) => owner::of_window(&id, &title).await,
        None => None,
    };
    if window {
        tracing::info!(?app, "sharing a window");
    }
    let fd = portal.open_pipe_wire_remote(&session, Default::default()).await?;
    let raw = fd.as_raw_fd();
    match tokio::task::spawn_blocking(move || Capture::screen(raw, node, window, outputs)).await? {
        Ok(capture) => Ok((capture, Session { portal: Some((session, portal, fd)), picked, app })),
        Err(error) => {
            let _ = session.close().await;
            Err(error)
        }
    }
}

/// Start tether-sound, which hears `app` (a shared window's), or with
/// `None` every app; never this one.
pub async fn sound(app: Option<&owner::App>) -> anyhow::Result<Sound> {
    let helper = std::env::current_exe()?.with_file_name("tether-sound");
    let mut command = tokio::process::Command::new(&helper);
    command.arg("--exclude-pid").arg(std::process::id().to_string());
    if let Some(pid) = app.and_then(|app| app.pid) {
        command.arg("--only-pid").arg(pid.to_string());
    }
    if let Some(app_id) = app.and_then(|app| app.app_id.as_deref()) {
        command.arg("--only-app").arg(app_id);
    }
    let mut child = command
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

/// The wlroots screen-share portal reads its settings only when it starts,
/// so after Tether's installer names Tether's picker in them, a portal that
/// was already running keeps offering its own (or none). Restart it then,
/// once: the settings are newer than the portal. It's run by systemd on
/// the desktops that use it.
async fn ready_picker() -> anyhow::Result<()> {
    let Some(config) = portal_config() else { return Ok(()) };
    let Ok(text) = std::fs::read_to_string(&config) else { return Ok(()) };
    let ours =
        text.lines().any(|line| line.trim_start().starts_with("chooser_cmd") && line.contains(share_picker::ARGUMENT));
    if !ours {
        return Ok(());
    }
    let written = std::fs::metadata(&config)?.modified()?;
    const UNIT: &str = "xdg-desktop-portal-wlr.service";
    let connection = zbus::Connection::session().await?;
    let manager = zbus::Proxy::new(
        &connection,
        "org.freedesktop.systemd1",
        "/org/freedesktop/systemd1",
        "org.freedesktop.systemd1.Manager",
    )
    .await?;
    // Read fresh every time: systemd only reports changes to those who ask.
    let unit = async || -> zbus::Result<zbus::Proxy<'static>> {
        let path: zbus::OwnedObjectPath = manager.call("GetUnit", &(UNIT,)).await?;
        zbus::proxy::Builder::new(&connection)
            .destination("org.freedesktop.systemd1")
            .path(path)
            .interface("org.freedesktop.systemd1.Unit")
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await
    };
    let current = unit().await?;
    if current.get_property::<String>("ActiveState").await? != "active" {
        // Not running: it reads the settings when it next starts.
        return Ok(());
    }
    let since: u64 = current.get_property("ActiveEnterTimestamp").await?;
    if std::time::UNIX_EPOCH + std::time::Duration::from_micros(since) >= written {
        return Ok(());
    }
    tracing::info!("restarting the screen-share portal so it uses Tether's picker");
    let _job: zbus::OwnedObjectPath = manager.call("RestartUnit", &(UNIT, "replace")).await?;
    // Ready once the new one is up (it's up when it has its D-Bus name).
    for _ in 0..50 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let restarted = unit().await?;
        if restarted.get_property::<String>("ActiveState").await? == "active"
            && restarted.get_property::<u64>("ActiveEnterTimestamp").await? > since
        {
            break;
        }
    }
    Ok(())
}

/// The settings file xdg-desktop-portal-wlr reads, as it picks it: one
/// named after the desktop wins over the plain one.
fn portal_config() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| std::path::Path::new(&home).join(".config")))?
        .join("xdg-desktop-portal-wlr");
    let desktops = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    for desktop in desktops.split(':').filter(|desktop| !desktop.is_empty()) {
        let named = base.join(desktop);
        if named.is_file() {
            return Some(named);
        }
    }
    Some(base.join("config"))
}
