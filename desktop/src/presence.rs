//! Whether someone is at this computer, in any app. While they are, Tether
//! counts as in use here, so their phone stays quiet; the computer shows the
//! notification instead.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

const UNKNOWN: u8 = 0;
const HERE: u8 = 1;
const AWAY: u8 = 2;

#[derive(Clone)]
pub struct Presence(Arc<AtomicU8>);

impl Presence {
    /// Away once nothing's been touched for `after`.
    pub fn watch(after: Duration) -> Self {
        let state = Arc::new(AtomicU8::new(UNKNOWN));
        let watched = state.clone();
        let started = std::thread::Builder::new().name("presence".into()).spawn(move || {
            if let Err(error) = platform::watch(&watched, after) {
                watched.store(UNKNOWN, Ordering::Relaxed);
                tracing::info!("can't tell when this computer is in use: {error:#}");
            }
        });
        if let Err(error) = started {
            tracing::warn!("couldn't watch for use: {error}");
        }
        Self(state)
    }

    /// Whether someone's at the computer, if it can tell.
    pub fn here(&self) -> Option<bool> {
        match self.0.load(Ordering::Relaxed) {
            HERE => Some(true),
            AWAY => Some(false),
            _ => None,
        }
    }
}

/// The compositor says when input stops and starts again (ext-idle-notify).
#[cfg(target_os = "linux")]
mod platform {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU8, Ordering};
    use std::time::Duration;

    use anyhow::Context;
    use wayland_client::globals::{GlobalListContents, registry_queue_init};
    use wayland_client::protocol::{wl_registry, wl_seat};
    use wayland_client::{Connection, Dispatch, QueueHandle};
    use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notification_v1::{self, ExtIdleNotificationV1};
    use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notifier_v1::ExtIdleNotifierV1;

    use super::{AWAY, HERE};

    struct Watcher(Arc<AtomicU8>);

    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Watcher {
        fn event(
            _: &mut Self,
            _: &wl_registry::WlRegistry,
            _: wl_registry::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    impl Dispatch<wl_seat::WlSeat, ()> for Watcher {
        fn event(_: &mut Self, _: &wl_seat::WlSeat, _: wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
    }

    impl Dispatch<ExtIdleNotifierV1, ()> for Watcher {
        fn event(
            _: &mut Self,
            _: &ExtIdleNotifierV1,
            _: <ExtIdleNotifierV1 as wayland_client::Proxy>::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    impl Dispatch<ExtIdleNotificationV1, ()> for Watcher {
        fn event(
            watcher: &mut Self,
            _: &ExtIdleNotificationV1,
            event: ext_idle_notification_v1::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            match event {
                ext_idle_notification_v1::Event::Idled => watcher.0.store(AWAY, Ordering::Relaxed),
                ext_idle_notification_v1::Event::Resumed => watcher.0.store(HERE, Ordering::Relaxed),
                _ => {}
            }
        }
    }

    pub fn watch(state: &Arc<AtomicU8>, after: Duration) -> anyhow::Result<()> {
        // Its own connection: GTK's stays GTK's.
        let connection = Connection::connect_to_env().context("not on Wayland")?;
        let (globals, mut queue) = registry_queue_init::<Watcher>(&connection)?;
        let handle = queue.handle();
        let seat: wl_seat::WlSeat = globals.bind(&handle, 1..=1, ()).context("no seat")?;
        let notifier: ExtIdleNotifierV1 =
            globals.bind(&handle, 1..=1, ()).context("the desktop doesn't say when it's idle")?;
        notifier.get_idle_notification(after.as_millis().try_into().unwrap_or(u32::MAX), &seat, &handle, ());
        // Tether just started, or was just opened: someone's here.
        state.store(HERE, Ordering::Relaxed);
        let mut watcher = Watcher(state.clone());
        loop {
            queue.blocking_dispatch(&mut watcher)?;
        }
    }
}

/// Windows keeps the time of the last key press or mouse move.
#[cfg(windows)]
mod platform {
    use std::sync::atomic::{AtomicU8, Ordering};
    use std::time::Duration;

    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

    use super::{AWAY, HERE};

    pub fn watch(state: &std::sync::Arc<AtomicU8>, after: Duration) -> anyhow::Result<()> {
        loop {
            let mut info = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
            // SAFETY: `info` is a valid LASTINPUTINFO with its size filled in.
            if unsafe { GetLastInputInfo(&mut info) } == 0 {
                anyhow::bail!("Windows didn't say when it was last used");
            }
            // SAFETY: no arguments.
            let idle = Duration::from_millis(u64::from(unsafe { GetTickCount() }.wrapping_sub(info.dwTime)));
            state.store(if idle >= after { AWAY } else { HERE }, Ordering::Relaxed);
            std::thread::sleep(Duration::from_secs(5));
        }
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod platform {
    use std::sync::atomic::AtomicU8;
    use std::time::Duration;

    pub fn watch(_: &std::sync::Arc<AtomicU8>, _: Duration) -> anyhow::Result<()> {
        anyhow::bail!("not on this system")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs a real desktop, so only when asked: TETHER_TEST_PRESENCE=1.
    /// Don't touch the computer for a few seconds after it starts.
    #[test]
    fn notices_when_nobody_is_here() {
        if std::env::var_os("TETHER_TEST_PRESENCE").is_none() {
            return;
        }
        let presence = Presence::watch(Duration::from_secs(1));
        let mut seen = Vec::new();
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(250));
            seen.push(presence.here());
        }
        println!("{seen:?}");
        assert!(seen.contains(&Some(true)) && seen.contains(&Some(false)), "{seen:?}");
    }
}
