//! Waking up phones that aren't connected: Firebase Cloud Messaging for
//! Android, APNs for iOS. Pushes never carry content, only "check your inbox"
//! or "a call is ringing".

use rusqlite::{OptionalExtension, params};

use crate::db::Db;

#[derive(Clone, Default)]
pub struct Pusher {}

impl Pusher {
    /// Wake `device_id` if it has a push service registered.
    pub async fn wake(&self, db: &Db, device_id: &str, ring: bool) {
        let device = device_id.to_owned();
        let target = db
            .call(move |connection| {
                Ok(connection
                    .query_row(
                        "SELECT push_service FROM devices WHERE device_id = ?1 AND push_service IS NOT NULL",
                        params![device],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()?)
            })
            .await
            .ok()
            .flatten();
        if let Some(service) = target.filter(|service| service != "none") {
            // FCM and APNs senders arrive with the phone apps (phases 3 and 5).
            tracing::debug!(device = device_id, service, ring, "push not sent: no sender configured");
        }
    }
}
