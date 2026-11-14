//! The idle timer, as a plain state machine so its rules can be tested with a
//! fake clock. The app drives it from a background thread and forwards the
//! webview's throttled activity pings into it.
//!
//! The clock is [`Instant`], which is monotonic: a wall-clock jump cannot make
//! the vault lock early or never.

use std::time::{Duration, Instant};

/// The choices the vault panel offers, in minutes; 0 means never.
pub const AUTO_LOCK_CHOICES: &[u32] = &[5, 15, 30, 60, 0];
pub const AUTO_LOCK_DEFAULT: u32 = 15;

#[derive(Debug, Clone)]
pub struct IdleTracker {
    minutes: u32,
    last_activity: Instant,
    /// True only while the vault is unlocked: the timer stops at lock and
    /// restarts at unlock.
    armed: bool,
}

impl IdleTracker {
    pub fn new(minutes: u32, now: Instant) -> Self {
        Self {
            minutes,
            last_activity: now,
            armed: false,
        }
    }

    /// Change the limit. The count starts again, so a new choice never locks
    /// the moment it is made.
    pub fn set_minutes(&mut self, minutes: u32, now: Instant) {
        self.minutes = minutes;
        self.last_activity = now;
    }

    /// The person at the keyboard did something. Only the webview sends this;
    /// door requests and background jobs must never call it.
    pub fn ping(&mut self, now: Instant) {
        self.last_activity = now;
    }

    /// The vault opened: start counting from now.
    pub fn arm(&mut self, now: Instant) {
        self.armed = true;
        self.last_activity = now;
    }

    /// The vault locked: stop counting until the next unlock.
    pub fn disarm(&mut self) {
        self.armed = false;
    }

    #[cfg(test)]
    pub fn last_activity(&self) -> Instant {
        self.last_activity
    }

    /// Whether the idle limit has passed. Never true while locked or when the
    /// choice is 0.
    pub fn should_lock(&self, now: Instant) -> bool {
        if !self.armed || self.minutes == 0 {
            return false;
        }
        now.saturating_duration_since(self.last_activity)
            >= Duration::from_secs(u64::from(self.minutes) * 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_at_the_deadline_and_not_before() {
        let start = Instant::now();
        let mut idle = IdleTracker::new(15, start);
        idle.arm(start);
        assert!(!idle.should_lock(start + Duration::from_secs(14 * 60)));
        assert!(idle.should_lock(start + Duration::from_secs(15 * 60)));
        assert!(idle.should_lock(start + Duration::from_secs(16 * 60)));
    }

    #[test]
    fn a_ping_moves_the_deadline() {
        let start = Instant::now();
        let mut idle = IdleTracker::new(5, start);
        idle.arm(start);
        let ping = start + Duration::from_secs(4 * 60);
        idle.ping(ping);
        assert!(!idle.should_lock(start + Duration::from_secs(6 * 60)));
        assert!(idle.should_lock(ping + Duration::from_secs(5 * 60)));
    }

    #[test]
    fn never_disables_the_timer() {
        let start = Instant::now();
        let mut idle = IdleTracker::new(0, start);
        idle.arm(start);
        assert!(!idle.should_lock(start + Duration::from_secs(48 * 60 * 60)));
        // Switching from a limit to never also stops it.
        let mut idle = IdleTracker::new(5, start);
        idle.arm(start);
        idle.set_minutes(0, start);
        assert!(!idle.should_lock(start + Duration::from_secs(48 * 60 * 60)));
    }

    #[test]
    fn the_timer_stops_at_lock_and_restarts_at_unlock() {
        let start = Instant::now();
        let mut idle = IdleTracker::new(5, start);
        idle.arm(start);
        assert!(idle.should_lock(start + Duration::from_secs(10 * 60)));
        idle.disarm();
        assert!(!idle.should_lock(start + Duration::from_secs(24 * 60 * 60)));
        let unlocked = start + Duration::from_secs(25 * 60 * 60);
        idle.arm(unlocked);
        assert!(!idle.should_lock(unlocked + Duration::from_secs(4 * 60)));
        assert!(idle.should_lock(unlocked + Duration::from_secs(5 * 60)));
    }

    #[test]
    fn a_new_choice_restarts_the_count() {
        let start = Instant::now();
        let mut idle = IdleTracker::new(30, start);
        idle.arm(start);
        let now = start + Duration::from_secs(29 * 60);
        idle.set_minutes(5, now);
        assert!(!idle.should_lock(now + Duration::from_secs(1)));
        assert!(idle.should_lock(now + Duration::from_secs(5 * 60)));
    }

    #[test]
    fn the_choices_and_the_default_are_the_ones_the_panel_offers() {
        assert_eq!(AUTO_LOCK_CHOICES, &[5, 15, 30, 60, 0]);
        assert!(AUTO_LOCK_CHOICES.contains(&AUTO_LOCK_DEFAULT));
    }
}
