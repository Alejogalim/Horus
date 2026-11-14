//! A per-token token bucket for the HTTP API.
//!
//! The bucket refills continuously, so a burst is allowed up to the bucket's
//! size and a steady rate afterwards. Refusal says how many seconds to wait,
//! which the transport puts in `Retry-After`.
//!
//! It is keyed by an opaque string (the token's hash, never the token itself),
//! so the map never holds a secret.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Requests a bucket holds, i.e. the largest burst allowed.
pub const BURST: f64 = 30.0;
/// Requests added per second.
pub const PER_SECOND: f64 = 2.0;
/// A bucket untouched for this long is forgotten, so the map cannot grow
/// without bound across a long run.
const IDLE_FORGET: Duration = Duration::from_secs(30 * 60);

struct Bucket {
    tokens: f64,
    last: Instant,
}

/// Token buckets, one per key.
pub struct RateLimiter {
    burst: f64,
    per_second: f64,
    buckets: HashMap<String, Bucket>,
}

/// The outcome of one charge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Charge {
    Allowed,
    /// Wait this many seconds before trying again.
    Limited {
        retry_after: u64,
    },
}

impl RateLimiter {
    pub fn new() -> Self {
        Self::with_rates(BURST, PER_SECOND)
    }

    pub fn with_rates(burst: f64, per_second: f64) -> Self {
        Self {
            burst,
            per_second,
            buckets: HashMap::new(),
        }
    }

    /// Count one request against `key` at `now`.
    pub fn charge(&mut self, key: &str, now: Instant) -> Charge {
        // Forget keys nobody has used for a long time.
        self.buckets
            .retain(|_, bucket| now.saturating_duration_since(bucket.last) < IDLE_FORGET);

        let bucket = self.buckets.entry(key.to_owned()).or_insert(Bucket {
            tokens: self.burst,
            last: now,
        });
        let elapsed = now.saturating_duration_since(bucket.last).as_secs_f64();
        bucket.tokens = (bucket.tokens + elapsed * self.per_second).min(self.burst);
        bucket.last = now;

        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            Charge::Allowed
        } else {
            let missing = 1.0 - bucket.tokens;
            // Round up, so "wait 1 second" never comes back too early.
            let retry_after = (missing / self.per_second).ceil().max(1.0) as u64;
            Charge::Limited { retry_after }
        }
    }

    #[cfg(test)]
    fn buckets(&self) -> usize {
        self.buckets.len()
    }
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_is_allowed_then_the_bucket_empties() {
        let mut limiter = RateLimiter::with_rates(3.0, 1.0);
        let now = Instant::now();
        for _ in 0..3 {
            assert_eq!(limiter.charge("a", now), Charge::Allowed);
        }
        assert_eq!(limiter.charge("a", now), Charge::Limited { retry_after: 1 });
    }

    #[test]
    fn tokens_refill_over_time() {
        let mut limiter = RateLimiter::with_rates(2.0, 1.0);
        let start = Instant::now();
        assert_eq!(limiter.charge("a", start), Charge::Allowed);
        assert_eq!(limiter.charge("a", start), Charge::Allowed);
        assert!(matches!(limiter.charge("a", start), Charge::Limited { .. }));
        let later = start + Duration::from_secs(1);
        assert_eq!(limiter.charge("a", later), Charge::Allowed);
    }

    #[test]
    fn keys_are_independent() {
        let mut limiter = RateLimiter::with_rates(1.0, 1.0);
        let now = Instant::now();
        assert_eq!(limiter.charge("a", now), Charge::Allowed);
        assert!(matches!(limiter.charge("a", now), Charge::Limited { .. }));
        assert_eq!(limiter.charge("b", now), Charge::Allowed);
    }

    #[test]
    fn the_retry_after_never_asks_for_less_than_a_second() {
        let mut limiter = RateLimiter::with_rates(1.0, 100.0);
        let now = Instant::now();
        assert_eq!(limiter.charge("a", now), Charge::Allowed);
        assert_eq!(limiter.charge("a", now), Charge::Limited { retry_after: 1 });
    }

    #[test]
    fn idle_keys_are_forgotten() {
        let mut limiter = RateLimiter::with_rates(1.0, 1.0);
        let start = Instant::now();
        for key in ["a", "b", "c"] {
            limiter.charge(key, start);
        }
        assert_eq!(limiter.buckets(), 3);
        limiter.charge("a", start + IDLE_FORGET + Duration::from_secs(1));
        assert_eq!(limiter.buckets(), 1, "only the key just used remains");
    }
}
