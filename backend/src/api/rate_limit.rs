// SPDX-License-Identifier: AGPL-3.0-or-later

//! Lightweight, zero-unsafe per-IP token-bucket rate limiter (Section 7 #3).

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Bounded-memory per-IP token bucket rate limiter.
#[derive(Clone)]
pub struct IpRateLimiter {
    capacity: f64,
    refill_per_sec: f64,
    buckets: Arc<Mutex<HashMap<IpAddr, Bucket>>>,
}

#[derive(Clone, Copy)]
struct Bucket {
    tokens: f64,
    last_refill: Instant,
}

impl IpRateLimiter {
    /// Construct a limiter allowing bursts up to `capacity` tokens, refilling at `refill_per_sec`.
    #[must_use]
    pub fn new(capacity: u32, refill_per_sec: f64) -> Self {
        Self {
            capacity: f64::from(capacity.max(1)),
            refill_per_sec: refill_per_sec.max(0.01),
            buckets: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Attempt to consume 1 token for `ip`.
    /// Returns `Ok(())` if allowed, or `Err(retry_after_secs)` when throttled.
    pub fn check(&self, ip: IpAddr) -> Result<(), u64> {
        let now = Instant::now();
        let mut guard = match self.buckets.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };

        // Periodic sweep to keep memory strictly bounded under high unique-IP traffic.
        if guard.len() > 10_000 {
            let stale_cutoff = Duration::from_secs(600);
            guard.retain(|_, b| now.duration_since(b.last_refill) < stale_cutoff);
        }

        let bucket = guard.entry(ip).or_insert(Bucket {
            tokens: self.capacity,
            last_refill: now,
        });

        let elapsed = now.duration_since(bucket.last_refill).as_secs_f64();
        bucket.tokens = (bucket.tokens + elapsed * self.refill_per_sec).min(self.capacity);
        bucket.last_refill = now;

        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            Ok(())
        } else {
            let missing = 1.0 - bucket.tokens;
            let retry_secs = (missing / self.refill_per_sec).ceil().max(1.0) as u64;
            Err(retry_secs)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn enforces_burst_and_returns_retry_after() {
        let limiter = IpRateLimiter::new(2, 0.5);
        let ip = IpAddr::V4(Ipv4Addr::LOCALHOST);
        assert!(limiter.check(ip).is_ok());
        assert!(limiter.check(ip).is_ok());
        let err = limiter.check(ip);
        assert!(matches!(err, Err(s) if s >= 1));

        // Independent IP still has its full bucket.
        let other = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2));
        assert!(limiter.check(other).is_ok());
    }
}
