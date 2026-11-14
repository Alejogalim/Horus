//! Where automatic lock events come from.
//!
//! The trait keeps the operating system away from the rest of the app, so the
//! routing can be tested with a fake that emits the same three events. On
//! Linux the real source listens on the system bus for logind's
//! `PrepareForSleep` and the session's `Lock`/`LockedHint`, and on the session
//! bus for the two desktop screensavers. Hyprland and other Omarchy sessions
//! have no desktop screensaver, so the logind signals are what make it work
//! there.
//!
//! A missing bus is not an error the owner has to handle: the source simply
//! reports itself unavailable, and the vault panel says so.

#[cfg(any(target_os = "linux", test))]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
#[cfg(test)]
use std::sync::Mutex;

/// Why the vault is being locked. Every variant ends in the same teardown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockReason {
    Sleep,
    ScreenLock,
    Idle,
}

impl LockReason {
    pub fn as_str(self) -> &'static str {
        match self {
            LockReason::Sleep => "sleep",
            LockReason::ScreenLock => "screen lock",
            LockReason::Idle => "idle",
        }
    }
}

pub type LockCallback = Arc<dyn Fn(LockReason) + Send + Sync>;

/// A source of automatic lock events.
pub trait LockEventSource: Send + Sync {
    /// Start listening. The callback may be called from these threads and may
    /// block (a sleep event holds an inhibitor until it returns).
    fn start(&self, on_lock: LockCallback) -> Result<(), String>;
    /// Whether any listener is actually receiving events.
    fn available(&self) -> bool;
}

/// The source for this system. Linux listens on D-Bus; other systems report
/// "not supported yet" instead of pretending.
pub fn source() -> Arc<dyn LockEventSource> {
    #[cfg(target_os = "linux")]
    {
        Arc::new(LinuxLockSource::new())
    }
    #[cfg(not(target_os = "linux"))]
    {
        Arc::new(UnsupportedLockSource)
    }
}

/// Whether this system has a lock-event source at all.
pub const SUPPORTED: bool = cfg!(target_os = "linux");

/// A fake for tests: it records the callback and lets a test emit each event.
#[cfg(test)]
pub struct FakeLockSource {
    callback: Mutex<Option<LockCallback>>,
    available: AtomicBool,
    pub started: Mutex<u32>,
}

#[cfg(test)]
impl FakeLockSource {
    pub fn new() -> Self {
        Self {
            callback: Mutex::new(None),
            available: AtomicBool::new(true),
            started: Mutex::new(0),
        }
    }

    /// Emit an event exactly as the real source would.
    pub fn emit(&self, reason: LockReason) {
        let callback = self
            .callback
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(callback) = callback {
            callback(reason);
        }
    }
}

#[cfg(test)]
impl Default for FakeLockSource {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
impl LockEventSource for FakeLockSource {
    fn start(&self, on_lock: LockCallback) -> Result<(), String> {
        let mut callback = self
            .callback
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if callback.is_none() {
            *self
                .started
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) += 1;
        }
        *callback = Some(on_lock);
        Ok(())
    }

    fn available(&self) -> bool {
        self.available.load(Ordering::SeqCst)
    }
}

/// The non-Linux stub. It never crashes and never claims to listen.
#[cfg(not(target_os = "linux"))]
pub struct UnsupportedLockSource;

#[cfg(not(target_os = "linux"))]
impl LockEventSource for UnsupportedLockSource {
    fn start(&self, _on_lock: LockCallback) -> Result<(), String> {
        Ok(())
    }

    fn available(&self) -> bool {
        false
    }
}

/// The Linux source: logind on the system bus, desktop screensavers on the
/// session bus. Each listener gets its own thread, because zbus's blocking
/// iterators wait in place.
#[cfg(target_os = "linux")]
pub struct LinuxLockSource {
    available: Arc<AtomicBool>,
    started: Arc<AtomicBool>,
}

#[cfg(target_os = "linux")]
impl LinuxLockSource {
    pub fn new() -> Self {
        Self {
            available: Arc::new(AtomicBool::new(false)),
            started: Arc::new(AtomicBool::new(false)),
        }
    }
}

#[cfg(target_os = "linux")]
impl Default for LinuxLockSource {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(target_os = "linux")]
impl LockEventSource for LinuxLockSource {
    fn start(&self, on_lock: LockCallback) -> Result<(), String> {
        if self.started.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        let available = self.available.clone();
        std::thread::spawn(move || {
            let mut listening = false;
            if let Ok(connection) = zbus::blocking::Connection::system() {
                listening |= spawn_logind(connection.clone(), on_lock.clone(), available.clone());
                listening |= spawn_session_lock(connection, on_lock.clone(), available.clone());
            }
            if let Ok(connection) = zbus::blocking::Connection::session() {
                listening |= spawn_screensaver(
                    connection.clone(),
                    "org.freedesktop.ScreenSaver",
                    "/org/freedesktop/ScreenSaver",
                    on_lock.clone(),
                    available.clone(),
                );
                listening |= spawn_screensaver(
                    connection,
                    "org.gnome.ScreenSaver",
                    "/org/gnome/ScreenSaver",
                    on_lock,
                    available.clone(),
                );
            }
            if listening {
                available.store(true, Ordering::SeqCst);
            }
        });
        Ok(())
    }

    fn available(&self) -> bool {
        self.available.load(Ordering::SeqCst)
    }
}

#[cfg(target_os = "linux")]
fn spawn_logind(
    connection: zbus::blocking::Connection,
    on_lock: LockCallback,
    available: Arc<AtomicBool>,
) -> bool {
    let manager = match zbus::blocking::Proxy::new(
        &connection,
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    ) {
        Ok(proxy) => proxy,
        Err(_) => return false,
    };
    let signals = match manager.receive_signal("PrepareForSleep") {
        Ok(signals) => signals,
        Err(_) => return false,
    };
    available.store(true, Ordering::SeqCst);
    std::thread::spawn(move || {
        // Hold a delay inhibitor for the next suspend, so the lock can finish
        // before the machine sleeps.
        let mut inhibitor = acquire_inhibitor(&manager);
        for message in signals {
            let Ok((sleeping,)) = message.body().deserialize::<(bool,)>() else {
                continue;
            };
            if sleeping {
                // The callback blocks until the lock is done or two seconds
                // pass; releasing the inhibitor afterwards is what lets the
                // suspend continue.
                on_lock(LockReason::Sleep);
                drop(inhibitor.take());
            } else {
                inhibitor = acquire_inhibitor(&manager);
            }
        }
    });
    true
}

#[cfg(target_os = "linux")]
fn acquire_inhibitor(manager: &zbus::blocking::Proxy<'_>) -> Option<std::fs::File> {
    let fd: zbus::zvariant::OwnedFd = manager
        .call(
            "Inhibit",
            &("sleep", "Horus", "Lock the vault before sleep", "delay"),
        )
        .ok()?;
    Some(std::fs::File::from(std::os::fd::OwnedFd::from(fd)))
}

#[cfg(target_os = "linux")]
fn spawn_session_lock(
    connection: zbus::blocking::Connection,
    on_lock: LockCallback,
    available: Arc<AtomicBool>,
) -> bool {
    let manager = match zbus::blocking::Proxy::new(
        &connection,
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    ) {
        Ok(proxy) => proxy,
        Err(_) => return false,
    };
    let session_path: zbus::zvariant::OwnedObjectPath = match manager.call("GetSession", &("auto",))
    {
        Ok(path) => path,
        Err(_) => return false,
    };
    let session = match zbus::blocking::Proxy::new(
        &connection,
        "org.freedesktop.login1",
        session_path.to_string(),
        "org.freedesktop.login1.Session",
    ) {
        Ok(proxy) => proxy,
        Err(_) => return false,
    };
    let lock_signal = match session.receive_signal("Lock") {
        Ok(signals) => signals,
        Err(_) => return false,
    };
    let hint = session.receive_property_changed::<bool>("LockedHint");
    available.store(true, Ordering::SeqCst);

    let signal_callback = on_lock.clone();
    std::thread::spawn(move || {
        for _ in lock_signal {
            signal_callback(LockReason::ScreenLock);
        }
    });
    std::thread::spawn(move || {
        for change in hint {
            if change.get().unwrap_or(false) {
                on_lock(LockReason::ScreenLock);
            }
        }
    });
    true
}

#[cfg(target_os = "linux")]
fn spawn_screensaver(
    connection: zbus::blocking::Connection,
    bus_name: &'static str,
    path: &'static str,
    on_lock: LockCallback,
    available: Arc<AtomicBool>,
) -> bool {
    let proxy = match zbus::blocking::Proxy::new(&connection, bus_name, path, bus_name) {
        Ok(proxy) => proxy,
        Err(_) => return false,
    };
    let signals = match proxy.receive_signal("ActiveChanged") {
        Ok(signals) => signals,
        Err(_) => return false,
    };
    available.store(true, Ordering::SeqCst);
    std::thread::spawn(move || {
        for message in signals {
            let Ok((active,)) = message.body().deserialize::<(bool,)>() else {
                continue;
            };
            if active {
                on_lock(LockReason::ScreenLock);
            }
        }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn the_fake_emits_every_reason_and_nothing_else() {
        let source = FakeLockSource::new();
        let seen: Arc<Mutex<Vec<LockReason>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        source
            .start(Arc::new(move |reason| sink.lock().unwrap().push(reason)))
            .unwrap();
        source.emit(LockReason::Sleep);
        source.emit(LockReason::ScreenLock);
        source.emit(LockReason::Idle);
        assert_eq!(
            *seen.lock().unwrap(),
            [LockReason::Sleep, LockReason::ScreenLock, LockReason::Idle]
        );
        assert!(source.available());
        assert_eq!(*source.started.lock().unwrap(), 1);
    }

    #[test]
    fn a_source_is_started_only_once() {
        let source = FakeLockSource::new();
        source.start(Arc::new(|_| {})).unwrap();
        source.start(Arc::new(|_| {})).unwrap();
        assert_eq!(*source.started.lock().unwrap(), 1);
    }

    /// The real D-Bus path, when this machine has a session bus. A tiny
    /// connection owns the GNOME screensaver name and emits the same signal a
    /// desktop would, so the listener under test is the production one.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_real_session_screensaver_signal_reaches_the_callback() {
        let Ok(connection) = zbus::blocking::Connection::session() else {
            eprintln!("skipping: no session bus on this machine");
            return;
        };
        let name = "org.gnome.ScreenSaver";
        if connection.request_name(name).is_err() {
            eprintln!("skipping: {name} is already owned");
            return;
        }
        let fired = Arc::new(AtomicBool::new(false));
        let source = LinuxLockSource::new();
        let flag = fired.clone();
        source
            .start(Arc::new(move |reason| {
                if reason == LockReason::ScreenLock {
                    flag.store(true, Ordering::SeqCst);
                }
            }))
            .unwrap();

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !fired.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
            // Emit repeatedly: the listener's match may not be registered yet,
            // and a real screensaver emits on every state change anyway.
            let _ = connection.emit_signal(
                None::<&str>,
                "/org/gnome/ScreenSaver",
                name,
                "ActiveChanged",
                &(true,),
            );
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(
            fired.load(Ordering::SeqCst),
            "the real session screensaver signal must reach the callback"
        );
    }

    #[test]
    fn the_reason_has_a_readable_name() {
        assert_eq!(LockReason::Sleep.as_str(), "sleep");
        assert_eq!(LockReason::ScreenLock.as_str(), "screen lock");
        assert_eq!(LockReason::Idle.as_str(), "idle");
    }
}
