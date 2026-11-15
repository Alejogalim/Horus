# 02 Door: calendar events and mail for paired apps

## Goal
A paired app holding `calendar:read` can call `list_events(from, to)` and one holding `mail:read` can call `list_mail(...)` over MCP and `/v1`; the owner can hide any connector source from apps with one switch.

## Scope (vertical slice)
Migration, Rust door tools + HTTP routes, scopes, pairing UI, per-source "Hidden from apps" toggle, docs. **Out of scope:** write tools, attachments, URLs in results, marking mail seen, per-item Private, moving credentials to Keys (plan 03), the Experimental switch (04), changing how connectors sync, granting scopes to already-paired apps (owner adds them in Apps).

## Implementation
Work in `/home/alejogalim/Documents/Projects/Horus`. Copy the pattern of `crates/horus-core/src/door/documents.rs` (Tool, Handler::Vault, routes, `ToolOutput::counted`).
1. **Migration** `store/migrations/0014_source_hidden.sql`: `ALTER TABLE sources ADD COLUMN hidden_from_apps INTEGER NOT NULL DEFAULT 0;` Register it as version 14 in `store/mod.rs`; fix any test that counts migrations.
2. **Core** (`domain/organizer.rs`, `domain/mail.rs`): add `hidden_from_apps: bool` to `SourceSummary`; add `set_source_hidden(id, bool)` (tick hlc like the neighbouring setters). Add `list_events_visible(from, to)` (all sources where `hidden_from_apps = 0`, ordered by `start_ms`) and `list_messages_visible(source: Option<&str>, unread_only, limit)` (same filter; never selects notifications). Reuse existing SQL in `list_events` / `list_messages_for`.
3. **Scopes** `door/scopes.rs`: add `CALENDAR_READ = "calendar:read"`, `MAIL_READ = "mail:read"` to the constants and `KNOWN_SCOPES`. In `door/apps.rs` (the "needs at least one read scope" check) allow both as read scopes.
4. **Section** `door/registry.rs`: add `Section::Calendar` ("calendar") and `Section::Mail` ("mail"); update the sections assertion test; register `calendar::tools()/routes()` and `mail::tools()/routes()` in `tools()` and `routes()`. Both sections are vault-backed (refused while locked, like Life).
5. **Tools** (new `door/calendar.rs`, `door/mail.rs`):
   - `list_events { from: "YYYY-MM-DD", to: "YYYY-MM-DD" }` (both required; reversed or window > 400 days → `invalid_input`). Returns `id, title, all_day, start, end, kind, cancelled, location, description, source` (source = display name). No `url`, no `external_id`. Route `GET /v1/events?from=&to=`.
   - `list_mail { source?: string, unread_only?: bool, limit?: int (default 20, max 50) }`. Returns `id, source, sender, subject, sent_at, unread, has_attachments, body` where body is cut at `MAX_DOOR_TEXT_CHARS` plus `body_truncated: bool`. No url, no external_id. Route `GET /v1/mail?source=&unread_only=&limit=`.
   - Both use `ToolOutput::counted(..)` so the access log records the count; both `writes: false`.
6. **UI**: `apps/desktop/src/features/apps/appsModel.ts`: add the two scopes to `KNOWN_SCOPES` (labels "Read calendar", "Read mail", hint: "Never attachments or links"); `DEFAULT_SCOPES = ["life:read", "calendar:read", "mail:read"]`; update its test. Add a Tauri command `source_set_hidden(id, hidden)` (command + `build.rs` + permission toml + `capabilities/default.json` + `ipc.ts`, exactly one permission) and a "Hidden from apps" toggle on each source in the Organizer and Mail screens (and expose `hidden_from_apps` in the source payload; regenerate `bindings.ts` via `cargo test -p horus-desktop`, never hand-edit).
7. **Docs**: `docs/API.md` (new Calendar and Mail sections, scope table, route table), `docs/THREAT_MODEL.md` one paragraph: events and mail leave the vault only through these two tools, only for apps holding the scope, never hidden sources, bodies capped, logged.

## Acceptance criteria
- [ ] Core tests: hidden source's events and mail never appear; unread_only, source filter, limit cap and date window work; reversed/oversized window rejected.
- [ ] Door tests: app without `calendar:read` gets `forbidden` on `list_events` (same for mail); locked vault refuses both; each call writes an access-log row with the count.
- [ ] `tools/list` and `GET /v1/tools` include both tools; results contain no `url`/`external_id` and no notifications.
- [ ] A fresh pairing form has Life, Calendar, Mail ticked; an existing app's scopes are unchanged by the upgrade.
- [ ] Toggling "Hidden from apps" in the UI makes that source disappear from the next `list_events` / `list_mail` call.
- [ ] Migrations 1–14 in order; a vault at 13 upgrades to 14.

## Verify
From the repo root: `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace`; `pnpm typecheck`; `pnpm lint`; `pnpm test`; `pnpm build`; `git diff --stat -- apps/desktop/src/lib/bindings.ts` empty after a second `cargo test -p horus-desktop`. Manual demo: pair an app, `curl -H "Authorization: Bearer <token>" "http://127.0.0.1:<port>/v1/events?from=2026-11-01&to=2026-11-30"` returns events; hide the source; same call returns `[]`.

## Notes
- Events/mail live in the encrypted vault, so these tools must be `Handler::Vault`, not the Projects-style always-on handler.
- `messages.body` may be large: cap it, and never return `notifications` rows.
- Our Life Inbox `inbox_*` door tools stay untouched; "Mail" is the connector mail only.
- Plan 01's rule still holds: exactly one permission per Tauri command.
