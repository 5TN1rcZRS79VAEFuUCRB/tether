//! The account's devices: which there are, signing one of them out, and
//! noticing that it was this one.

use rusqlite::params;
use tether_proto::OwnDevice;

use crate::{
    Client, Device,
    error::{Error, Result},
    views::Event,
};

/// What the server answers a device that was removed from its account, or
/// whose account is gone.
const SIGNED_OUT: &str = "signed_out";

impl Error {
    pub(crate) fn is_signed_out(&self) -> bool {
        self.code() == Some(SIGNED_OUT)
    }
}

impl Client {
    /// This account's devices, this one first and the others by when they
    /// were last used. None from a server too old to say.
    pub async fn devices(&self) -> Result<Vec<Device>> {
        let mut devices: Vec<Device> = match self.api().get::<Vec<OwnDevice>>("/v1/devices").await {
            Ok(devices) => devices,
            Err(Error::Server { status: 404 | 405, .. }) => return Ok(Vec::new()),
            Err(error) => return Err(error),
        }
        .into_iter()
        .map(|device| Device {
            current: device.device_id == self.account().device_id,
            id: device.device_id,
            name: device.name,
            platform: device.platform,
            added_at: device.created_at,
            last_used: device.last_seen,
        })
        .collect();
        devices.sort_by_key(|device| (!device.current, -device.last_used));
        Ok(devices)
    }

    /// Sign another of this account's devices out: it's taken out of every
    /// conversation, and gets nothing any more.
    pub async fn remove_device(&self, device_id: &str) -> Result<()> {
        if device_id == self.account().device_id {
            return Err(Error::Invalid("That's this device.".into()));
        }
        self.api().delete(&format!("/v1/devices/{device_id}")).await
    }

    /// Take this device out of the account. What's on it is still there
    /// after: [`Client::erase`] it. The last device can only go when there's
    /// a recovery key to get the account back with.
    pub async fn sign_out(&self) -> Result<()> {
        let alone = self.devices().await?.len() < 2;
        if alone && !self.recovery_enabled().await? {
            return Err(Error::Invalid(
                "This is your only device: without a recovery key, signing out would lose your account for good."
                    .into(),
            ));
        }
        // What only this device has, for the others (or the next).
        match self.share_history_now(true).await {
            Err(error) if alone => return Err(error),
            Err(error) => tracing::warn!("couldn't share history before signing out: {error}"),
            Ok(()) => {}
        }
        if alone {
            // The server keeps it, to know which conversations to bring back
            // when the account is recovered. It just isn't woken any more.
            return self.register_push("none", None, None, None).await;
        }
        self.api().delete(&format!("/v1/devices/{}", self.account().device_id)).await
    }

    /// Whether this device isn't part of the account any more: it was removed
    /// on another one, or the account was recovered elsewhere or deleted.
    /// [`Event::SignedOut`] says so when it happens.
    pub fn signed_out(&self) -> bool {
        *self.api().signed_out.borrow()
    }

    /// Remember it for the next start, and say so.
    pub(crate) async fn watch_sign_in(&self) {
        let mut signed_out = self.api().signed_out.subscribe();
        // It may have come out before this was watching.
        let mut noted = self
            .db()
            .query_row("SELECT signed_out FROM account WHERE id = 1", [], |row| row.get(0))
            .unwrap_or_else(|_| self.signed_out());
        loop {
            let now = *signed_out.borrow_and_update();
            if now == noted {
                if signed_out.changed().await.is_err() {
                    return;
                }
                continue;
            }
            noted = now;
            if let Err(error) = self.db().execute("UPDATE account SET signed_out = ?1 WHERE id = 1", params![now]) {
                tracing::warn!("couldn't note whether this device is signed in: {error}");
            }
            tracing::warn!(signed_out = now, "whether this device is part of its account changed");
            // The server may have been wrong about it: then all is as before.
            self.emit(if now { Event::SignedOut } else { Event::ConversationsChanged });
        }
    }
}
