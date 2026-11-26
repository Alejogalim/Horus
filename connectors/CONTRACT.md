# Connector contract (version 1)

This is the agreement between Horus and every connector. `src/contract.ts` is the exact definition; if this text and that file disagree, the file wins.

## How Horus talks to a connector

- Horus starts the connector as a separate program and talks to it with MCP over stdio (stdin and stdout).
- Each question is an MCP tool call. The answer goes in the tool result's `structuredContent`.
- The connector is started when a sync begins and stopped when it ends. It keeps nothing between runs.
- A connector whose `describe` answers `persistent: true` may instead be kept alive for the whole unlocked session. `configure` can then be called again later, including when the user edits its fields; every other rule still applies.

## The calls, in the order Horus makes them

| Tool | Horus sends | Connector answers |
|---|---|---|
| `describe` | nothing | Its `id`, display `name`, `contract_version` (1), the `fields` the user must fill in, and whether it supports `notifications`, `messages` and `courses`. |
| `configure` | `settings` and `secrets`: the values for those fields | `{ "ok": true }` |
| `check_auth` | nothing | `ok`, and when not ok a `message` telling the user what to do |
| `list_events` | `from` and `to` (dates, both included) | `events`, and the `covered` window |
| `list_notifications` (optional) | `since` (date-time) | `notifications` posted after that moment |
| `list_messages` (optional) | `since` (date-time), optional `cursor` | message threads with activity after that moment, plus `next_cursor` when there is another page |
| `list_courses` (optional) | nothing | `courses` the signed-in user belongs to |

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
| `cancelled` | Optional. `true` when the source reports the event as cancelled. |
| `updated_at` | Optional date-time. Lets Horus skip unchanged events. |

A date-time without an offset is rejected: `08:15` means different moments in different countries.

### The covered window

`covered` is the part of the requested window the source really answered for. Horus replaces its stored events for this source only inside `covered`: an event it has stored there that is no longer returned is treated as deleted.

A source with a limited range must say so. The Vklass feed reaches 31 days ahead; asked for the next 90 days, the connector answers with `covered.to` 31 days from today, and Horus leaves anything later alone.

Two optional fields on the `list_events` answer describe how trustworthy it is:

| Field | Notes |
|---|---|
| `status` | Optional. `ok` (the default when absent): the answer is complete for `covered`. `partial`: the source truncated or degraded the answer; Horus keeps its stored events and does not treat anything as added or removed. |
| `sequence` | Optional number counting the source's `list_events` answers in order. A gap tells Horus it missed an answer, so it treats the next sync as a re-import. |

### Notifications

`external_id`, `title`, `posted_at` (date-time with offset), and optional `body` and `url`.

Notifications have no covered window: a later call may omit an old notification without meaning it was deleted. Horus only upserts them.

### Messages

`external_id`, `sent_at` (date-time with offset), and optional `thread_id`, `sender`, `subject`, `body`, `url`, `unread`, and `has_attachments`.

A connector may represent the latest message of a thread as one message. `thread_id` is stable across updates to that thread. `next_cursor` is opaque to Horus and must be passed back unchanged. Messages, like notifications, have no covered window and are only upserted.

### Courses

`external_id` and `name`, plus optional `url`. Courses are the current list, not a window; a later call may omit an old course without meaning it was deleted.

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
