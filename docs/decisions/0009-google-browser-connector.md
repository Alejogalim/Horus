# 0003 - Google Classroom and Gmail use a manually signed-in browser profile

Date: 2026-11-15. Status: accepted for the first Google connector slice.
Supersedes the "short-lived Google access token" line in ARCHITECTURE section 9
for this connector.

## Decision

1. **No Google OAuth, API keys, service accounts, or Gmail/Classroom REST
   APIs.** The connector reads the web UI through Camoufox.
2. **One Google connector process** serves both Gmail and Classroom. The
   Connector screen may present them as two groups, but they share one browser
   profile so two Google sessions cannot race on one profile.
3. **Sign-in is manual and headed.** `sign_in.py` or the `sign_in_*` MCP tools
   open a visible Camoufox window on the Gmail inbox. The person signs in,
   including 2FA and any challenge. The Done button closes the window and the
   connector validates the same profile headlessly before saving a marker.
4. **The profile is persistent** under the session folder (`HORUS_GOOGLE_SESSION_DIR`; Horus sets it to `<data>/connectors/google/session`), in `profile/`
   (`HORUS_GOOGLE_SESSION_DIR` overrides the folder) and is git-ignored. It is
   a bearer token. It is not copied into the vault, logs, backups, or UI
   state. One-click setup (decision 0010) builds the venv under the data
   folder and downloads Camoufox into its own global cache; neither contains
   this profile.
5. **The fingerprint is pinned.** A Camoufox preset is generated once and kept
   in `fingerprint.json` inside the session folder; every headed and headless launch reuses it,
   together with the host OS and `Europe/Stockholm`. Randomly rotating the
   identity would increase Google lockout risk.
6. **Read-only first slice.** Gmail inbox threads, Classroom courses, and
   outstanding deadlines. No send, delete, archive, mark read, turn in, or
   comment. No Google-side writes.
7. **Packaging.** One-click setup (decision 0010) creates the venv under
   `<data>/connectors/google/.venv` from the system Python and fetches
   Camoufox, and the connector sources ship in the release bundle. Python
   itself is not bundled. The Google profile sits under the data folder
   (`<data>/connectors/google/session`) like the Vklass session; decision 0010
   records the move from the connector folder, which was a known
   gap.

## Why not the alternatives

- **System Chrome or the Tauri webview tab**: Google cookies live in a
  different engine/profile. They cannot be transferred to Camoufox, and
  embedded webviews are commonly rejected by Google sign-in.
- **`storage_state` JSON instead of a profile**: less complete for Google
  (localStorage, IndexedDB, service workers, prefs) and easier to leave behind
  as a stray file.
- **OAuth / Google APIs**: forbidden by the product decision for this slice.
- **Scripted username/password entry**: brittle and hostile to Google's
  challenges. Manual sign-in keeps the person in control.
- **Internal Google RPC endpoints**: brittle and more likely to trigger account
  risk than stable DOM reads.

## Risks and controls

| Risk | Control |
|---|---|
| Google ToS / automation detection | Dedicated test account; manual sign-in; stable profile and fingerprint; no aggressive polling; stop on challenge |
| Account lockout or consent interstitial | `check_auth` reports the redirect; the person signs in again manually |
| Profile theft | `.session/` is git-ignored, 0700 where possible, never logged or copied |
| Gmail/Classroom DOM changes | Mappings are isolated in `mapping.py`; fixtures and live recon cover the selectors |
| Headless session rejected | `sign_in_finish` and `check_auth` test headless immediately; if Google blocks it, stop and ask the person to sign in again |
| Two processes sharing one profile | One `google` connector process; headed and headless contexts are serialized |
| Rate/abuse | The Connector tab calls tools manually; the Gmail inbox loop polls the warm tab every ~120s with ±20% jitter and navigates only every ~10 min. No Google API/RPC endpoints are polled |

## Consequences

- The connector needs Python, Camoufox, and its browser cache. It is not
  embedded in the Rust binary.
- The first sign-in is interactive. There is no unattended first-run setup.
- The Connector screen can call every Google tool, but Google results may
  contain personal data. The UI must not persist or log them; only the raw
  in-memory response is shown.
- Classroom deadlines come from the To-do view. Completed past work is absent,
  so `list_events.covered.from` starts at today, not at the requested past
  date.
- `HORUS_GOOGLE_*` environment variables override the connector paths for
  development, mirroring Vklass.

## Not verified

- Long-lived headless reuse across many days of Google policy changes.
- Attachment markers in Gmail: the test inbox contained no attachment rows.
- Multiple Google accounts in one profile; `account_index` is detected when
  possible and can be set manually.
- Passkey/WebAuthn support in Camoufox on every platform.

## Gmail polling and notifications (follow-up slice)

Date: 2026-11-15. Status: accepted.

1. **Horus owns the cadence.** The connector keeps one warm Gmail tab and
   answers `list_messages`; it does not run its own timer and does not push.
   Horus polls `gmail` every ~120s (`HORUS_GMAIL_POLL_SECS`, clamped 60-600)
   with ±20% jitter, and the connector performs a full inbox navigation only
   when its refresh TTL expires (`HORUS_GOOGLE_GMAIL_REFRESH_SECS`, default
   600, clamped 120-3600) or when a manual sync asks for `refresh: true`.
2. **No MCP watcher in this slice.** A warm tab plus host reads gives most of
   the latency benefit without a second scheduler or a server-notification
   channel. A connector-side watcher remains a later option.
3. **New mail is computed by Horus.** A notification is a new unread thread,
   or an existing thread whose `sent_ms` increased and is still unread. The
   first successful Gmail sync is a silent baseline. `sent_ms`, not the row
   count, decides duplicates.
4. **Delivery is in-app only.** The Inbox badge sums unread notifications and
   messages across `vklass` and `gmail`. New Gmail mail shows a bottom-right
   in-app popup with a count only; it opens the Inbox and hides after ~8s.
   OS notifications while the window is minimized are out of scope.
5. **Classroom stays a Connector-tab tool.** The `classroom` source is
   registered to the same Google process but is not scheduled and creates no
   Organizer events in this slice.
6. **Passive DOM updates are unproven.** The first live probe (send one test
   mail, then read the warm tab at 30/60/120s) still has to be recorded. If
   passive reads are stale, the fallback is to navigate on each host read, or
   to add the MCP watcher as a separate slice.

## Related

- `connectors/google/README.md`
- `docs/decisions/0008-vklass-connector.md`
- `plan-next.md`
