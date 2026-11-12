//! Lock status of the app, as a plain type so its rules can be unit tested.
//!
//! Rules:
//! - At most one create/unlock is in flight (`begin` returns `Busy`).
//! - `lock` always wins: it bumps a generation counter, and a create/unlock
//!   that started before it is discarded when it finishes.

use std::sync::{Mutex, MutexGuard, PoisonError};

struct Inner<T> {
    workspace: Option<T>,
    generation: u64,
    unlocking: bool,
}

pub struct Session<T> {
    inner: Mutex<Inner<T>>,
}

/// Proof that the holder started the current create/unlock.
#[derive(Debug)]
pub struct Ticket(u64);

#[derive(Debug, PartialEq, Eq)]
pub enum Begin {
    AlreadyUnlocked,
    Started,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Busy;

impl<T> Session<T> {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner {
                workspace: None,
                generation: 0,
                unlocking: false,
            }),
        }
    }

    // A panic while holding the lock cannot leave `Inner` half-updated (every
    // mutation is a single assignment), so recovering from poison is safe.
    fn guard(&self) -> MutexGuard<'_, Inner<T>> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_unlocked(&self) -> bool {
        self.guard().workspace.is_some()
    }

    /// Start a create/unlock. Pair every `Started` with one `finish`.
    pub fn begin(&self) -> Result<(Begin, Option<Ticket>), Busy> {
        let mut inner = self.guard();
        if inner.workspace.is_some() {
            return Ok((Begin::AlreadyUnlocked, None));
        }
        if inner.unlocking {
            return Err(Busy);
        }
        inner.unlocking = true;
        Ok((Begin::Started, Some(Ticket(inner.generation))))
    }

    /// End a create/unlock. Stores `workspace` only if no `lock` happened since
    /// `begin`; returns whether it was stored. A discarded workspace is
    /// dropped after the mutex is released.
    pub fn finish(&self, ticket: Ticket, workspace: Option<T>) -> bool {
        let rejected = {
            let mut inner = self.guard();
            inner.unlocking = false;
            match workspace {
                Some(ws) if inner.generation == ticket.0 && inner.workspace.is_none() => {
                    inner.workspace = Some(ws);
                    None
                }
                other => other,
            }
        };
        let stored = rejected.is_none();
        drop(rejected);
        stored && self.is_unlocked()
    }

    /// Lock now, and cancel any create/unlock still in flight.
    pub fn lock(&self) {
        let old = {
            let mut inner = self.guard();
            inner.generation += 1;
            inner.workspace.take()
        };
        drop(old);
    }

    pub fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        self.guard().workspace.as_mut().map(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    struct DropFlag(Arc<AtomicBool>);
    impl Drop for DropFlag {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    #[test]
    fn lock_during_unlock_wins_and_discards_the_workspace() {
        let session = Session::new();
        let (_, ticket) = session.begin().unwrap();
        session.lock(); // issued while the unlock is still deriving keys
        let dropped = Arc::new(AtomicBool::new(false));
        let stored = session.finish(ticket.unwrap(), Some(DropFlag(dropped.clone())));
        assert!(!stored);
        assert!(!session.is_unlocked());
        assert!(dropped.load(Ordering::SeqCst), "workspace must be closed");
        // The session is usable again afterwards.
        let (begin, ticket) = session.begin().unwrap();
        assert_eq!(begin, Begin::Started);
        assert!(session.finish(ticket.unwrap(), Some(DropFlag(dropped))));
        assert!(session.is_unlocked());
    }

    #[test]
    fn concurrent_unlocks_are_serialised() {
        let session = Session::<u8>::new();
        let (_, first) = session.begin().unwrap();
        assert_eq!(session.begin().unwrap_err(), Busy);
        assert!(session.finish(first.unwrap(), Some(1)));
        assert_eq!(session.begin().unwrap().0, Begin::AlreadyUnlocked);
    }

    #[test]
    fn a_failed_unlock_releases_the_slot() {
        let session = Session::<u8>::new();
        let (_, ticket) = session.begin().unwrap();
        assert!(!session.finish(ticket.unwrap(), None));
        assert_eq!(session.begin().unwrap().0, Begin::Started);
    }

    #[test]
    fn lock_drops_the_workspace_and_blocks_access() {
        let session = Session::new();
        let (_, ticket) = session.begin().unwrap();
        session.finish(ticket.unwrap(), Some(5u8));
        assert_eq!(session.with(|n| *n), Some(5));
        session.lock();
        assert_eq!(session.with(|n| *n), None);
    }
}
