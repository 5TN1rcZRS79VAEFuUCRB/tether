//! Wakes up devices that are connected over the WebSocket stream.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use tether_proto::StreamEvent;
use tokio::sync::{broadcast, watch};

use crate::ds::DeviceRef;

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

    /// Whether `device_id` is connected.
    pub fn listening(&self, device_id: &str) -> bool {
        let channels = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        channels.get(device_id).is_some_and(|channel| channel.signals.receiver_count() > 0)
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

    /// End `device_id`'s connections: it's signed out.
    pub fn close(&self, device_id: &str) {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).remove(device_id);
    }

    /// Pass a signal to `device_id` if it's connected; otherwise it's lost.
    pub fn signal(&self, device_id: &str, event: StreamEvent) {
        let channels = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(channel) = channels.get(device_id) {
            let _ = channel.signals.send(event);
        }
    }
}

/// Which devices someone is using right now. In memory only, and only as
/// long as the device's connection.
#[derive(Clone, Default)]
pub struct InUse(Arc<Mutex<Vec<(u64, DeviceRef)>>>);

/// One connection's part in it.
pub struct Usage {
    all: InUse,
    id: u64,
    device: DeviceRef,
}

impl InUse {
    pub fn connection(&self, device: DeviceRef) -> Usage {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Usage { all: self.clone(), id: NEXT.fetch_add(1, Ordering::Relaxed), device }
    }

    pub fn devices(&self) -> Vec<DeviceRef> {
        let devices = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        devices.iter().map(|(_, device)| device.clone()).collect()
    }
}

impl Usage {
    pub fn set(&self, in_use: bool) {
        let mut devices = self.all.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        devices.retain(|(id, _)| *id != self.id);
        if in_use {
            devices.push((self.id, self.device.clone()));
        }
    }
}

impl Drop for Usage {
    fn drop(&mut self) {
        self.set(false);
    }
}
