//! The desktop's portals, which ask what to share and which keys work
//! everywhere. systemd runs them for whoever is logged in.

use std::time::Duration;

/// Passes on what apps ask to the part that the desktop comes with.
const PORTAL: &str = "xdg-desktop-portal.service";

/// Get one of the portal's interfaces with `open`, the second time after the
/// portal has caught up with the desktop, if it's behind.
pub async fn reach<T, F>(open: impl Fn() -> F) -> ashpd::Result<T>
where
    F: Future<Output = ashpd::Result<T>>,
{
    let error = match open().await {
        Ok(interface) => return Ok(interface),
        Err(error) => error,
    };
    match catch_up().await {
        Ok(true) => open().await,
        Ok(false) => Err(error),
        Err(other) => {
            tracing::info!("couldn't check the portal: {other}");
            Err(error)
        }
    }
}

/// The portal looks only once, as it starts, for the part of the desktop that
/// does the asking. If any program calls it before somebody logs in, there's
/// none yet, and until they log out it says that it can't do this. Start it
/// again then. Says whether it was.
async fn catch_up() -> anyhow::Result<bool> {
    let portal = Service::new(PORTAL).await?;
    let Some(since) = portal.since().await? else { return Ok(false) };
    // What it would be started with now.
    let now: Vec<String> = portal.manager.get_property("Environment").await?;
    let process: u32 = portal.read("org.freedesktop.systemd1.Service").await?.get_property("MainPID").await?;
    if !is_behind(&std::fs::read(format!("/proc/{process}/environ"))?, &now) {
        return Ok(false);
    }
    tracing::info!("the portal was started before the desktop was: starting it again");
    portal.restart(since).await?;
    Ok(true)
}

/// Whether what a program was started with names another desktop than there
/// is now, or none.
fn is_behind(then: &[u8], now: &[String]) -> bool {
    const NAME: &str = "XDG_CURRENT_DESKTOP=";
    let then = then.split(|byte| *byte == 0).find_map(|entry| entry.strip_prefix(NAME.as_bytes()));
    let now = now.iter().find_map(|entry| entry.strip_prefix(NAME)).filter(|desktop| !desktop.is_empty());
    now.is_some_and(|now| then != Some(now.as_bytes()))
}

/// One of the services.
pub struct Service {
    connection: zbus::Connection,
    manager: zbus::Proxy<'static>,
    name: &'static str,
}

impl Service {
    pub async fn new(name: &'static str) -> zbus::Result<Self> {
        let connection = zbus::Connection::session().await?;
        let manager = zbus::Proxy::new(
            &connection,
            "org.freedesktop.systemd1",
            "/org/freedesktop/systemd1",
            "org.freedesktop.systemd1.Manager",
        )
        .await?;
        Ok(Self { connection, manager, name })
    }

    /// Read fresh every time: systemd only reports changes to those who ask.
    async fn read(&self, interface: &'static str) -> zbus::Result<zbus::Proxy<'static>> {
        let path: zbus::OwnedObjectPath = self.manager.call("GetUnit", &(self.name,)).await?;
        zbus::proxy::Builder::new(&self.connection)
            .destination("org.freedesktop.systemd1")
            .path(path)
            .interface(interface)
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
            .await
    }

    /// When it was started, in microseconds, or `None` if it isn't running.
    pub async fn since(&self) -> zbus::Result<Option<u64>> {
        let unit = self.read("org.freedesktop.systemd1.Unit").await?;
        if unit.get_property::<String>("ActiveState").await? != "active" {
            return Ok(None);
        }
        Ok(Some(unit.get_property("ActiveEnterTimestamp").await?))
    }

    /// Done once the new one is up (it's up when it has its D-Bus name).
    pub async fn restart(&self, since: u64) -> zbus::Result<()> {
        let _job: zbus::OwnedObjectPath = self.manager.call("RestartUnit", &(self.name, "replace")).await?;
        for _ in 0..50 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if self.since().await?.is_some_and(|now| now > since) {
                break;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_portal_that_came_before_the_desktop_is_behind() {
        let kde = ["LANG=en_US.UTF-8".to_owned(), "XDG_CURRENT_DESKTOP=KDE".to_owned()];
        assert!(is_behind(b"", &kde));
        assert!(is_behind(b"HOME=/home/bob\0LANG=C\0", &kde));
        assert!(is_behind(b"HOME=/home/bob\0XDG_CURRENT_DESKTOP=GNOME\0", &kde));
        assert!(is_behind(b"XDG_CURRENT_DESKTOP=\0", &kde));
        assert!(!is_behind(b"HOME=/home/bob\0XDG_CURRENT_DESKTOP=KDE\0LANG=C\0", &kde));
        // Starting it again wouldn't tell it either.
        assert!(!is_behind(b"", &[]));
        assert!(!is_behind(b"HOME=/home/bob\0", &["XDG_CURRENT_DESKTOP=".to_owned()]));
        // Another word that ends the same.
        assert!(is_behind(b"OLD_XDG_CURRENT_DESKTOP=KDE\0", &kde));
    }
}
