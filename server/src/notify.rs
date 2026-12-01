//! Wakes up devices that are connected over the WebSocket stream.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use tokio::sync::watch;

/// One channel per device, holding the newest inbox sequence number.
#[derive(Clone, Default)]
pub struct Notifier(Arc<Mutex<HashMap<String, watch::Sender<u64>>>>);

impl Notifier {
    /// Listen for new inbox items for `device_id`.
    pub fn subscribe(&self, device_id: &str) -> watch::Receiver<u64> {
        let mut channels = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        channels
            .entry(device_id.to_owned())
            .or_insert_with(|| watch::channel(0).0)
            .subscribe()
    }

    /// Tell `device_id` that item `seq` is waiting. Returns whether anyone is
    /// listening, so the caller knows whether to send a push instead.
    pub fn notify(&self, device_id: &str, seq: u64) -> bool {
        let mut channels = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(sender) = channels.get(device_id) else {
            return false;
        };
        if sender.receiver_count() == 0 {
            channels.remove(device_id);
            return false;
        }
        sender.send_replace(seq);
        true
    }
}
