//! The desktop's GlobalShortcuts portal.

use std::{collections::HashMap, str::FromStr};

use ashpd::{
    AppID,
    desktop::{
        ResponseError, Session,
        global_shortcuts::{GlobalShortcuts, NewShortcut},
    },
};
use futures_util::StreamExt as _;

use super::{ACTIONS, Press, change};
use crate::{APP_ID, call::portal::reach, rt};

/// The desktop asks, and changes them, too.
pub const ASKED_HERE: bool = false;
/// As portals write them.
const FIRST: [&str; 2] = ["CTRL+ALT+m", "CTRL+ALT+SHIFT+m"];
pub const NOT_HERE: &str = "This desktop has no keys for apps that aren't in front";

/// The keys go back when this is dropped.
pub struct Held {
    _end: tokio::sync::oneshot::Sender<()>,
}

/// Take the keys that were chosen; what's pressed goes to `pressed`.
pub fn hold(pressed: async_channel::Sender<Press>) -> Held {
    let (end, mut ended) = tokio::sync::oneshot::channel();
    rt::runtime().spawn(async move {
        let listening = async {
            let (portal, session) = open().await?;
            let presses = portal.receive_activated().await?;
            // It only asks if it doesn't know them yet. They may have been
            // changed in the desktop's settings.
            let keys = bind(&portal, &session).await?;
            change(|settings| settings.keys = keys);
            anyhow::Ok((session, presses))
        };
        let (session, mut presses) = tokio::select! {
            _ = &mut ended => return,
            listening = listening => match listening {
                Ok(listening) => listening,
                Err(error) => return tracing::warn!("keys that work everywhere: {error:#}"),
            }
        };
        tracing::info!("the keys that work everywhere are on");
        loop {
            tokio::select! {
                _ = &mut ended => break,
                press = presses.next() => {
                    let Some(press) = press else { break };
                    if let Some(action) = ACTIONS.iter().find(|action| action.name == press.shortcut_id()) {
                        let _ = pressed.send(action.press).await;
                    }
                }
            }
        }
        let _ = session.close().await;
    });
    Held { _end: end }
}

/// Have the desktop ask which keys. None if it was cancelled.
pub async fn choose() -> anyhow::Result<Option<HashMap<String, String>>> {
    rt::run(async {
        let (portal, session) = open().await?;
        let chosen = bind(&portal, &session).await;
        let _ = session.close().await;
        match chosen {
            Err(error)
                if matches!(
                    error.downcast_ref::<ashpd::Error>(),
                    Some(ashpd::Error::Response(ResponseError::Cancelled))
                ) =>
            {
                Ok(None)
            }
            chosen => chosen.map(Some),
        }
    })
    .await
}

pub fn taken(_keys: &str) -> bool {
    false
}

/// In the desktop's words already.
pub fn said(keys: &str) -> String {
    keys.to_owned()
}

async fn open() -> anyhow::Result<(GlobalShortcuts, Session<GlobalShortcuts>)> {
    let portal = reach(|| async {
        // Of its own: an app says who it is before anything else it asks of
        // the portals, and sharing a screen may have come first.
        let connection = zbus::Connection::session().await?;
        let app = AppID::from_str(APP_ID)?;
        if let Err(error) = ashpd::register_host_app_with_connection(connection.clone(), app).await {
            tracing::info!("the desktop goes by how Tether was started: {error}");
        }
        GlobalShortcuts::with_connection(connection).await
    })
    .await?;
    let session = portal.create_session(Default::default()).await?;
    Ok((portal, session))
}

async fn bind(portal: &GlobalShortcuts, session: &Session<GlobalShortcuts>) -> anyhow::Result<HashMap<String, String>> {
    let wanted: Vec<NewShortcut> = ACTIONS
        .iter()
        .zip(FIRST)
        .map(|(action, keys)| NewShortcut::new(action.name, action.title).preferred_trigger(keys))
        .collect();
    let bound = portal.bind_shortcuts(session, &wanted, None, Default::default()).await?.response()?;
    Ok(bound
        .shortcuts()
        .iter()
        .map(|shortcut| (shortcut.id().to_owned(), shortcut.trigger_description().to_owned()))
        .collect())
}
