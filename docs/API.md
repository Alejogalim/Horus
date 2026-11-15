# Horus API (version 1)

This is the contract between Horus and every app that reads it. Two doors expose
it: an MCP server for AI tools and agents, and a local HTTP API for ordinary
programs. One core, one tool registry, one permission pipeline sits behind both,
so an app cannot get different answers or different checks from either door.

Written like `connectors/CONTRACT.md`: what an app sends, what Horus answers, and
what the rules are. The Rust registry in `crates/horus-core/src/door/registry.rs`
is the source of truth; if this text and that code disagree, the code wins.

## Versioning

The version is **v1** and appears in HTTP paths (`/v1/…`). A breaking change gets
a new version and the old one is kept for a while. Adding a tool, an endpoint or a
field is not breaking and does not raise the version.

## How an app gets in

An app is **paired** by its owner in Horus (**Connected apps**). Pairing shows a
token **once**; Horus keeps only its SHA-256 hash, so a lost token cannot be
recovered — pair the app again. The token looks like `horus_` followed by 43
URL-safe base64 characters.

Every request carries that token. Horus:

1. hashes the token, looks the app up by the hash, and compares in constant time;
2. refuses a **revoked** app at once, even on a connection that is already open;
3. refuses every request while the vault is **locked** (`locked`) — except a
   Projects tool, which keeps answering from the plain `projects.db`;
4. checks the tool's **scope** against the app's scopes (`forbidden`);
5. runs the tool, then removes any page the app may not see (**Private** and
   scope filters) from the result;
6. writes an **access log** entry: app, time, tool or resource, item count and
   result code. Never any content.

Private pages are invisible to every app, whatever its scopes. A page under a
Private page is Private too. A link from a page an app may read to one it may
not never names the target: it renders as `[[Private page]]` in Markdown and
plain text, and a search snippet redacts that title, so a link cannot disclose a
title the app is not allowed to know.

## Starting the doors

- **MCP**: an MCP client launches the `horus-mcp` helper over stdio. The helper
  forwards `tools/list` and `tools/call` to the running Horus over a local socket.
  ```sh
  claude mcp add horus -- /path/to/horus-mcp --token horus_…
  ```
  The token may also be passed in `HORUS_TOKEN`, which keeps it out of the
  process list. `--data-dir` (or `HORUS_DATA_DIR`) points the helper at another
  Horus data folder, which is how a throwaway vault is tested.

  With Horus **locked** every tool call answers with a readable error
  (`Horus is locked. Unlock Horus, then try again.`). With Horus **not running**
  the helper answers `Horus is not running. Start Horus, unlock the vault, then
  try again.` Both reach the model as a tool error, not a protocol error, so the
  sentence is what the person sees.

- **HTTP**: the running Horus listens on `127.0.0.1` only. The port is chosen by
  the operating system and written to `door-port` in Horus' data folder, so
  nothing is hard-coded. `HORUS_DOOR_PORT` asks for a fixed port (development
  only). The door is **off until at least one app is paired**, and stops when the
  last app is revoked and on quit. Locking does **not** stop it while a paired
  app holds a Projects scope: that app keeps reaching Projects, and every other
  tool answers `locked`.

## The local socket protocol

The socket lives at `door/door.sock` in Horus' data folder: the `door/`
subdirectory is created mode `0700` and the socket itself `0600`, so no other
user on the machine can even open it. The subdirectory is used on purpose, so the
data folder itself is never chmodded (it may be shared). It speaks
newline-delimited JSON: one request per line, one response per line, and it
stays open for more lines. Each connection is served on its own thread, so a
silent client never holds up another app or a lock; an idle connection is
dropped after a few seconds.

Request:

```json
{"token": "horus_…", "op": "tools/list"}
{"token": "horus_…", "op": "tools/call", "tool": "search", "input": {"query": "chem"}}
```

Response, either shape:

```json
{"ok": true, "result": []}
{"ok": false, "error": {"code": "locked", "message": "Horus is locked. Unlock Horus, then try again."}}
```

`tools/list` answers `{"ok": true, "result": {"tools": [ … ]}}`, where each tool
has the MCP shape below.

## Errors

One shape on both doors:

```json
{"error": {"code": "forbidden", "message": "this app does not have the life:read scope"}}
```

| Code | HTTP status | Meaning |
|---|---|---|
| `unauthorized` | 401 | The token is missing, unknown or revoked. |
| `forbidden` | 403 | The app's scopes do not allow this request. |
| `locked` | 423 | The vault is locked. Unlock Horus and try again. |
| `not_found` | 404 | No such tool, route, page — or the app may not see it. |
| `invalid_input` | 400 | The request is malformed. |
| `rate_limited` | 429 | Too many requests, or the Inbox is holding its fill; the message says which. |
| `unavailable` | 503 | An optional local part of Horus is not set up, e.g. the embedding model has not been downloaded. |
| `internal` | 500 | Something failed inside Horus. |

`not_found` is used for a page the app may not read, on purpose: an app cannot
learn that a Private page exists. Messages never contain page text, tokens or
file paths.

Both doors are rate-limited with one shared token bucket per token (30 requests
in a burst, then 2 per second), and the socket answers the same way. A request
with no token, or a token that names no app, is charged against a single shared
"unauthenticated" bucket rather than a bucket of its own, so guessing tokens is
limited as a whole and cannot grow Horus's memory. A limited HTTP request answers
`429` with `Retry-After: <seconds>`; a limited socket request answers
`rate_limited` with the same wait. A full Inbox answers `rate_limited` too, but
with a message instead of a wait: only the owner's review clears it.

## Scopes

An app holds scope strings plus optional resource filters. Later parts of Horus
add their own scope; the model does not change.

| Scope | What it opens |
|---|---|
| `life:read` | Search pages, read their text (as Markdown), walk the tree, read links and tags. |
| `life:inbox` | Add notes and proposed edits to the Inbox you review. Never changes a page on its own. |
| `collections:read` | Read collections, their fields and their entries. |
| `semantic:read` | Search by meaning, using the local embedding model. |
| `projects:read` | List projects, read one project and its graph. Answers **while the vault is locked**. |
| `projects:write` | Write notes, tags, links, tour steps and draft tours into a project. Answers **while the vault is locked**. |
| `documents:read` | Read document names and extracted text. **Never the original bytes and never the file store's path.** |
| `calendar:read` | Read calendar events for the days it asks about, from every source the owner shares. **Never links and never the connector's own ids.** |
| `mail:read` | Read connector mail from the sources the owner shares. **Never attachments, links or the connector's own ids.** |

A source the owner marks **Hidden from apps** contributes nothing to either
scope: its events and its messages are invisible to every app, whatever its
scopes. The switch is per source, in Organizer and Mail.

**Resource filters**, per app:

- **tags** — when set, the app sees only pages carrying one of those tags (the
  tags the editor derives, lower-cased).
- **subtrees** — when set, the app sees only the named pages and the pages inside
  them.
- **collections** — when set, the app sees only the named collections (ids or
  names) and their entries, even inside `collections:read`. When empty, every
  collection its `collections:read` scope opens is visible. An **id** matches
  one collection; a **name** matches every collection with that name (built-ins
  and custom lists alike), so prefer ids when two lists could share a name.
- **document_folders** — when set, the app sees only documents inside the named
  folders (ids or names) and their subfolders. When empty, every document its
  `documents:read` scope opens is visible. A non-empty list deliberately does
  **not** open top-level documents: "only these folders" means exactly that.

A filter narrows its scope; it never widens it. Private always wins. A
**Private** collection is invisible to every app, whatever its scopes: its
entries, their subpages, its fields and its links never appear through any
tool. The Life tools obey this too, because an entry is an ordinary page: a
Private entry is `not_found` to `get_page`, absent from `search` and
`list_pages`, and never named in `page_links`.

## Tools

Each tool is a name, a description, a JSON Schema for its input, and a handler.
MCP exposes it as-is; HTTP exposes `POST /v1/tools/<name>` with the input as the
JSON body, plus any friendly route the tool declares.

### `search`

Full-text search over page titles and text, using the index Horus already keeps.
Every word must appear; the last word may be a prefix.

```json
{"query": "colorimeter"}
```

Returns an array, best first:

```json
[
  {"id": "0192…", "title": "Chemistry IA", "snippet": "…the colorimeter measured…"}
]
```

`GET /v1/search?q=colorimeter` is the friendly route.

### `list_pages`

The page tree, one level at a time. No argument (or `null`) is the top level;
`parent_id` lists the pages directly inside one page.

```json
{"parent_id": null}
```

```json
[
  {"id": "0192…", "title": "School", "parent_id": null,
   "created_at": 1731580000000, "updated_at": 1731580000000}
]
```

`GET /v1/pages` and `GET /v1/pages?parent=<id>`.

### `page_links`

A page's links out, the pages linking to it, and its tags. Only pages the app may
see appear on either side.

```json
{"id": "0192…"}
```

```json
{
  "id": "0192…",
  "links": [{"id": "0193…", "title": "Method"}],
  "backlinks": [{"id": "0194…", "title": "Sources", "parent_id": null,
                 "created_at": 1731580000000, "updated_at": 1731580000000}],
  "tags": ["chemistry", "ib-2026"]
}
```

`GET /v1/pages/{id}/links`.

### `get_page`

One page as Markdown and as plain text, with where it sits and when it last
changed. Links come out as `[[Title]]`, exactly as a Markdown export writes them.
A link to a page this app may not see renders as `[[Private page]]` — never its
stored label, which is that page's title when the link was made — in both the
Markdown and the plain text. A search snippet is redacted the same way, because
the index stores a link's label as text of the linking page.

```json
{"id": "0192…"}
```

```json
{
  "id": "0192…",
  "title": "Chemistry IA",
  "parent_id": "0190…",
  "updated_at": 1731580000000,
  "markdown": "# Chemistry IA\n\nThe colorimeter measured absorbance.\n",
  "text": "The colorimeter measured absorbance."
}
```

A trashed page, a purged page and an id that never existed all answer
`not_found`, so a tool can never return the content of a page you threw away.

`GET /v1/pages/{id}`.

### `add_to_inbox`

Write a Markdown note into the owner's Inbox. It becomes a real page under the
pinned Inbox, marked with the app's name, and waits for the owner to **Keep** or
**Discard** it. The app cannot edit it afterwards.

```json
{"title": "Chem summary", "markdown": "## Facts\n\n- one\n- two"}
```

`title` is at most 200 characters; `markdown` is at most 256 KB. A `[[Link]]`
in the note points at the first page with that title, as the editor's own links
do. The Inbox holds at most **500** waiting items in total and at most **200**
from any one app, counting notes and proposed edits together. When either limit
is reached, `add_to_inbox` and `suggest_edit` answer `rate_limited` with a
message saying the owner must review the Inbox first; keeping, discarding,
accepting or rejecting an item frees its slot. Returns the new page:

```json
{
  "id": "0192…",
  "title": "Chem summary",
  "parent_id": "0190…",
  "origin_app": "Claude Code",
  "created_at": 1731580000000,
  "updated_at": 1731580000000
}
```

`POST /v1/inbox` is the friendly route, with the same JSON body.

### `suggest_edit`

Propose a new body for an existing page. The proposal waits in the Inbox as a
line difference between the page's current Markdown and the proposal; the page
changes only if the owner clicks **Accept**. The target must be a page this app
may read: a Private page, an out-of-scope subtree, a trashed page and an id that
never existed all answer `not_found`.

```json
{"page_id": "0192…", "markdown": "The colorimeter measured absorbance at 540 nm."}
```

```json
{"id": "0195…", "page_id": "0192…", "origin_app": "Claude Code", "status": "waiting"}
```

If the owner changes the page after the suggestion was made, accepting it warns
first and only overwrites the body when the owner confirms.
### `list_collections`

The collections this app may read, with how many fields and entries each has.
Private collections, and collections outside the app's allow-list, are left out.

```json
{}
```

```json
[
  {
    "id": "0192…",
    "name": "Books",
    "icon": "collections",
    "description": "What I read",
    "built_in": null,
    "field_count": 4,
    "entry_count": 12
  }
]
```

`GET /v1/collections`.

### `list_entries`

One collection's fields and entries with typed values. `collection` is an id or
a name. Either name a saved `view`, or pass the `filter` and `sort` JSON
yourself; with neither you get every entry.

```json
{"collection": "Books"}
```

```json
{
  "collection": {"id": "0192…", "name": "Books", "built_in": null},
  "view": {"kind": "table", "group_field_id": null},
  "fields": [
    {
      "id": "0193…",
      "name": "Status",
      "type": "select",
      "position": 0,
      "options": {
        "choices": [
          {"id": "to-read", "name": "To read", "color": "amber"},
          {"id": "done", "name": "Done", "color": "green"}
        ],
        "include_time": false
      },
      "link_collection_id": null
    }
  ],
  "entries": [
    {
      "id": "0194…",
      "title": "Dune",
      "collection_id": "0192…",
      "created_at": 1731580000000,
      "updated_at": 1731580000000,
      "values": {"0193…": "to-read"},
      "linked_from": [
        {"field_id": "0195…", "field_name": "Sequel of", "entry_id": "0196…", "title": "Dune Messiah"}
      ]
    }
  ],
  "count": 1
}
```

`GET /v1/collections/{id}/entries`, where `{id}` is a collection id or name.

**Field types and their values**, always keyed by field id:

| Type | JSON value |
|---|---|
| `text` | a string |
| `number` | a number |
| `date` | `"2026-03-14"`, or `"2026-03-14T09:30"` when the field includes a time |
| `checkbox` | `true` or `false` |
| `select` | one choice id from the field's `options.choices` |
| `multi_select` | an array of choice ids, without duplicates |
| `link` | `{"id": "0194…", "title": "Dune"}`, or omitted when the value is empty or the target is not visible |
| `url` | an `http://` or `https://` address |

An empty cell is left out of `values` rather than sent as `null`. A link
field's `link_collection_id` is also `null` when that collection is Private or
outside the app's allow-list, so the field never names a list the app cannot
read. A link's
`title` is resolved at read time, so renaming the target follows. `linked_from`
is the reverse side of every relation that points at this entry; a source the
app may not read is left out, as is a relation whose field's collection is
hidden. An entry is also a normal page, so its id works with `get_page` and it
is found by `search` when the app may read it.

**Filters.** A filter is AND or OR over conditions. A condition names a field
(id) or leaves `field_id` out to test the entry's title.

```json
{"match": "and", "conditions": [
  {"field_id": "0193…", "op": "is", "value": "to-read"},
  {"field_id": "0197…", "op": "gte", "value": 4}
]}
```

| Operator | Types | Meaning |
|---|---|---|
| `contains` | text, url, title | case-insensitive substring |
| `is`, `is_not` | text, url, select, date, number, link, title | equality; a select may be named by id or by choice name |
| `is_empty` | every type | missing, null, empty string or empty list |
| `before`, `after` | date | ISO string order |
| `gt`, `gte`, `lt`, `lte` | number | numeric comparison |
| `checked`, `unchecked` | checkbox | `true` / `false` |
| `has`, `has_not` | multi_select | the list contains / does not contain the choice id |

**Sorting.** A list of keys, first wins, then the next, and finally the id so
two reads agree. Leave `field_id` out to sort by title; missing values sit last
whichever direction runs. A select sorts by the choice's position in its field,
so "Todo" may come before "Done" whatever their ids.

```json
[{"field_id": "0193…", "direction": "asc"}, {"direction": "asc"}]
```

Entry pages require the `collections:read` scope in addition to `life:read`:
an app that may read Life but not collections does not find an entry through
`search`, `list_pages`, `get_page` or `page_links`, and an entry's title is
redacted from a snippet just like a Private page's.

**Saved views.** Pass `"view": "<id>"` to use a view saved in Horus. Its filter,
sort and board grouping replace the arguments, and the response's `view.kind`
is `"table"` or `"board"`. A view of another collection, or a hidden one, is
`not_found`.

### `semantic_search`

Find pages by what they mean, not only by the words they contain. Horus embeds
the query with a small model that runs on this computer — no text leaves the
machine — and returns the closest pages, each with its best matching chunk.

```json
{"query": "how concentration changes the rate of reaction", "limit": 10}
```

```json
[
  {"id": "0192…", "title": "Chemistry IA",
   "snippet": "The iodine clock was used to time the reaction at each concentration…",
   "score": 0.72}
]
```

`limit` is optional and capped at 30. The score is cosine similarity, best
first. Results pass through the same Private and scope filters as every other
tool, **before** the limit is applied, so an app never gets fewer results while
more pages it may see exist. A Private page's chunk is never used as a snippet.

The model is optional: the owner downloads it explicitly in **Vault → Search by
meaning** (the size is shown first), and it is never fetched by a door request.
If it has not been downloaded, this tool answers `unavailable` (HTTP 503) with
the readable message `search by meaning is not available in Horus: …`; every
other tool keeps working.

`GET /v1/semantic_search?q=how+concentration+changes+the+rate`.

### `changes_since`

What happened to pages since a cursor, so a reader can sync cheaply: call this,
then `get_page` for the changed ids it wants. No content, no titles — an id, a
kind and a time.

```json
{"since": "v1:42", "limit": 100}
```

```json
{
  "changes": [
    {"id": "0192…", "kind": "updated", "at": 1731580000000},
    {"id": "0193…", "kind": "removed", "at": 1731580010000}
  ],
  "next_cursor": "v1:57",
  "has_more": false
}
```

One entry per page; the page's latest change in the window wins. Kinds are
`created`, `updated` and `removed`. `removed` means the app may no longer see the
page — it was trashed, deleted, or made Private (a subpage under a newly Private
parent counts). A page that is hidden now and was only created or updated while
hidden is left out entirely, so the feed never discloses that a Private page
exists. Omit `since` for the first call. The cursor is opaque: store
`next_cursor` and pass it back; treat it as a string, not a number.

A `removed` entry can name an id the app never saw. For example, a page created,
marked Private and then trashed between two polls has `trashed` as its latest
change, so the feed reports `removed` even though the app was never told the page
existed. The feed gives each page's latest state in the window, not a history;
an unknown id marked `removed` is safe to ignore.

`GET /v1/changes?since=v1:42`.

`changes_since` needs `life:read`; `semantic_search` needs `semantic:read`. A page
that leaves an app's tag or subtree filter is simply not reported; the app may
keep a stale id, and `get_page` on it answers `not_found`.

## Documents

Documents are encrypted originals. The door serves **names and extracted text
only**: never the original bytes and never a path into the file store. A Private
document is `not_found` to every tool and its name is redacted from any page or
document snippet an app may read. A locked vault refuses all three tools.

### `list_documents`

Metadata only, for one folder or every folder.

```json
{"folder": "School"}
```

`folder` may be a folder id or name; leave it out for every folder. Returns:

```json
[
  {
    "id": "0192…",
    "name": "Chemistry IA.pdf",
    "kind": "pdf",
    "mime": "application/pdf",
    "size": 184320,
    "current_version": 3,
    "folder_id": "0192…",
    "updated_at": 1731000000000,
    "tags": ["school"],
    "preview": "pdf"
  }
]
```

`GET /v1/documents?folder=School`.

### `search_documents`

Words in document names and extracted text. Every word must appear; the last may
be a prefix.

```json
{"query": "colorimeter"}
```

```json
[
  {"id": "0192…", "name": "Chemistry IA.pdf", "kind": "pdf", "updated_at": 1731000000000,
   "snippet": "…the colorimeter measured…"}
]
```

`GET /v1/documents/search?q=colorimeter`.

### `get_document_text`

The extracted text, capped at 200,000 characters. A format with no text (an
image, an unknown file, a scanned PDF) answers an empty string and
`"truncated": false`.

```json
{"id": "0192…"}
```

```json
{"id": "0192…", "name": "Chemistry IA.pdf", "kind": "pdf",
 "text": "…", "chars": 4211, "truncated": false}
```

`GET /v1/documents/{id}/text`.

The full-text and semantic indexes carry documents as their own source, so
Ctrl+K in Horus finds a file by a sentence in it or by what it is about.

## Calendar

Calendar events come from the connector sources, and they stay in the vault. The
door serves a deliberately smaller shape than the vault stores: never the
connector's own `external_id`, never an event's `url`, and nothing at all from a
source the owner has hidden from apps. A locked vault refuses this section.

### `list_events`

Every event whose start date falls inside the window, across every source the
owner shares, earliest first. `from` and `to` are both required and both are
`YYYY-MM-DD`; the window is inclusive, and a reversed window or one wider than
**400 days** answers `invalid_input`. Cancelled events are included and flagged
with `cancelled`; `end`, `location` and `description` may be `null`.

```json
{"from": "2026-11-01", "to": "2026-11-30"}
```

```json
[
  {
    "id": "0192…",
    "title": "Math",
    "all_day": false,
    "start": "2026-11-13T09:00:00+01:00",
    "end": "2026-11-13T10:00:00+01:00",
    "kind": "class",
    "cancelled": false,
    "location": "Room 12",
    "description": null,
    "source": "Vklass"
  }
]
```

`source` is the source's display name, not its id. There is no `url` and no
`external_id` in the answer.

`GET /v1/events?from=2026-11-01&to=2026-11-30`.

## Mail

This is the mail Horus synced from the connector sources, and only the
`messages` table of it: `notifications` never leave through this door, and the
Inbox's own `inbox_*` tools stay separate. The vault must be unlocked, and a
source the owner hid from apps contributes nothing — naming it explicitly
returns an empty list rather than an error.

### `list_mail`

Messages newest first. `source` is an id or a display name (names are matched
without case) and defaults to every shared source. `unread_only` defaults to
`false`. `limit` defaults to **20** and cannot exceed **50**. A message with no
sender, subject or body reports `null` for that field; `body` is cut at
**200,000** characters and `body_truncated` says whether it was cut.

```json
{"source": "Gmail", "unread_only": true, "limit": 20}
```

```json
[
  {
    "id": "0192…",
    "source": "Gmail",
    "sender": "Teacher",
    "subject": "Lab report",
    "sent_at": "2026-11-13T14:03:00+01:00",
    "unread": true,
    "has_attachments": false,
    "body": "Remember to bring the data table.",
    "body_truncated": false
  }
]
```

`unread` means the connector still reports it unread and it has not been opened
in Horus. There is no `url`, no `external_id`, and attachments never leave the
vault: only the flag `has_attachments` does.

`GET /v1/mail?source=Gmail&unread_only=true&limit=20`.

## Projects

Projects are the one part of Horus that is **not encrypted** (decision
[0004](decisions/0004-projects-outside-the-vault.md)). They live in a plain
`projects.db` next to the vault, so their tools answer while the vault is
locked. Everything here returns what Horus knows about a project; it never
returns a file path, and a write never changes a file on disk.

A **project node** target is one of:

| Target | Names |
|---|---|
| `project` | the project itself |
| `folder:<relative path>` | a folder inside the project |
| `file:<relative path>` | a file inside the project |
| `note:<id>` | a plain project note, or a Life page that is a project note |
| `tour:<id>` | a tour |

A relative path is checked against the project root: no leading `/`, no `..`,
and, when the folder is on this device, the entry must exist inside it and
symlinks may not escape. A tag or link that names something else answers
`invalid_input`.

The graph node ids are the ones the Map draws (`apps/desktop/src/features/projects/graphModel.ts`):
`p:<project>`, `f:<project>:<path>`, `n:<id>`, `t:<tag>`, `tr:<tour>`,
`pt:<draft>`, `m:<parent>`.

### `list_projects`

Every project, with what its card shows. Answers while locked.

```json
{}
```

```json
[
  {
    "id": "0192…",
    "name": "Horus",
    "available": true,
    "readme": {"name": "README.md", "excerpt": "# Horus\n…"},
    "languages": [{"name": "Rust", "bytes": 120000, "files": 42}],
    "files": 210, "dirs": 31, "bytes": 1840000,
    "modified_at": 1731580000000, "truncated": false,
    "git": {"branch": "main", "changed": 2,
            "commits": [{"hash": "29dcf99", "subject": "…", "author": "…", "at": 1731580000000}]}
  }
]
```

`available` is false when the folder is not on this device; the rest of the
card is then empty. `readme` and `git` may be `null` (no README, no repository).
`GET /v1/projects`.

### `get_project`

One project: the same card, plus counts of its notes, tags, tours and draft
tours. Answers while locked.

```json
{"id": "0192…"}
```

```json
{"id": "0192…", "name": "Horus", "available": true, "readme": {…},
 "languages": […], "files": 210, "dirs": 31, "bytes": 1840000,
 "modified_at": 1731580000000, "truncated": false, "git": {…},
 "notes": 3, "tags": 4, "tours": 1, "draft_tours": 1}
```

`GET /v1/projects/{id}`.

### `project_graph`

The nodes and edges the Map draws: the project, its folders and files, notes,
tags, links and tours. `depth` is how many folder levels to expand (0–4,
default 2). Answers while locked; Life notes appear only while unlocked and
only when this app may read them (Private, tag and subtree filters apply).

```json
{"id": "0192…", "depth": 2}
```

```json
{
  "project": "0192…",
  "nodes": [
    {"id": "p:0192…", "label": "Horus", "kind": "project", "open": true, "faded": false, "agent": false},
    {"id": "f:0192…:src/main.rs", "label": "main.rs", "kind": "file", "open": false, "faded": false, "agent": true},
    {"id": "n:0193…", "label": "Auth lives in session.rs", "kind": "note", "open": false, "faded": false, "agent": true},
    {"id": "t:auth", "label": "#auth", "kind": "tag", "open": false, "faded": false, "agent": true},
    {"id": "tr:0194…", "label": "The walk", "kind": "tour", "open": false, "faded": false, "agent": false}
  ],
  "edges": [
    {"source": "p:0192…", "target": "f:0192…:src/main.rs", "kind": "tree"},
    {"source": "n:0193…", "target": "f:0192…:src/main.rs", "kind": "link"},
    {"source": "f:0192…:src/main.rs", "target": "t:auth", "kind": "tag"}
  ],
  "truncated": false
}
```

`kind` is `project`, `dir`, `file`, `note`, `tag`, `tour` or `more`.
`agent` marks a node an app touched in the last 24 hours. `truncated` says a
cap stopped the walk: **at most 500 nodes**, **at most 60 children per folder**,
and `depth` never exceeds 4. Tags and links beyond the depth are kept as nodes.

`GET /v1/projects/{id}/graph?depth=2`.

### `add_project_note`

Write a plain Markdown note into a project. The note records the app and the
time, appears in the graph at once, and is logged. `markdown` is at most 256 KB;
the title is the first useful line, at most 200 characters. A project holds at
most **2000** plain notes and Horus at most **20000** in total; past either, the
call answers `rate_limited` with a message saying to delete one. Optionally name a
`path` inside the project the note is about; a link from the note to it is
added.

```json
{"project": "0192…", "markdown": "## Auth\n\nLives in session.rs.", "path": "src/session.rs"}
```

```json
{"id": "0195…", "project_id": "0192…", "title": "Auth",
 "markdown": "## Auth\n\nLives in session.rs.",
 "origin_app": "Claude Code", "created_at": 1731580000000, "updated_at": 1731580000000}
```

`POST /v1/projects/{project}/notes`.

### `tag`

Put a tag on a project node. `tag` is trimmed, lower-cased and limited to 40
characters. A project holds at most 2000 tags; past that the call answers
`rate_limited` with a message. The same tag on the same node twice is one row.

```json
{"project": "0192…", "target": "file:src/main.rs", "tag": "#rust"}
```

```json
{"project_id": "0192…", "target": "file:src/main.rs", "tag": "rust",
 "origin_app": "Claude Code", "created_at": 1731580000000}
```

`POST /v1/projects/{project}/tags`.

### `link`

Connect two project nodes. Both ends use the target syntax above and are
checked against the project root. A project holds at most 2000 links.

```json
{"project": "0192…", "from": "note:0195…", "to": "file:src/main.rs"}
```

```json
{"id": "0196…", "project_id": "0192…", "source": "note:0195…",
 "target": "file:src/main.rs", "origin_app": "Claude Code", "created_at": 1731580000000}
```

`POST /v1/projects/{project}/links`.

### `add_tour_step`

Append one step to a tour, creating the tour when it does not exist. `tour` is
a title or an id. A step is a path inside the project and the sentence shown
while the Map is centred on it. At most 200 steps per tour and 2000 characters
per sentence. Creating a tour counts against the project's **100** tours and
Horus's **1000** in total; a full project answers `rate_limited`.

```json
{"project": "0192…", "tour": "The walk", "path": "src/main.rs", "note": "Start at the entry point."}
```

```json
{"id": "0194…", "project_id": "0192…", "title": "The walk",
 "origin_app": "Claude Code", "created_at": 1731580000000, "updated_at": 1731580000000,
 "steps": [{"position": 0, "path": "src/main.rs", "note": "Start at the entry point.",
            "origin_app": "Claude Code", "created_at": 1731580000000}]}
```

`POST /v1/projects/{project}/tour-steps`.

### `draft_tour`

Draft a tour and leave it for the owner to accept or reject. It waits in
`pending_tours`, works while locked, and appears in the Inbox under **Tours
waiting** and on the project page once unlocked. Same caps idea as the Inbox:
**50 drafts per project and 200 in total**; past either, this answers
`rate_limited` until the owner reviews one. Accepting turns the draft into a
real tour; rejecting deletes it.

```json
{"project": "0192…", "title": "The walk",
 "steps": [{"path": "src/main.rs", "note": "Start here."}]}
```

```json
{"id": "0197…", "project_id": "0192…", "project_name": "Horus",
 "title": "The walk", "origin_app": "Claude Code", "created_at": 1731580000000,
 "steps": [{"path": "src/main.rs", "note": "Start here."}]}
```

`POST /v1/projects/{project}/tours`.

### Projects logging and live updates

Every Projects request records app, time, tool, item count and result code in
`projects.db`; the Connected apps screen shows those entries next to the vault
log. A successful write emits the window event `horus-projects-changed`, so an
open Map redraws without a reload.

## HTTP routes

Everything is under `/v1`. `Authorization: Bearer <token>` on every request
except `GET /v1/health` and `GET /v1/tools`, which carry no vault data.

| Method | Path | Answers |
|---|---|---|
| `GET` | `/v1/health` | `{"ok": true, "version": 1, "locked": false}` |
| `GET` | `/v1/tools` | The tool list (no token needed). |
| `POST` | `/v1/tools/<name>` | Runs one tool; the body is its input. |
| `GET` | `/v1/search?q=` | `search` |
| `GET` | `/v1/pages?parent=` | `list_pages` |
| `GET` | `/v1/pages/{id}/links` | `page_links` |
| `GET` | `/v1/pages/{id}` | `get_page` |
| `POST` | `/v1/inbox` | `add_to_inbox` |
| `GET` | `/v1/collections` | `list_collections` |
| `GET` | `/v1/collections/{id}/entries` | `list_entries` |
| `GET` | `/v1/semantic_search?q=` | `semantic_search` |
| `GET` | `/v1/changes?since=` | `changes_since` |
| `GET` | `/v1/projects` | `list_projects` |
| `GET` | `/v1/projects/{id}` | `get_project` |
| `GET` | `/v1/projects/{id}/graph?depth=` | `project_graph` |
| `POST` | `/v1/projects/{project}/notes` | `add_project_note` |
| `POST` | `/v1/projects/{project}/tags` | `tag` |
| `POST` | `/v1/projects/{project}/links` | `link` |
| `POST` | `/v1/projects/{project}/tour-steps` | `add_tour_step` |
| `POST` | `/v1/projects/{project}/tours` | `draft_tour` |
| `GET` | `/v1/documents?folder=` | `list_documents` |
| `GET` | `/v1/documents/search?q=` | `search_documents` |
| `GET` | `/v1/documents/{id}/text` | `get_document_text` |
| `GET` | `/v1/events?from=&to=` | `list_events` |
| `GET` | `/v1/mail?source=&unread_only=&limit=` | `list_mail` |

Example:

```sh
curl -s -H "Authorization: Bearer $HORUS_TOKEN" \
  "http://127.0.0.1:$PORT/v1/search?q=colorimeter"
```

```json
[{"id": "0192…", "title": "Chemistry IA", "snippet": "…the colorimeter measured…"}]
```

## MCP tool shape

`tools/list` answers with the tools in MCP's own shape, so a client needs no
translation:

```json
{
  "name": "search",
  "description": "Search Life by words in page titles and text. …",
  "inputSchema": {"type": "object", "properties": {"query": {"type": "string"}}, "required": ["query"]},
  "annotations": {"readOnlyHint": true}
}
```

`tools/call` puts the result in `structuredContent` and also as text, so a client
that understands either shape can use it. A failure is `isError: true` with a
readable sentence, not a protocol error.

## Rules

- Apps never edit or delete an existing page. `life:inbox` lets them add notes
  and propose edits; both land in an Inbox the owner reviews, and `suggest_edit`
  changes a page only after the owner accepts it. Every write goes through the
  same scopes, Private rule and access log as a read.
- Nothing in Horus can be reached through the door except Life, collections,
  documents, calendar, mail and Projects. Documents serve names and extracted
  text only: never the original bytes and never the store's path. Calendar and
  mail serve one small read shape each: never a connector id, never a link,
  never an attachment, and never a source the owner hid from apps. **Keys have
  no door at all**, and a test checks that no route reaches them.
- **Projects answer while the vault is locked**; every other tool answers
  `locked`. A revoked token fails on the next Projects call, locked or not.
  Projects writes change only Horus's own data, never a file on disk.
- The door never returns a file path.
- The log records what was asked and how much came back, never the content.
