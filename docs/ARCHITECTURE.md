# Horus — Architecture Plan

Status: revision 2 (lead review applied; changes listed in section 14). Scope: the desktop app (frontend, backend, database). The MCP connectors are a separate workstream; this plan only fixes the contract they must meet (section 9).

## 1. What Horus is

A local-first, encrypted desktop workspace with three sections:

- **Life** — nested pages with a block editor and slash commands.
- **Projects** — project folders shown as an interactive graph, with each project's file tree as a subgraph.
- **Organizer** — a calendar fed by manual events and by external sources (Vklass or Google Calendar, Google Sheets) through local MCP connectors.

Guiding principles:

1. **Local-first.** Everything works offline. No account, no Horus server.
2. **Encrypted by default.** Nothing Horus writes to disk is readable without the passphrase.
3. **The backend owns the truth.** The UI is a view; keys, files and the database are only touched by Rust.
4. **Sync-ready from day one.** The data model is built so P2P sync can be added without a migration.
5. **English-only UI** for now.

## 2. Security model

### The five features and the door

Horus is the database of the owner's life, and other apps read from it through a
door the owner controls. That is five features, and one door:

| Feature | Encrypted | Other apps | In Horus |
|---|---|---|---|
| **Life** (pages and collections) | Yes | Read and search while unlocked. Writes go to an **Inbox** | Shown and edited. Export as Markdown |
| **Keys** (passwords, API keys) | Yes | **Never** | Shown and edited only here |
| **Projects** | **No** | Read and write, **even while the vault is locked** | Graph, project page and file preview |
| **Calendar** | Yes | Read while unlocked | One merged view of every source |
| **Documents** | Yes | Read extracted text while unlocked | Preview only |

The door is **one core with two transports**: an MCP server (a small helper
binary an MCP client launches over stdio) and a local HTTP API on `127.0.0.1`. A
single tool registry in `horus-core::door` describes every tool; both transports
are generated from it, so there is no tool-specific code in either. The contract
is `docs/API.md`.

Rules the door keeps, checked in Rust rather than left to each tool:

- **Apps are paired with a token**, shown once and stored only as its SHA-256
  hash, compared in constant time. A revoked token fails at once.
- **Every request re-reads the lock.** A locked vault refuses every Life,
  Keys, Calendar and Documents request; the helper says so in one readable
  sentence. **Projects are the exception** (decision
  [0004](decisions/0004-projects-outside-the-vault.md)): its tools answer while
  the vault is locked, from `projects.db`, and only for apps that hold a
  Projects scope.
- **Scopes and Private apply to every result.** Private pages, and their
  subpages, are hidden from every app whatever its scopes. Handlers funnel
  results through the context, so a tool cannot forget.
- **Everything is logged** (app, time, tool, item count, result code — never the
  content), and the log lives encrypted in the vault.
- **Keys have no route at all**, and a test proves it.

### What is protected

| Asset | Protected against | How |
|---|---|---|
| Vault database and attachments | Someone who steals the disk or copies the files | SQLCipher + per-file encryption, key derived from the passphrase |
| Sync traffic (later) | Someone watching or tampering with the network | End-to-end encryption between paired devices |
| Passphrase | Offline guessing | Argon2id with high memory cost |

### What is not protected (stated openly in the app's docs)

- Malware or a keylogger on an unlocked device.
- Someone with access to the machine while the vault is unlocked.
- Project folders themselves: Horus indexes them, but the source files stay where they are, unencrypted. **Projects are not encrypted at all**: the project record, its folder path, plain project notes, tags, links, tours and the Projects access log live in a plain `projects.db` next to the vault (decision 0004). Life pages that were used as project notes stay encrypted in the vault.
- Vault file size and modification times.
- Data fetched from Google or Vklass is already known to those services.

### Key hierarchy

```
passphrase ──Argon2id(salt)──► KEK ──unwraps──► DEK (random 256-bit)
recovery key (256 random bits) ──HKDF──unwraps──► DEK (same key, second wrapping)

DEK ──HKDF──► database key      (SQLCipher, passed as a raw key)
          └─► attachment key    (XChaCha20-Poly1305, one random nonce per file)
```

- The DEK is random and never changes; the passphrase only wraps it. Changing the passphrase rewraps one small value instead of re-encrypting the vault.
- Both wrapped copies, the salt and the Argon2 parameters live in a small plaintext header file next to the database. It contains nothing secret.
- SQLCipher receives the raw key, so its slower built-in key derivation is skipped and Argon2id is the only password-hardening step.
- The recovery key is shown once at vault creation and never stored. It is written as 14 groups of four characters (Crockford base32 with a checksum, so a typo is reported as a typo), not as 24 dictionary words: same strength, no word list to ship. A new one can be issued with the passphrase, which invalidates the old one.

### Runtime rules

- Keys exist only in Rust memory, in types that are zeroed on drop. They never cross into the webview.
- Auto-lock on idle timeout, on system suspend and on screen lock. Locking closes the vault database and drops the keys. The door stays up only if a mirrored app holds a Projects scope, and then only Projects tools answer; every other capability is dropped.
- No OS keychain unlock by default; it can be an opt-in later.
- Use audited libraries only (RustCrypto, SQLCipher). No hand-written cryptography.
- **Locking wipes the webview.** On lock the window is reloaded to the unlock screen, which discards the editor, the query cache and every decrypted value held in JavaScript. Decrypted content is never written to localStorage, IndexedDB or any other webview storage.
- **The passphrase passes through the webview once.** It is sent straight to Rust on submit, never kept in component state after that, and never logged. The recovery key is the one exception while it is being displayed to be written down.
- **No plaintext side files.** SQLite temporary storage is kept in memory, the write-ahead log is encrypted by SQLCipher, and attachments are decrypted in memory and streamed to the webview through a custom protocol, never written to a temporary file.
- **Deleted means deleted.** Trash is emptied after 30 days: content is removed for real and only an empty tombstone row stays so the deletion can still sync. `secure_delete` is on so freed pages are overwritten.
- The header file is bound to the wrapped keys as authenticated data and carries a format version, so a tampered or mismatched header fails loudly at unlock.

## 3. System architecture

```mermaid
flowchart TB
  subgraph Webview["Webview — React/TypeScript (untrusted)"]
    UI[Life / Projects / Organizer UI]
  end
  subgraph Rust["Tauri core — Rust (trusted)"]
    CMD[Commands: thin IPC layer]
    CORE[Core: pages, projects, events, search]
    VAULT[Vault: keys, lock state]
    STORE[Store: SQLCipher + migrations]
    CONN[Connector host: MCP client]
    SYNC[Sync engine — later]
  end
  MCP[Local MCP servers: Vklass, Google Calendar, Sheets]
  DISK[(vault.db + attachments + header)]
  PEER[Paired device — later]

  UI -- typed commands / events --> CMD --> CORE
  CORE --> STORE --> DISK
  CORE --> VAULT
  CORE --> CONN -- stdio --> MCP
  CORE --> SYNC -. encrypted P2P .-> PEER
```

Trust boundaries:

- **Webview ↔ Rust.** The webview is treated as untrusted. It can only call an explicit list of commands, and every command validates its input.
- **Rust ↔ MCP servers.** Connectors are separate processes. They never receive vault keys and their output is validated against the contract before it is stored.
- **Device ↔ device** (later). Only paired devices, mutually authenticated.

## 4. Repository layout

```
apps/desktop/
  src/                 React app
  src-tauri/           Tauri shell: commands, window setup, capabilities
crates/
  horus-core/          everything that is not Tauri, as modules:
    vault/             key derivation, wrapping, lock state, attachment crypto
    store/             SQLCipher connection, migrations, queries
    domain/            pages, links, projects, events, search
    connectors/        MCP client, connector lifecycle, event validation
connectors/            the MCP servers themselves (colleague's workstream)
docs/                  this plan, threat model, decision records
```

One core crate, not four. `horus-core` does not depend on Tauri, which keeps it testable on its own and reusable when a mobile app is added. Module boundaries are enforced by visibility; a module is promoted to its own crate only when compile times or reuse demand it.

Branches: `feature/frontend`, `feature/backend`, `feature/database`, `feature/mcp`, merged into `main` by pull request. Most features touch all three of the first layers, so merge to `main` at least weekly to stop them drifting apart.

## 5. Data model

### Rules that apply to every synced table

- Primary key is a UUIDv7 generated on the device. No autoincrement.
- Each row carries a hybrid logical clock timestamp (`hlc`) and the ID of the device that last wrote it. Conflicts resolve per field, last writer wins.
- Deletes are soft (`deleted_at`), so a deletion can travel to other devices.
- Sibling order uses fractional index strings, so reordering changes one row.
- The device gets its ID and signing key pair when the vault is created, not when sync arrives, so every row written from day one already names its author.
- **Imported events get deterministic IDs** (UUIDv5 of source ID + external ID). Two devices that import the same exam independently produce the same row, so sync never duplicates it.

### Page content is a CRDT document

Each page's body is one Yjs document, stored as binary. Tiptap edits it directly through its collaboration extension, and the Rust side handles it with `yrs`, the Rust port of Yjs.

This is the most important decision in the plan: text merges cleanly when two devices edit the same page offline, and adding sync later means exchanging Yjs updates rather than redesigning storage. The cost is that page text is not directly queryable, so links and search are derived tables rebuilt from the document on save.

Details that keep this safe:

- **Derivation happens in Rust**, by reading the document with `yrs`. The webview is never the source of the search text or links, because once sync exists, updates arrive for pages that are not open in any window.
- **Compaction:** updates are appended as they arrive and folded into `page_docs` when a page closes or after 200 updates, whichever comes first. `page_updates` is the one exception to soft deletes: compacted rows are removed for real, because their content now lives in `page_docs`. Sync must never rely on tombstones in this table.
- **Editor schema version** is stored per page. Node types the current app does not know are preserved untouched, so an older app never destroys content written by a newer one.

### Tables

Synced:

| Table | Purpose | Key fields |
|---|---|---|
| `pages` | Page tree for Life and for project notes | `parent_id`, `title`, `icon`, `position`, `project_id` |
| `page_docs` | Compacted Yjs state per page | `page_id`, `state` |
| `page_updates` | Append-only Yjs updates since last compaction | `page_id`, `update`, `seq` |
| `projects` | A project, independent of where its folder is | `name`, `description`, `color` |
| `tags`, `page_tags`, `project_tags` | Tagging | — |
| `links` | Hand-made connections between any two items: pages, projects and events | `source_kind/id`, `target_kind/id` |
| `events` | Calendar events, manual or imported | see section 9 |
| `sources` | Configured external sources | `kind`, `name`, `config`, `last_sync_at`, `status` |
| `attachments` | Metadata for encrypted files | `page_id`, `file_name`, `mime`, `size` |
| `devices` | Paired devices (later) | `name`, `public_key` |

Local to one device, never synced:

| Table | Purpose |
|---|---|
| `project_locations` | Folder path of each project on this machine |
| `fs_nodes` | Indexed file tree of each project (rebuilt by scanning) |
| `page_links` | Links extracted from page documents, for backlinks and the graph |
| `search_index` | FTS5 full-text index over page titles and text |
| `settings`, `schema_migrations` | Device preferences and schema version |

Notes:

- The search index lives inside the SQLCipher database, so it is encrypted too.
- Every block in a page gets a stable ID attribute, so block-level links are possible later.
- Migrations are numbered, forward-only SQL files applied at unlock, with a backup copy of the vault taken before each one.

### Projects in a plain store

Projects are the one unencrypted part of Horus (decision
[0004](decisions/0004-projects-outside-the-vault.md)). `projects.db`, a plain
SQLite database with WAL and its own migrations list, holds the project record,
its device-local folder path, plain project notes, tags and links between
project nodes, tours and their steps, pending agent tours, agent activity and
the Projects access log. A one-time move at the first unlock copies the old
`projects` and `project_folders` rows out of the vault, converts old "Tour …"
Life notes into tour rows, verifies the copy and then removes the project rows
from the vault. The Life pages themselves stay in the vault and are shown by
the Projects screens only while unlocked. Backups include both databases.

## 6. Backend design (Rust)

- **Commands are thin.** A command parses input, calls a function in `core`, and maps the result. No business logic in the Tauri layer.
- **One typed error enum** per crate, converted to a serialisable error with a stable code for the UI. No panics on user-reachable paths.
- **Generated TypeScript bindings** for commands and types (tauri-specta), so the frontend cannot call a command with the wrong shape.
- **State.** A single app state holds the lock status. While locked, every data command returns a `Locked` error; there is no database handle to misuse.
- **Database access.** `rusqlite` with bundled SQLCipher, one writer connection on a dedicated thread plus a small read pool, WAL mode, foreign keys on.
- **Changes are pushed, not polled.** After a write, the backend emits an event naming what changed; the frontend invalidates the matching cached queries.
- **Long work off the main thread.** Folder scanning, index rebuilds and connector calls run as background tasks that report progress through events and can be cancelled.
- **File watching.** Project folders are watched with debouncing, respecting `.gitignore` and skipping heavy folders such as `node_modules` and `target`. Symlinks are not followed, and indexing stops with a visible warning at 50,000 entries per project.
- **Automatic backups.** An encrypted vault that corrupts is a total loss, so Horus keeps rotating encrypted snapshots (daily for a week, weekly for a month) in a backup folder the user can point at another disk. Snapshots use the same key, are taken with SQLite's online backup, and are verified by opening them. Restore is a menu action.
- **Performance budgets.** Unlock under 1 second on a mid-range laptop (Argon2 parameters calibrated at vault creation, never below the OWASP minimum), page open under 100 ms, keystroke-to-screen never blocked by a save.

### Tauri hardening

- Strict content security policy: no remote scripts, no inline scripts, no remote content loaded in the app window.
- Capabilities grant the main window only the commands it needs. No shell, no general file-system plugin; all file access goes through Rust commands that check paths against known project roots.
- External links open in the system browser, never inside the app.
- Developer tools disabled in release builds.
- Signed updates when an updater is added.

## 7. Frontend design (React/TypeScript)

| Concern | Choice | Reason |
|---|---|---|
| Build | Vite, TypeScript strict | Standard for Tauri |
| Routing | TanStack Router | Typed routes for the three sections and page IDs |
| Backend data | TanStack Query over IPC | Caching and invalidation driven by backend events |
| UI-only state | Zustand | Sidebar, panels, selection; kept small |
| Components | shadcn/ui + Tailwind | Owned components, consistent design tokens |
| Editor | Tiptap + Yjs | Block editing, slash commands, CRDT-backed |
| Command palette | cmdk | Global search and actions on one shortcut |
| Graph | Own canvas renderer and force layout for now (`features/projects/Graph.tsx`); Sigma.js + graphology when graphs outgrow it | The first version draws a few hundred nodes, which a 2D canvas handles with no dependency. WebGL and a layout worker are the upgrade once a graph reaches thousands of nodes |
| Calendar | FullCalendar | Month, week and day views without building them |

Structure is by feature, not by file type:

```
src/
  app/          routes, providers, layout shell
  features/
    vault/      create, unlock, lock, recovery
    life/       page tree, editor, slash menu
    projects/   graph, project detail, file tree
    organizer/  calendar, sources, event detail
    search/     command palette
  components/   shared UI
  lib/          IPC client (generated bindings), query keys, utilities
```

Rules:

- Components never call `invoke` directly; they use hooks from `lib` that wrap the generated bindings.
- Editor saves are debounced Yjs updates sent to Rust; the editor never holds the only copy of unsaved text for more than a moment.
- Heavy views (graph, calendar, editor) are loaded lazily per route.
- Keyboard-first: every action reachable from the command palette; visible focus states and proper labels throughout.
- Light and dark themes from the same tokens.

## 8. Features

### One graph, not three apps

The three sections share one link graph. An exam event can link to its revision notes; an IA deadline can link to the project that holds the work; a page can mention an event. The workspace graph therefore shows pages, projects and events together, and every item has the same backlinks panel. This is what makes Horus more than three tools in one window.

### Today (home screen)

The first screen after unlock: today's schedule, the next deadlines, recently edited pages, and a quick-capture box that drops a note into an inbox page. It arrives with the Organizer; before that, the home screen shows recent pages and quick capture only.

### Vault

Create vault (passphrase with strength meter, then recovery key with a confirmation step), unlock, lock, change passphrase, recover with the recovery key, restore a backup, export everything to Markdown.

### Life

- Sidebar page tree with nesting, drag to reorder, favourites, trash with restore.
- Block types for v0.1: paragraph, headings, bullet, numbered and to-do lists, quote, code, divider, callout, image.
- Slash menu to insert blocks; `[[` to link a page; Markdown shortcuts while typing.
- Backlinks panel on each page.
- Later: tables, databases, templates, custom slash commands.

### Projects

- Add a project by choosing a folder. The project is a vault record; the folder path is stored per device.
- **Workspace graph:** nodes are projects and pages; edges are hand-made links and shared tags. Filter by tag, search, focus on a node's neighbours.
- **Project view:** the project's file tree as a subgraph, plus its notes and links. Clicking a file opens it in the system's default editor. Folders start collapsed and expand on click, so a project with thousands of files opens as a handful of nodes.
- Later: code-level analysis (imports and calls) as an optional layer.

### Organizer

- Calendar with month, week and day views; manual events with a type (class, exam, deadline, personal).
- Sources panel: add, enable, disable, sync now, see last sync and errors.
- Imported events are read-only and show their source; local notes can be attached to them.
- Upcoming-deadlines list, reused later as a widget on a home screen.

## 9. Connector contract (what the MCP workstream must deliver)

Horus runs each connector as a local MCP server over stdio and calls it on a schedule. The contract lives with the connectors: `connectors/CONTRACT.md` in words, `connectors/src/contract.ts` as the exact definition. `pnpm check <name>` in `connectors/` plays the role of Horus against a connector, and `connectors/src/mock/` is a fake connector that the Organizer is built and tested against.

Calls, in order: `describe` (identity and the fields the user fills in), `configure` (the values for those fields), `check_auth`, `list_events(from, to)`, and optionally `list_notifications(since)`, `list_messages(since, cursor?)` and `list_courses()`.

Rules:

- Sync is a full replace inside the window the connector reports as `covered`, not the window Horus asked for: a source with a short range (Vklass reaches 31 days ahead) must not cause older or later events to be deleted.
- All-day events carry dates; timed events carry date-times with an offset.
- Connector secrets (links, tokens) are stored in the vault and handed to the connector through `configure` after it starts, never through environment variables or command-line arguments, which other processes can read. Browser sessions are the exception: they are bearer tokens kept on disk in a private folder outside the vault and backups — Vklass under the data folder, the Google profile in its own `.session/` — and deleted at sign-out.
- Horus owns the Google sign-in and passes Google connectors a short-lived access token. (Superseded for the browser-based Google connector by `docs/decisions/0009-google-browser-connector.md`: it signs in manually and reuses a persistent Camoufox profile instead.)
- Only connectors shipped with Horus run in the first releases. A connector is code running with the user's privileges, so third-party connectors wait until there is a permission and signing story.
- A connector failure never blocks the app; the source shows an error state and the last good data stays.
- Inbox data uses per-channel sync state, so a failed inbox poll does not mark the schedule as failed.
- The Connector screen can call a read-only allowlist of connector tools for debugging; it never logs or persists secrets.

Which sources are used and why is recorded in `docs/decisions/0001-connector-sources.md`.
The first Vklass slice temporarily deviates on persistent processes and local
connector state; see `docs/decisions/0008-vklass-connector.md`.
The Google connector also deviates: manual sign-in, a persistent browser
profile, and no OAuth/API token; see
`docs/decisions/0009-google-browser-connector.md`.
Connector secrets and the off-by-default Experimental switch, the Setup panel
and one-click setup are recorded in
`docs/decisions/0010-connector-secrets-and-experimental-gate.md`.

## 10. Sync (after the single-device app works)

- **Transport:** direct device-to-device connections with Iroh, encrypted and authenticated by device keys, working on the same network or across the internet.
- **Pairing:** the new device scans a QR code or types a short code from an unlocked device; the DEK is transferred over that authenticated channel.
- **Page content:** exchange Yjs state vectors, then send the missing updates.
- **Structured rows:** exchange rows changed since the last known clock value; merge per field by HLC.
- **Attachments:** fetched on demand, already encrypted.
- **What is fixed now and what is not:** only the invariants in section 5 are binding today. The wire protocol is decided in a decision record at the start of M6, after a spike that syncs two real vaults.
- **Limit to accept:** both devices must be online at the same time. A self-hosted relay holding only encrypted data is the upgrade path if that becomes annoying.

## 11. Quality practices

- **Rust:** `clippy` with warnings as errors, `rustfmt`, unit tests in every crate, property tests for crypto round-trips and for merge behaviour, `cargo audit` and `cargo deny` for dependencies.
- **Frontend:** ESLint, Prettier, Vitest for logic and hooks, component tests for the editor and slash menu.
- **End to end:** a small suite driving the real app: create vault, write a page, lock, unlock, verify.
- **Security checks as tests:** the vault file contains no plaintext from a known page; a wrong passphrase fails cleanly; a locked app answers no data command.
- **CI:** GitHub Actions on Linux for every pull request from M0; macOS and Windows are added at M7, or earlier if a team member develops on one. `main` is protected.
- **Decision records:** one short file in `docs/decisions/` whenever an architectural choice is made or reversed.
- **No telemetry.** Crash reports, if ever added, are opt-in and local-first.

## 12. Roadmap

| Milestone | Delivers | Done when |
|---|---|---|
| M0 Tracer bullet | Tauri app, `horus-core`, CI, typed bindings, and one thin path through every risky technology: create a vault with a passphrase, open SQLCipher with the derived key, edit one page in Tiptap + Yjs, save it, lock, unlock, read it back | The round trip works and a test proves the vault file holds no plaintext |
| M1 Vault | Recovery phrase, change passphrase, auto-lock, webview wipe on lock, migrations, automatic backups | Recovery and restore both work; a locked app answers no data command |
| M2 Life editor | Page tree, full block set, slash menu, autosave, trash, quick capture | You write your daily notes in Horus |
| M3 Find and connect | Page links, backlinks, full-text search, command palette, Markdown export | Any page reachable in two keystrokes |
| M4 Projects | Add folders, file indexing and watching, workspace graph, project view | Your real projects folder renders smoothly |
| M5 Organizer | Calendar, manual events, sources panel, connector host, mock connector | Real connectors plug in without backend changes |
| M6 Sync | Pairing, Iroh transport, Yjs and row sync | Two desktops converge after offline edits on both |
| M7 Release | Installers, signed updates, written threat model, external review of the crypto design | Someone outside the team can install and use it |

M0 to M3 depend on nobody else. M5 needs only the contract in section 9, not a working connector.

## 13. Open questions

1. Resolved in `docs/decisions/0001-connector-sources.md`: Vklass is read through its calendar subscription link. The first slice instead uses a signed-in scraper; see `docs/decisions/0008-vklass-connector.md`.
2. Resolved there too: Horus owns the Google sign-in.
3. Attachment size limits and whether large files are synced or stay on one device.
4. Whether project notes sync when the project folder exists on only one device. Recommended: yes, notes sync; the file tree shows as unavailable.

### Built so far, and what M1 still lacks

Built: recovery key, change passphrase, recover with a new passphrase, auto-lock on idle (a timer in the webview), webview wipe on lock, daily backups with the newest 7 kept, restore from the unlock screen, and a "close anyway" choice when a save fails on exit.

Still open from the plan:

- Auto-lock on system suspend and screen lock, and enforcing the idle timer in Rust (the webview is the untrusted side).
- Backups on another disk, weekly snapshots kept for a month, and a backup taken before each migration.
- A passphrase strength meter.

## 14. Revision log

Revision 2, after lead review of the first draft:

| Flaw in revision 1 | Change |
|---|---|
| M0 was an empty shell, so the riskiest combination (SQLCipher + Yjs + Tiptap + Tauri IPC) was first tested at M2 | M0 is now a tracer bullet through all of them |
| No backups: one corrupted file would lose everything | Rotating, verified, encrypted snapshots |
| Decrypted content could outlive a lock inside the webview | Lock reloads the window; no webview storage for content |
| Four crates before any code existed | One `horus-core` crate with modules |
| Soft deletes kept "deleted" notes forever | Real purge after 30 days, tombstone only |
| Two devices importing the same event would duplicate it | Deterministic IDs for imported events |
| Device identity only appeared with sync | Created with the vault |
| Search text and links were derived by the webview | Derived in Rust from the document |
| Connector secrets passed where other processes could read them | Passed over stdio; bundled connectors only |
| Attachments, temp files and header integrity unspecified | Custom protocol, in-memory temp storage, authenticated header |
| The three sections were siloed | One link graph across pages, projects and events, plus a Today screen |
| Large projects would flood the graph and the indexer | Collapsed folders, entry cap, no symlink following |
| Sync protocol specified in detail years early | Only invariants fixed now; protocol decided by a spike at M6 |
| CI on three operating systems from day one | Linux first |
