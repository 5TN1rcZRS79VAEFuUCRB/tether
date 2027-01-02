//! Caps on how fast one address can create accounts and links, and on how
//! much one account can ask for.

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

/// How much each account may do: so much at once, and more of it back as time
/// goes by.
#[derive(Clone)]
pub struct Allowance {
    at_once: f64,
    per_second: f64,
    left: Arc<Mutex<HashMap<String, (f64, Instant)>>>,
}

impl Allowance {
    pub fn new(at_once: u32, per_second: f64) -> Self {
        Self { at_once: at_once.into(), per_second, left: Arc::default() }
    }

    /// Whether `who` may do one more.
    pub fn take(&self, who: &str) -> bool {
        let now = Instant::now();
        let left_by_now = |(left, at): (f64, Instant)| {
            (left + now.duration_since(at).as_secs_f64() * self.per_second).min(self.at_once)
        };
        let mut all = self.left.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        // Whoever has all of it again needn't be remembered.
        if all.len() >= 1000 && all.len() == all.capacity() {
            all.retain(|_, last| left_by_now(*last) < self.at_once);
        }
        let left = all.get(who).map_or(self.at_once, |last| left_by_now(*last));
        let enough = left >= 1.0;
        all.insert(who.to_owned(), (if enough { left - 1.0 } else { left }, now));
        enough
    }
}

/// How many of something each account or device has going on.
#[derive(Clone, Default)]
pub struct Underway(Arc<Mutex<HashMap<String, usize>>>);

/// One of them, until it's dropped.
pub struct Going {
    all: Underway,
    who: String,
}

impl Underway {
    /// One more, unless there are `most` already.
    pub fn start(&self, who: &str, most: usize) -> Option<Going> {
        let mut all = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let going = all.entry(who.to_owned()).or_default();
        if *going >= most {
            return None;
        }
        *going += 1;
        Some(Going { all: self.clone(), who: who.to_owned() })
    }
}

impl Drop for Going {
    fn drop(&mut self) {
        let mut all = self.all.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(going) = all.get_mut(&self.who) {
            *going -= 1;
            if *going == 0 {
                all.remove(&self.who);
            }
        }
    }
}

/// One home or phone gets a whole IPv6 /64, so that's what counts as one address.
pub fn network(address: IpAddr) -> IpAddr {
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
    fn an_allowance_comes_back_with_time() {
        let allowance = Allowance::new(3, 50.0);
        assert!((0..3).all(|_| allowance.take("alice")));
        assert!(!allowance.take("alice"));
        assert!(allowance.take("bob"), "everyone has their own");
        std::thread::sleep(Duration::from_millis(30));
        assert!(allowance.take("alice"));
        assert!(!allowance.take("alice"));
    }

    #[test]
    fn so_many_at_once() {
        let underway = Underway::default();
        let (one, _two) = (underway.start("alice", 2), underway.start("alice", 2).unwrap());
        assert!(underway.start("alice", 2).is_none());
        assert!(underway.start("bob", 2).is_some());
        drop(one);
        assert!(underway.start("alice", 2).is_some());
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
