# 0007: A vault that locks itself, and backups that arrive

Date: 14 November 2026. Status: accepted. Decided while building "Vault,
hardened" (V.1–V.4).

## Context

The vault already locked on a timer kept in the webview and kept daily backups
next to itself. Both were weaker than they looked. The timer lived in the
untrusted side of the app and forgot everything on a reload; nothing locked on
suspend or screen lock; a backup on the same disk does not survive the disk; a
backup nobody opened could be corrupt; and a new passphrase had no feedback at
all. This record fixes the shape of the four slices.

## Decisions

1. **One lock path.** Every automatic lock — idle, system sleep, screen lock —
   runs the same teardown as the owner's Lock button: clear the CSV preview
   cache, clear the clipboard, sync and delete every document editing session,
   close the session (dropping the keys), resync the door transports so every
   non-Projects tool answers `locked`, and forget cached folder walks. That
   teardown lives in one function; the command and every trigger call it. After
   an automatic lock the window is sent back to the unlock screen, so a person
   returning to a locked screen finds the passphrase gate, not the last
   decrypted page.

   Before an automatic trigger tears down, it asks the page to save: Rust emits
   `horus-lock-pending`, the webview runs `saveAll` and answers
   `lock_save_done`, and only then does Rust run the teardown. The wait is
   capped at 1.5 seconds, inside the two-second sleep inhibitor, and the lock
   goes ahead if the answer never comes. The owner's Lock button keeps its old
   behaviour: it saves first and does not lock if the save fails. Remaining
   limitation: a frozen or unresponsive webview cannot save, and a failed save
   does not stop an automatic lock, because the security lock wins over the
   editor's last debounce window. Those characters can still be lost.

2. **Lock on sleep and screen lock (Linux first).** The app listens on the
   session bus with a pinned `zbus` in a background thread, with no second
   async runtime in the Tauri app. The triggers are
   `org.freedesktop.login1.Manager.PrepareForSleep(true)`, the session `Lock`
   signal and `LockedHint` property, and `ActiveChanged(true)` on both
   `org.freedesktop.ScreenSaver` and `org.gnome.ScreenSaver`. A `sleep` delay
   inhibitor is held for at most two seconds so the lock finishes before
   suspend. Hyprland and other Omarchy sessions have no desktop screensaver, so
   the logind signals must stand on their own. The event source sits behind a
   trait with a fake; when D-Bus is unavailable the app degrades silently and
   the vault panel says "System lock events are not available on this
   computer". Windows and macOS compile a stub that says "not supported yet".
   The setting "Lock when the computer sleeps or the screen locks" is on by
   default.

   A lock leaves no authenticated non-Projects capability alive. The test after
   the sleep event calls the real HTTP and MCP-socket transports with a valid
   token: a Life tool answers `locked`, a Projects tool still answers (decision
   0004).

3. **Idle lock moves into Rust.** The timer uses a monotonic clock in the Tauri
   backend, so a webview reload does not reset it. The webview only sends a
   throttled `activity_ping` (pointer, key, focus; at most one every few
   seconds). Requests from paired apps on the door, and background jobs, never
   count as activity: only the person at the keyboard can defer the timer.
   The existing choice (`horus.autoLockMinutes`: 5, 15, 30, 60 minutes or
   never; 15 by default) is kept, but stored in the vault's `settings` table so
   the backend reads it directly. The timer stops at lock and restarts at
   unlock.

4. **Backups have a second destination, a retention rule and one
   verification.** A folder chosen with a native dialog (the webview never
   sends a path) is stored in the vault settings. After each successful backup
   the new backup is copied there into `Horus Backups/`, through a temporary
   name and a rename, never overwriting an existing backup, with directories
   0700 and files 0600. If that folder is missing or read-only the local backup
   still succeeds and the panel shows "Second folder not reachable" with the
   reason; the copy is retried at the next backup. Retention, applied to both
   locations: keep every backup from the last 7 days, then the newest backup of
   each ISO week for the following 4 weeks, and delete the rest. The newest
   backup is never deleted, a backup whose verification failed is never deleted
   automatically, and only directories that look like Horus backups (a numeric
   name holding `vault.db` and `header.json`) are ever considered.

   Every backup is verified once, while unlocked: open its vault database with
   the vault key read-only and run `PRAGMA integrity_check`, run `quick_check`
   on its `projects.db`, and decrypt every blob of the document store chunk by
   chunk (the authentication tags are the check). The document check runs in
   resumable batches so a large store does not hold the vault lock for long.
   The result is written beside the backups as `backups/<name>.verified.json`
   and shown in the vault panel. Restore lists both locations; restoring from
   the second folder first copies that backup into the data folder.

5. **Passphrase strength is advice, never a rule.** The create, recovery and
   change-passphrase forms show a calm four-level meter and a one-line hint,
   driven by a Rust command that uses the pinned `zxcvbn` crate. The passphrase
   is wrapped in `Zeroizing` and is never logged, stored or echoed back. The
   existing minimum length remains the only hard rule; a weak passphrase can
   still be used with an explicit "Use it anyway".

6. **Nothing else changes.** Keys, Documents and the door keep their behaviour
   except where a lock (decision 1) or the sleep event (decision 2) requires
   the door to drop non-Projects capabilities.
