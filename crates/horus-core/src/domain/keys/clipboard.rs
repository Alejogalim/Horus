//! Copying a secret to the system clipboard and taking it back.
//!
//! The desktop layer supplies a [`Clipboard`]; the rules below are pure and
//! tested with a fake, because a test has no display.

use super::secret::Secret;
use crate::{Error, Result};

/// How long a copied secret stays on the clipboard.
pub const CLIPBOARD_CLEAR_MS: i64 = 30_000;

/// A clipboard failure. Deliberately opaque: a library's error string is never
/// shown to the owner, and must never contain clipboard text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClipboardError;

/// The system clipboard, as the guard needs it.
pub trait Clipboard {
    /// The clipboard's plain text, or `None` when it holds nothing readable.
    fn read_text(&self) -> std::result::Result<Option<String>, ClipboardError>;
    fn write_text(&self, text: &str) -> std::result::Result<(), ClipboardError>;
    fn clear(&self) -> std::result::Result<(), ClipboardError>;
}

struct HeldCopy {
    secret: Secret,
    expires_at: i64,
}

/// What this session put on the clipboard, if it is still the current copy.
///
/// Only one secret is tracked at a time: copying another key replaces it, and
/// the older copy is forgotten (the newer deadline wins).
#[derive(Default)]
pub struct ClipboardGuard {
    held: Option<HeldCopy>,
}

impl ClipboardGuard {
    pub fn new() -> Self {
        Self::default()
    }

    /// Put `secret` on the clipboard and remember it until the deadline.
    pub fn copy(&mut self, clipboard: &dyn Clipboard, secret: Secret, now: i64) -> Result<()> {
        clipboard
            .write_text(secret.expose())
            .map_err(|_| Error::ClipboardUnavailable)?;
        self.held = Some(HeldCopy {
            secret,
            expires_at: now.saturating_add(CLIPBOARD_CLEAR_MS),
        });
        Ok(())
    }

    /// Clear the clipboard once the deadline has passed, but only when it still
    /// holds this session's secret. Forgets the copy either way, so a later
    /// lock never wipes someone else's text.
    pub fn clear_if_due(&mut self, clipboard: &dyn Clipboard, now: i64) -> bool {
        match &self.held {
            Some(held) if now >= held.expires_at => self.clear_held(clipboard),
            _ => false,
        }
    }

    /// Clear the clipboard now, e.g. because the vault is locking.
    pub fn clear_at_lock(&mut self, clipboard: &dyn Clipboard) -> bool {
        self.clear_held(clipboard)
    }

    fn clear_held(&mut self, clipboard: &dyn Clipboard) -> bool {
        let Some(held) = self.held.take() else {
            return false;
        };
        let ours = clipboard
            .read_text()
            .ok()
            .flatten()
            .is_some_and(|text| text == held.secret.expose());
        ours && clipboard.clear().is_ok()
    }

    /// Whether a copied secret is still being tracked.
    pub fn is_holding(&self) -> bool {
        self.held.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Default)]
    struct Fake {
        text: RefCell<Option<String>>,
        writes: RefCell<u32>,
        clears: RefCell<u32>,
        available: bool,
    }

    impl Fake {
        fn working() -> Self {
            Self {
                available: true,
                ..Self::default()
            }
        }
    }

    impl Clipboard for Fake {
        fn read_text(&self) -> std::result::Result<Option<String>, ClipboardError> {
            if !self.available {
                return Err(ClipboardError);
            }
            Ok(self.text.borrow().clone())
        }

        fn write_text(&self, text: &str) -> std::result::Result<(), ClipboardError> {
            if !self.available {
                return Err(ClipboardError);
            }
            *self.writes.borrow_mut() += 1;
            *self.text.borrow_mut() = Some(text.to_owned());
            Ok(())
        }

        fn clear(&self) -> std::result::Result<(), ClipboardError> {
            if !self.available {
                return Err(ClipboardError);
            }
            *self.clears.borrow_mut() += 1;
            *self.text.borrow_mut() = None;
            Ok(())
        }
    }

    #[test]
    fn a_copied_secret_is_cleared_after_thirty_seconds() {
        let clipboard = Fake::working();
        let mut guard = ClipboardGuard::new();
        guard
            .copy(&clipboard, Secret::new("hunter2"), 1_000)
            .unwrap();
        assert_eq!(clipboard.text.borrow().as_deref(), Some("hunter2"));

        // Not yet.
        assert!(!guard.clear_if_due(&clipboard, 1_000 + CLIPBOARD_CLEAR_MS - 1));
        assert_eq!(clipboard.text.borrow().as_deref(), Some("hunter2"));

        // The deadline clears it exactly once.
        assert!(guard.clear_if_due(&clipboard, 1_000 + CLIPBOARD_CLEAR_MS));
        assert_eq!(*clipboard.text.borrow(), None);
        assert!(!guard.is_holding());
        assert!(!guard.clear_if_due(&clipboard, 99_999));
    }

    #[test]
    fn a_clipboard_holding_something_else_is_left_alone() {
        let clipboard = Fake::working();
        let mut guard = ClipboardGuard::new();
        guard
            .copy(&clipboard, Secret::new("hunter2"), 1_000)
            .unwrap();
        // Someone copied a sentence in between.
        *clipboard.text.borrow_mut() = Some("a sentence from a note".to_owned());

        let due = 1_000 + CLIPBOARD_CLEAR_MS;
        assert!(!guard.clear_if_due(&clipboard, due));
        assert_eq!(
            clipboard.text.borrow().as_deref(),
            Some("a sentence from a note"),
            "the newer clipboard content wins"
        );
        // The secret is forgotten, so locking later does not wipe it either.
        assert!(!guard.is_holding());
        assert!(!guard.clear_at_lock(&clipboard));
        assert_eq!(*clipboard.clears.borrow(), 0);
    }

    #[test]
    fn locking_clears_the_copy_before_the_deadline() {
        let clipboard = Fake::working();
        let mut guard = ClipboardGuard::new();
        guard
            .copy(&clipboard, Secret::new("hunter2"), 1_000)
            .unwrap();
        assert!(guard.clear_at_lock(&clipboard));
        assert_eq!(*clipboard.text.borrow(), None);

        // A second clear is a no-op, not an error.
        assert!(!guard.clear_at_lock(&clipboard));
    }

    #[test]
    fn an_unavailable_clipboard_is_a_clear_error_and_keeps_nothing() {
        let clipboard = Fake::default();
        let mut guard = ClipboardGuard::new();
        let error = guard
            .copy(&clipboard, Secret::new("hunter2"), 1_000)
            .unwrap_err();
        assert!(matches!(error, Error::ClipboardUnavailable));
        assert!(!guard.is_holding());
        assert_eq!(error.to_string(), "the clipboard is not available");
    }
}
