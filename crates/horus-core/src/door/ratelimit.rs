//! A token-bucket rate limiter shared by the door's two transports.
//!
//! The bucket refills continuously, so a burst is allowed up to the bucket's
//! size and a steady rate afterwards. Refusal says how many seconds to wait,
//! which the transports put in `Retry-After`.
//!
//! Two properties keep a flood from costing anything unbounded:
//!
//! - **Bounded memory.** At most [`MAX_BUCKETS`] buckets exist. A new key when
//!   the map is full evicts the least recently used one, so ten thousand
//!   different tokens cannot create ten thousand buckets.
//! - **One shared bucket for failed authentication.** Every request that does
//!   not authenticate charges [`UNAUTHENTICATED_KEY`] rather than a bucket of
//!   its own, so guessing tokens is limited as a whole.
//!
//! Keys are opaque strings (a token's hash, never the token itself), so the map
//! never holds a secret.

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Requests a bucket holds, i.e. the largest burst allowed.
pub const BURST: f64 = 30.0;
/// Requests added per second.
pub const PER_SECOND: f64 = 2.0;
/// The most buckets that can exist at once.
pub const MAX_BUCKETS: usize = 512;
/// The one bucket every request that fails authentication charges.
pub const UNAUTHENTICATED_KEY: &str = "unauthenticated";
/// A bucket untouched for this long is forgotten, so idle apps do not keep the
/// map full.
const IDLE_FORGET: Duration = Duration::from_secs(30 * 60);

struct Bucket {
    tokens: f64,
    last: Instant,
}

/// Token buckets, one per key, up to a fixed number.
pub struct RateLimiter {
    burst: f64,
    per_second: f64,
    max_buckets: usize,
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
        Self::with_limits(burst, per_second, MAX_BUCKETS)
    }

    /// A limiter with an explicit bucket cap, for tests.
    pub fn with_limits(burst: f64, per_second: f64, max_buckets: usize) -> Self {
        Self {
            burst,
            per_second,
            // A cap of zero would make every request limited; keep at least one.
            max_buckets: max_buckets.max(1),
            buckets: HashMap::new(),
        }
    }

    /// Count one request against `key` at `now`.
    pub fn charge(&mut self, key: &str, now: Instant) -> Charge {
        self.forget_idle(now);

        if !self.buckets.contains_key(key) && self.buckets.len() >= self.max_buckets {
            self.evict_oldest();
        }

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

    /// Count one request that failed authentication. Every such request shares
    /// one bucket, so a flood of guessed tokens is limited together.
    pub fn charge_unauthenticated(&mut self, now: Instant) -> Charge {
        self.charge(UNAUTHENTICATED_KEY, now)
    }

    fn forget_idle(&mut self, now: Instant) {
        let idle = self.buckets.len();
        if idle == 0 {
            return;
        }
        self.buckets
            .retain(|_, bucket| now.saturating_duration_since(bucket.last) < IDLE_FORGET);
    }

    /// Drop the least recently used bucket, so a new key still fits.
    fn evict_oldest(&mut self) {
        let oldest = self
            .buckets
            .iter()
            .min_by_key(|(_, bucket)| bucket.last)
            .map(|(key, _)| key.clone());
        if let Some(oldest) = oldest {
            self.buckets.remove(&oldest);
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

    #[test]
    fn many_distinct_keys_do_not_grow_the_map_without_bound() {
        let mut limiter = RateLimiter::with_limits(30.0, 2.0, 64);
        let now = Instant::now();
        for n in 0..10_000 {
            limiter.charge(&format!("guessed-token-{n}"), now);
        }
        assert!(
            limiter.buckets() <= 64,
            "bounded at the cap, not one bucket per guess: {}",
            limiter.buckets()
        );
    }

    #[test]
    fn unauthenticated_guesses_share_one_bucket_and_are_limited() {
        let mut limiter = RateLimiter::with_rates(2.0, 1.0);
        let now = Instant::now();
        assert_eq!(limiter.charge_unauthenticated(now), Charge::Allowed);
        assert_eq!(limiter.charge_unauthenticated(now), Charge::Allowed);
        assert!(matches!(
            limiter.charge_unauthenticated(now),
            Charge::Limited { .. }
        ));
        assert_eq!(limiter.buckets(), 1, "all guesses share one bucket");

        // Ten thousand guesses at the same instant are mostly refused, and the
        // map does not grow with them.
        let mut limiter = RateLimiter::with_rates(30.0, 2.0);
        let refused = (0..10_000)
            .filter(|_| matches!(limiter.charge_unauthenticated(now), Charge::Limited { .. }))
            .count();
        assert!(
            refused > 9_000,
            "guesses must be limited together: {refused}"
        );
        assert_eq!(limiter.buckets(), 1);
    }
}
