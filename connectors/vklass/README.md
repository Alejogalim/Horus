# Vklass connector

An MCP service that sits between Horus and Vklass. It signs in with Camoufox
(headless), asks Vklass for the schedule, and answers in the connector contract
from [`../CONTRACT.md`](../CONTRACT.md). Horus never embeds a Vklass page and
never sees the browser: it only starts this process and calls its tools.

Tools: `describe`, `configure`, `check_auth`, `list_events`,
`list_notifications`, `list_messages`, `list_courses`, plus `status`,
`clear_session` and `clear_credentials` for the UI.

## Setup (dev)

Python 3.12 and a C toolchain. From this folder:

```powershell
# One-time: use any Python 3.12 launcher you have.
python -m venv .venv

# Windows
.\.venv\Scripts\python.exe -m pip install -r requirements.txt
.\.venv\Scripts\python.exe -m camoufox fetch

# macOS / Linux
./.venv/bin/python -m pip install -r requirements.txt
./.venv/bin/python -m camoufox fetch
```

Horus looks for `.venv\Scripts\python.exe` (Windows) or `.venv/bin/python`
(macOS/Linux) by default. Override with `HORUS_VKLASS_CONNECTOR_PYTHON` and
`HORUS_VKLASS_CONNECTOR_ENTRY`; see the root `.env.example`.

## Run and check

Horus starts it:

```text
<python> -u run.py
```

You can play the role of Horus without the app:

```powershell
cd ..\..
pnpm check --config connectors\vklass\.session\check.json --cmd `
  "connectors\vklass\.venv\Scripts\python.exe" -u "connectors\vklass\run.py"
```

`check.json` is local only (it is under `.session/`, which is git-ignored):

```json
{ "settings": { "school_id": "3212" }, "secrets": { "username": "...", "password": "..." } }
```

To test parser changes without a Vklass login, put `"fixtures": "1"` in the
check config's `settings`:

```json
{ "settings": { "school_id": "3212", "fixtures": "1" }, "secrets": {} }
```

`list_events`, `list_notifications`, `list_messages` and `list_courses` then
answer from `fixtures/` and no browser starts.
The check harness gives the connector a sanitized environment, so setting
`VKLASS_FIXTURES` in your shell is not enough there. Fixture credentials are
not written to `.session/credentials.json`.

Unit tests:

```powershell
.\.venv\Scripts\python.exe -m unittest discover -s tests -v
```

## Local state (temporary)

The connector owns its state; Horus does not read these files yet:

| File | Contents |
|---|---|
| `.session/credentials.json` | Vklass username and password |
| `.session/storage_state.json` | browser cookies and localStorage |
| `.session/settings.json` | `school_id` |

This is a deliberate first-slice shortcut: it keeps the integration out of the
Horus vault for now, but the session file is a bearer token. Keep the folder
private, never commit it, and use **Sign out** in the Organizer to delete it.
Later slices can move both files into the vault or the OS keychain.

## Environment

| Variable | Default | Meaning |
|---|---|---|
| `VKLASS_FIXTURES` | unset | `1`: answer `check_auth`/`list_events` from fixtures, no browser |
| `VKLASS_LOG_LEVEL` | `INFO` | stderr verbosity |
| `HORUS_VKLASS_SESSION_DIR` | `connectors/vklass/.session` | where the files above live |
| `HORUS_VKLASS_CONNECTOR_DIR` | checkout folder | connector folder Horus uses |
| `HORUS_VKLASS_CONNECTOR_PYTHON` | venv python | interpreter Horus starts |
| `HORUS_VKLASS_CONNECTOR_ENTRY` | `run.py` | script Horus starts |

The polling cadence is set by Horus (see root `.env.example`), not here.

## Contract notes

- `external_id` is the Vklass event id (`Lecture…`), stable across syncs.
- `covered` is the requested window. `list_events` asks in 28-day chunks, so a
  server-side range cap cannot silently cut the window Horus tombstones.
- `cancelled` is an optional additive field this connector returns so the
  Organizer can strike a cancelled lesson through.
- `persistent: true` in `describe` tells Horus it may keep the process alive
  for the whole unlocked session; the browser context stays warm between calls.
- Notifications have no Vklass id in the rendered HTML, so `external_id` is a
  hash of title, timestamp, body and link. The same notice keeps the same id.
- Messages are message threads: `external_id` and `thread_id` are the Vklass
  thread id, and `body` is the latest message preview. Pagination is handled by
  passing `next_cursor` back as `cursor`.
- Notifications and messages are only upserted; Horus never treats a missing
  row as deleted.
- Courses come from the current Groups/Discover page. Only cards marked
  `course-group` are returned; class and school cards are filtered out.
- Stdout is the MCP channel. Log only to stderr (`logging`).
