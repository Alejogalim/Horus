# Connector contract (version 1)

This is the agreement between Horus and every connector. `src/contract.ts` is the exact definition; if this text and that file disagree, the file wins.

## How Horus talks to a connector

- Horus starts the connector as a separate program and talks to it with MCP over stdio (stdin and stdout).
- Each question is an MCP tool call. The answer goes in the tool result's `structuredContent`.
- The connector is started when a sync begins and stopped when it ends. It keeps nothing between runs.

## The calls, in the order Horus makes them

| Tool | Horus sends | Connector answers |
|---|---|---|
| `describe` | nothing | Its `id`, display `name`, `contract_version` (1), the `fields` the user must fill in, and whether it supports `notifications`. |
| `configure` | `settings` and `secrets`: the values for those fields | `{ "ok": true }` |
| `check_auth` | nothing | `ok`, and when not ok a `message` telling the user what to do |
| `list_events` | `from` and `to` (dates, both included) | `events`, and the `covered` window |
| `list_notifications` (optional) | `since` (date-time) | `notifications` posted after that moment |

`describe` must work before `configure`; every other call comes after it.

### Fields

Each field has a `key`, a `label`, optional `help`, and two flags: `required`, and `secret`. Secret fields (links, tokens, cookies) are stored in the vault and arrive under `secrets`; the rest arrive under `settings`.

### Events

| Field | Notes |
|---|---|
| `external_id` | Required. Stable ID from the source: the same event gets the same ID on every call. |
| `title` | Required. |
| `all_day` | Required. |
| `start` | Required. If `all_day`: a date, `2026-11-13`. Otherwise a date-time with offset, `2026-11-13T08:15:00+01:00`. |
| `end` | Optional, same format as `start`. For all-day events it is the day after the last day. |
| `kind` | `class`, `exam`, `deadline` or `other`. |
| `location`, `description`, `url` | Optional. |
| `updated_at` | Optional date-time. Lets Horus skip unchanged events. |

A date-time without an offset is rejected: `08:15` means different moments in different countries.

### The covered window

`covered` is the part of the requested window the source really answered for. Horus replaces its stored events for this source only inside `covered`: an event it has stored there that is no longer returned is treated as deleted.

A source with a limited range must say so. The Vklass feed reaches 31 days ahead; asked for the next 90 days, the connector answers with `covered.to` 31 days from today, and Horus leaves anything later alone.

### Notifications

`external_id`, `title`, `posted_at` (date-time with offset), and optional `body` and `url`.

## Errors

- A problem the user can fix (expired link, missing permission) is not a crash: `check_auth` answers `ok: false` with a `message`.
- Anything else: fail the tool call with a short message. Horus shows the source as failed and keeps the last good data.
- Never put a secret in an error message.

## Rules

- Read-only. A connector never changes anything at the source.
- stdout carries the protocol only. Logs go to stderr.
- Secrets live in memory only: never on disk, in logs, in environment variables or in command-line arguments.
- Talk only to the source's own servers.

## Changing the contract

Change `src/contract.ts`, run `pnpm schema`, update this file, and raise `CONTRACT_VERSION` if an existing connector would break.
