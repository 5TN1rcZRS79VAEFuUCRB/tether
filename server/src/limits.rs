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
        Self { window, limit, hits: Arc::default() }
    }

    /// Count one attempt from `address`; `false` means it's over the limit.
    pub fn allow(&self, address: IpAddr) -> bool {
        let address = network(address);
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
        let address = network(address);
        let mut hits = self.hits.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(times) = hits.get_mut(&address) {
            times.pop();
        }
    }
}

/// One home or phone gets a whole IPv6 /64, so that's what counts as one address.
fn network(address: IpAddr) -> IpAddr {
    match address {
        IpAddr::V6(v6) if v6.to_ipv4_mapped().is_none() => {
            let segments = v6.segments();
            IpAddr::V6(std::net::Ipv6Addr::new(segments[0], segments[1], segments[2], segments[3], 0, 0, 0, 0))
        }
        IpAddr::V6(v6) => IpAddr::V4(v6.to_ipv4_mapped().expect("checked")),
        v4 => v4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ipv6_network_is_one_address() {
        let limiter = RateLimiter::new(1, Duration::from_secs(60));
        assert!(limiter.allow("2001:db8:1:2::1".parse().unwrap()));
        assert!(!limiter.allow("2001:db8:1:2:ffff::9".parse().unwrap()), "same /64");
        assert!(limiter.allow("2001:db8:1:3::1".parse().unwrap()));
    }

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
