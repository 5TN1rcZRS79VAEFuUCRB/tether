//! Caps on how fast one address can create accounts and links.

use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone)]
pub struct RateLimiter {
    window: Duration,
    limit: u32,
    hits: Arc<Mutex<HashMap<IpAddr, Vec<Instant>>>>,
}

impl RateLimiter {
    pub fn new(limit: u32, window: Duration) -> Self {
        Self {
            window,
            limit,
            hits: Arc::default(),
        }
    }

    /// Count one attempt from `address`; `false` means it's over the limit.
    pub fn allow(&self, address: IpAddr) -> bool {
        let now = Instant::now();
        let mut hits = self.hits.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        hits.retain(|_, times| {
            times.retain(|time| now.duration_since(*time) < self.window);
            !times.is_empty()
        });
        let times = hits.entry(address).or_default();
        if times.len() >= self.limit as usize {
            return false;
        }
        times.push(now);
        true
    }

    /// Take back the last attempt from `address`, when it didn't use anything up.
    pub fn refund(&self, address: IpAddr) {
        let mut hits = self.hits.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(times) = hits.get_mut(&address) {
            times.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_per_address() {
        let limiter = RateLimiter::new(2, Duration::from_secs(60));
        let one: IpAddr = "10.0.0.1".parse().unwrap();
        let two: IpAddr = "10.0.0.2".parse().unwrap();
        assert!(limiter.allow(one));
        assert!(limiter.allow(one));
        assert!(!limiter.allow(one));
        assert!(limiter.allow(two));
    }
}
