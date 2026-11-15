# 0002 - The first Vklass connector is a persistent scraper

Date: 2026-11-13. Status: accepted for the first Organizer slice. Reverses
decision 0001 for Vklass schedule; messages and notifications are the next slice.

## Decision

1. **Vklass schedule is read through the signed-in web app**, not the iCalendar
   subscription. The connector signs in with Camoufox and calls the same
   `Events/FullCalendar` endpoint the calendar page uses.
2. **The connector is a persistent local MCP server** (`describe` answers
   `persistent: true`). Horus keeps one Python process and one authenticated
   browser context for the unlocked session, and polls the schedule every 15
   minutes by default.
3. **The connector owns its credentials and browser session** under
   `connectors/vklass/.session/` for this slice. They are not in the Horus
   vault yet. Signing out deletes both files and closes the browser.
4. **Events are stored in the vault** as connector source data. Horus keeps the
   connector's `external_id` and a deterministic UUID, so a later sync can
   update or tombstone the same event.
5. **Messages and notifications stay out of this slice.** The endpoints are
   present in the connector for the next step, but no Horus UI or table reads
   them yet.

## Why this reverses 0001

Decision 0001 assumed no scripted sign-in was possible because Vklass puts its
login hosts behind an interactive bot check. The existing `ib-connect` project
shows a working Camoufox session: it signs in once, reuses the browser storage
state, and calls the calendar endpoint. The user explicitly chose to bring that
scraper into Horus rather than rely on a subscription link.

This is a deliberate, higher-risk choice:

- Vklass can change its bot check or HTML at any time.
- The saved browser state is a bearer token on disk.
- A headless browser is a large dependency that cannot be embedded in the Rust
  binary; the connector needs Python, Camoufox and its browser cache.

## Consequences

- The connector is only as available as its Python environment. The Organizer
  shows a clear "not installed" state when the process cannot start.
- `.session/` is git-ignored and must be kept private. Moving these files into
  the vault (or the OS keychain) is required before this leaves development.
- The schedule window is a moving `today - 7 .. today + 60` days. Horus
  tombstones events the connector no longer returns **inside that window**, so
  a shorter connector answer cannot silently keep stale events.
- The contract now documents `persistent: true`; connectors that do not set it
  keep the original start-per-sync behaviour.

## Not verified

- Nobody has run the connector against a live Vklass account from Horus yet.
- The maximum range accepted by `Events/FullCalendar`, the exact notification
  pagination, and the full Messenger response shape are still unconfirmed.
- The iCalendar route from 0001 may still be a useful fallback if the scraper
  becomes unreliable.
