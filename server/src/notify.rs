//! Wakes up devices that are connected over the WebSocket stream.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use tether_proto::StreamEvent;
use tokio::sync::{broadcast, watch};

/// Signals a device can fall behind by before older ones are dropped.
const SIGNAL_BACKLOG: usize = 64;

struct Channel {
    /// The newest inbox sequence number.
    seq: watch::Sender<u64>,
    /// Short-lived signals, for whoever is connected right now.
    signals: broadcast::Sender<StreamEvent>,
}

/// What a connected device listens to.
pub struct Subscription {
    pub seq: watch::Receiver<u64>,
    pub signals: broadcast::Receiver<StreamEvent>,
}

/// One channel per device.
#[derive(Clone, Default)]
pub struct Notifier(Arc<Mutex<HashMap<String, Channel>>>);

impl Notifier {
    /// Listen for new inbox items and signals for `device_id`.
    pub fn subscribe(&self, device_id: &str) -> Subscription {
        let mut channels = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let channel = channels
            .entry(device_id.to_owned())
            .or_insert_with(|| Channel { seq: watch::channel(0).0, signals: broadcast::channel(SIGNAL_BACKLOG).0 });
        Subscription { seq: channel.seq.subscribe(), signals: channel.signals.subscribe() }
    }

    /// Tell `device_id` that item `seq` is waiting. Returns whether anyone is
    /// listening, so the caller knows whether to send a push instead.
    pub fn notify(&self, device_id: &str, seq: u64) -> bool {
        let mut channels = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(channel) = channels.get(device_id) else {
            return false;
        };
        if channel.seq.receiver_count() == 0 {
            channels.remove(device_id);
            return false;
        }
        channel.seq.send_replace(seq);
        true
    }

    /// Pass a signal to `device_id` if it's connected; otherwise it's lost.
    pub fn signal(&self, device_id: &str, event: StreamEvent) {
        let channels = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(channel) = channels.get(device_id) {
            let _ = channel.signals.send(event);
        }
    }
}
