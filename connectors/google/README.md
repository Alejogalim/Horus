# Google connector

An MCP service that reads **Gmail** and **Google Classroom** through a real,
signed-in Camoufox browser profile. It does not use OAuth, Google API keys, or
the Gmail/Classroom REST APIs.

Read-only: it lists Gmail inbox threads, Classroom courses, and Classroom
deadlines. It never sends, deletes, archives, marks read, turns in, or comments.

## Setup (dev)

Python 3.12 and a C toolchain. From this folder:

```powershell
python -m venv .venv
.\.venv\Scripts\python.exe -m pip install -r requirements.txt
.\.venv\Scripts\python.exe -m camoufox fetch
```

Horus looks for `.venv\Scripts\python.exe` (Windows) or `.venv/bin/python`
(macOS/Linux). Override with `HORUS_GOOGLE_CONNECTOR_PYTHON` and
`HORUS_GOOGLE_CONNECTOR_ENTRY`; see the root `.env.example`.

## Sign in (once per profile)

```powershell
.\.venv\Scripts\python.exe sign_in.py --capture
```

A headed Camoufox window opens on the Gmail inbox. Sign in manually, including
2FA. The script watches for Gmail and Classroom, saves sanitized recon pages to
`%TEMP%\opencode\google-recon` when `--capture` is set, closes the window, and
validates the same profile **headlessly** before writing the session marker.

In the app the same flow is driven by `sign_in_start` / `sign_in_status` /
`sign_in_finish` / `sign_in_cancel`; the Done button calls `sign_in_finish`.
The Connector tab exposes **Vklass**, **Google Classroom**, and **Google Gmail**
groups; the Google groups share this one profile and the session panel.

Never copy the profile or sign-in state into the repo, logs, backups, or UI
state. Without `HORUS_GOOGLE_SESSION_DIR` the session falls back to `connectors/google/.session/` (git-ignored); Horus always sets the variable, pointing at its data folder.

## Tools

`describe`, `configure`, `check_auth`, `list_events`, `list_messages`,
`list_courses`, `status`, `sign_in_start`, `sign_in_status`, `sign_in_finish`,
`sign_in_cancel`, `clear_session`, `clear_credentials`.

`describe` answers `notifications: false`, `messages: true`, `courses: true`,
`persistent: true`, and one optional non-secret field, `account_index` (default
`0`). The sign-in flow updates it from the final `/mail/u/<n>/` URL.

### Gmail

- One warm inbox tab is kept on the headless browser context. A normal read
  returns the current DOM without navigating, so Horus can poll every ~120s
  while the tab receives Gmail's own updates.
- A full refresh (navigate back to the inbox) happens when the tab is missing,
  closed, belongs to an old context, or the refresh TTL expired. The TTL is
  `HORUS_GOOGLE_GMAIL_REFRESH_SECS`, default `600`, clamped to 120-3600.
- `list_messages` accepts an optional `refresh: true` to force that navigation.
  It is not part of the contract; Horus sends it for a manual "Sync now".
- One inbox page, up to 50 threads. No pagination yet.
- `external_id` and `thread_id`: Gmail's legacy thread id
  (`data-legacy-thread-id`), stable across syncs.
- `sender`: display name, falling back to the email address.
- `subject`: the row subject.
- `body`: the inbox snippet, never the full HTML.
- `sent_at`: the row's absolute date header, converted to `Europe/Stockholm`
  with an offset.
- `url`: `https://mail.google.com/mail/u/<n>/#inbox/<thread-id>`.
- `unread`: row class `zE`.
- `has_attachments`: best-effort; the attachment marker is absent when the
  inbox page shows none.

#### Passive inbox updates

The warm-tab strategy assumes Gmail refreshes its own DOM while the tab stays
open. That latency has not been measured with a live test mail yet, so the
120s poll / 600s full refresh defaults are conservative. If a probe shows the
tab stays stale, either lower `HORUS_GOOGLE_GMAIL_REFRESH_SECS` to `120` or
have Horus send `refresh: true` on each poll.

### Classroom courses

- Course cards expose base64-like ids in `/u/<n>/c/<id>`; `external_id` is that
  id, `name` comes from the card's `aria-label`.
- `url`: `https://classroom.google.com/u/<n>/c/<id>`.

### Classroom deadlines

- Uses the **To-do** view `/u/<n>/a/not-turned-in/all`, which lists outstanding
  assignments and their due dates.
- Each assignment becomes an `Event` with `kind: "deadline"`.
- `external_id` is `<course-id>:<assignment-id>`.
- `title` is `Course: Assignment`; `description` is the course name.
- Timed dues become RFC 3339 with the `Europe/Stockholm` offset. Date-only dues
  set `all_day: true`.
- `covered.from` is `max(requested.from, today)`: the To-do view does not show
  completed past work, so it is not a complete historical calendar. The
  Connector tab only displays this; no vault tombstoning uses it yet.

## Local state

| Path | Contents |
|---|---|
| `<session>/profile/` | Camoufox persistent profile; a bearer token |
| `<session>/fingerprint.json` | pinned Camoufox preset so the identity does not rotate |
| `<session>/settings.json` | `account_index` |
| `<session>/signed_in.json` | marker written after a headless validation |
| `<session>/signin.json` | last sign-in state (no cookies, no page text) |

`clear_session` closes the browser, deletes the profile and marker, and keeps
the fingerprint so a later sign-in keeps the same identity.

## Fixtures and checks

`GOOGLE_FIXTURES=1` or `settings.fixtures = "1"` answers every read from
`fixtures/`; no browser starts. `google\.check.json` is local only
(git-ignored):

```json
{ "settings": { "fixtures": "1", "account_index": "0" }, "secrets": {} }
```

```powershell
# From connectors/ so the check harness runs with that folder as its cwd.
cd ..
npx -y pnpm@12.18.0 check -- --config google\check.json `
  --cmd "google\.venv\Scripts\python.exe" -u "google\run.py"

& "google\.venv\Scripts\python.exe" -m unittest discover -s google\tests -v
```

A live check needs the dedicated Google account and must not print page content.

## Environment

| Variable | Default | Meaning |
|---|---|---|
| `GOOGLE_FIXTURES` | unset | `1`: answer from fixtures, no browser |
| `GOOGLE_LOG_LEVEL` | `INFO` | stderr verbosity |
| `HORUS_GOOGLE_GMAIL_REFRESH_SECS` | `600` | full Gmail refresh TTL (120-3600) |
| `HORUS_GOOGLE_SESSION_DIR` | `connectors/google/.session` (dev fallback) | profile and state |
| `HORUS_GOOGLE_CONNECTOR_DIR` | checkout folder | connector folder Horus uses |
| `HORUS_GOOGLE_CONNECTOR_PYTHON` | venv python | interpreter Horus starts |
| `HORUS_GOOGLE_CONNECTOR_ENTRY` | `run.py` | script Horus starts |

## Safety

- Use a **dedicated Google test account**, not a primary account.
- Google may block a browser session or demand a challenge. Stop and sign in
  manually from `sign_in.py`; do not try to bypass it.
- Do not rotate the fingerprint or OS identity aggressively. The profile and
  preset are pinned on purpose.
- Log counts and tool names only. Never log email bodies, subjects, cookies,
  tokens, or profile contents.
- Google ToS / automation risk and the reasons for this design are recorded in
  `docs/decisions/0003-google-browser-connector.md`.
