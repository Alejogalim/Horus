# Horus roadmap

What is left to build, organised by feature. Last updated 26 November 2026: Milestones 0 and 1 are done; the plan was reworked around the five-feature map and the decision that Horus is the database of my life that other apps read (`docs/decisions/0002-horus-as-life-database.md`).

**The vision:** Horus compiles everything about my life into one local place, and my other projects (apps, agents, a future RAG) read from it through a door I control. It has five features: **Life, Projects, Keys, Calendar, Documents**.

## How to use this plan

- Each **feature** is a milestone, split into **parts** (a sub-feature), split into **slices**.
- **Slices are vertical.** Each one goes through every layer it needs (database migration → Rust domain → Tauri command and its permission → React UI → MCP/HTTP for other apps) and ends in something you can open and check. No slice is "backend only" or "UI only" unless it says why.
- The **Layers** column shows what a slice touches: **DB** migration or store, **Core** Rust domain in `horus-core`, **Cmd** Tauri command and permission, **UI** React, **Door** MCP tool and HTTP endpoint for other apps, **Conn** a connector in `connectors/`.
- Size: **S** an hour or two, **M** half a day to a day, **L** a few days. Anything bigger is split.
- A slice is done when the usual checks pass (`cargo fmt`, `clippy`, `cargo test`, `pnpm typecheck`, `lint`, `test`, `build`) and you have tried it in the app (or, for the door, from Claude Code or `curl`).
- Rules from `docs/ARCHITECTURE.md` still apply: English only, no inline `<style>`, the webview never sends file paths, every new command gets exactly one permission.
- **Idea** marks a suggestion. **Check** marks a slice that needs an answer from you before it starts.

## The feature map

| Feature | Encrypted | Other apps | In Horus |
|---|---|---|---|
| **Life** (pages and collections) | Yes | Read and search while unlocked. Writes go to an **Inbox** | Shown and edited. Export as Markdown |
| **Keys** (passwords, API keys) | Yes | **Never** | Shown and edited only here |
| **Projects** | **No**, so agents can read and write quickly | Read and write, **even while the vault is locked** | Graph, project page and file preview |
| **Calendar** | Yes | Read while unlocked | One merged view of every source |
| **Documents** (PDF, Word…) | Yes | Read extracted text while unlocked | Preview only. Edit in an outside app until the Horus suite exists |

## Decisions already made

| Question | Answer |
|---|---|
| What Horus is for | **The database of my life**; my other projects read from it (decision 0002) |
| Name of the secrets section | **Keys**. "Vault" keeps meaning the encrypted database (unlock, recovery key, backups) |
| How apps get in | **MCP server and local HTTP API**, one core behind both. Paired with a token, scoped, logged |
| When apps can read | **Only while unlocked**, except **Projects**, which is unencrypted and readable whenever Horus runs |
| Apps writing | Life: **into an Inbox** I review. Projects: directly (notes, tags, links) |
| Keys and apps | **No door at all.** A test checks that no route reaches Keys |
| Data leaving the computer | **Local by default**; a cloud switch per app; **Private** items never leave |
| Structure of life data | **Collections with typed fields**; each entry is also a page. Events are a collection |
| Semantic search | **Horus computes embeddings locally**, stored encrypted |
| Projects | Already built screens stay. New work goes into the **graph and the door**, not more screens |
| Documents | Originals stored encrypted, previewed, exported as the original file. **No format conversion** |
| Vklass | Calendar link polled often with **change detection in Horus**. Never log in to Vklass. Email and phone-push routes only after checks with the school (`docs/research/vklass.md`) |
| Calendar library | **Schedule-X** (MIT, small, no injected styles). Hand-built grid as fallback |
| Reminders | **Only while Horus is running**. No background service |
| Audience | **Me first**, maybe public later |
| Order | **Life with the door → Projects → Keys → Calendar → Documents** |

## Where things stand

| Area | State |
|---|---|
| Vault | Done: encryption, recovery key, passphrase change and strength meter, idle lock in Rust, lock on sleep and screen lock, daily backups with a second folder, retention and verification, restore; threat model in `docs/THREAT_MODEL.md` |
| Life | Done: editor, slash menu, nested pages, links and backlinks, search, tables, pictures, Markdown export, trash |
| Projects | Done (Feature 2): a plain `projects.db` (notes, tags, links, tours, activity), the door answers `list_projects`, `get_project` and `project_graph` **while locked**, agents write notes, tags, links, tour steps and draft tours, activity marks in the graph, a cross-project map, and tours written by agents |
| Life and the door | Done (Feature 1): MCP and HTTP door with pairing, scopes, Private and a log; Inbox; Markdown export and import; collections; search by meaning; tags, drag to reorder, daily note, quick capture, math, icons, templates |
| Keys | Done (Feature 3): reveal, copy and clear, generator, label search, opt-in leak check, no door |
| Documents | Done (Feature 5), plus the first suite slice: encrypted chunked file store, previews (PDF, DOCX/ODT, images, spreadsheets), export of the identical original, versions, open in any editor with automatic save-back, folders, tags, Private, search by words and meaning, the door with extracted text only, and Markdown files editing inside Horus versioned through the encrypted store |
| Calendar | Partly done (Feature 4): own events and a merged calendar, Vklass and Google browser connectors, the door's `list_events` and `list_mail`, source secrets in Keys, the Experimental switch, one-click setup, change detection with a "What changed" list (4.8), reminders with an on-start change summary (4.9), close-to-tray (4.10), week/month views with per-source colour and filter (4.14), and event-page links (4.15). The week/month view, the tray and the merged list need a look in the running app. The Sheets connector and Google Calendar/Contacts are not built |
| Release | Started (Feature 6): a local install script for this computer (plan 07) and tag-triggered CI installers for Linux and Windows (plan 08). Auto-update with a signing key and a Settings screen are not built |

Done before this plan: Milestone 0 (close v0.3: selection box, v0.3 merge, picture drop, calm unlock screen, background indexing) and Milestone 1 (Projects 1.1–1.18). See git history for details.

---

## Feature 1: Life, readable by your other apps

Goal: your other apps and agents can search and read Life and drop new notes into an Inbox, while Life stays encrypted and fully editable in Horus.

### 1A. The door, proven on one question

| # | Slice | Layers | You will see | Size |
|---|---|---|---|---|
| 1.1 | **Data contract v1 and design docs.** `docs/API.md` (resources, JSON shapes, errors, versioning, like the connector contract) and the feature map in `docs/ARCHITECTURE.md`. Written for the slices below and grown with them. | docs | A document your other projects can code against | S |
| 1.2 | **First question from Claude Code.** `apps` table (name, token hash, scopes, cloud switch), a "Connected apps" screen to pair an app (token shown once, with the `claude mcp add` line), a small `horus-mcp` helper binary that MCP clients launch over stdio and that talks to the running Horus over a local socket, and one tool: `search(query)` on the existing index. Locked vault refuses. | DB Core Cmd UI Door | Claude Code answers "what did I write about Chem?" from your vault | L |
| 1.3 | **Pages as Markdown.** Page-to-Markdown in Rust on the Yjs document (`yrs`), matching `lib/markdown.ts`, with a test comparing the two. Tool `get_page(id)`. | Core Door | Claude quotes a whole page with headings, lists and tables | M |
| 1.4 | **Browse the tree.** Tools `list_pages(parent?)` and `page_links(id)` (links, backlinks, tags). | Core Door | An agent walks your notes like a folder | S |
| 1.5 | **Local HTTP API.** `127.0.0.1` only, `/v1/…` endpoints for the same three questions, same tokens and checks, rate-limited, off until an app is paired. | Core Door | `curl` your own notes with a token | M |
| 1.6 | **Access log and revoke.** Every request recorded in the vault (app, time, resource kind, count). A log per app on the Connected apps screen, a Revoke button, cloud-allowed apps highlighted. | DB Core Cmd UI | You see exactly what Claude read today, and can cut it off | M |
| 1.7 | **Scopes and Private.** Per app: which sections, tags and page subtrees it may read. A Private mark on any page or subtree (a lock icon) hides it from every app. Checked in Rust for every request. | DB Core Cmd UI Door | Your journal stays invisible to Claude | M |

### 1B. Writes go to the Inbox

| # | Slice | Layers | You will see | Size |
|---|---|---|---|---|
| 1.8 | **Inbox and `add_to_inbox`.** A pinned Inbox page. Apps with the inbox scope add Markdown notes; each becomes a real page under Inbox, marked with the app's name. | Core Cmd UI Door | Ask Claude to "save a summary to Horus" and it waits in the Inbox | M |
| 1.9 | **Review the Inbox.** Keep (file it under a page you pick) or Discard; a count next to Inbox in the sidebar. | Cmd UI | A small "3" next to Inbox; one click files a note | S |
| 1.10 | **Idea: suggested edits.** `suggest_edit(page, markdown)` lands in the Inbox as a difference, applied only if you accept. | Core UI Door | Agents propose changes without touching your pages | M |

### 1C. Markdown out and in

| # | Slice | Layers | You will see | Size |
|---|---|---|---|---|
| 1.11 | **Export a page tree or everything** as Markdown files with pictures (and CSV for collections once 1D exists), using the Rust conversion from 1.3. | Core Cmd UI | A readable copy of all of Life in a normal folder | M |
| 1.12 | **Obsidian / Markdown import.** A folder of `.md` files becomes pages, `[[links]]` become page links. | Core Cmd UI | Your old notes inside Horus | M |

### 1D. Collections

Structured life data (tasks, people, books, expenses, journal) that is pleasant in Horus and has a schema other apps can rely on. Each slice ships the UI and the door together.

| # | Slice | Layers | You will see | Size |
|---|---|---|---|---|
| 1.13 | **A first collection as a table.** `collections`, `fields` (text, number, date, checkbox, select, multi-select, link to entry, URL) and `entry_values`; an entry is a page with fields shown above its text. A table view with + New entry and editable cells. Tool `list_entries(collection)`. | DB Core Cmd UI Door | Your first "Books" table, readable by Claude | L |
| 1.14 | **Filters, sorting, saved views.** | Core UI Door | "To read" and "Done this year" | M |
| 1.15 | **Built-in collections.** Tasks, People, Journal, Reading, Expenses, ready to use; Journal, People and Money start Private. | DB Core UI | Useful from the first minute | M |
| 1.16 | **Relations** (link-to-entry shown both ways) and **board view** grouped by a select field. | Core UI Door | A task board; a person shows their meetings | M |
| 1.17 | **CSV import** into a new or existing collection, with a preview. | Core Cmd UI | A reading list in seconds | M |

### 1E. Search by meaning

| # | Slice | Layers | You will see | Size |
|---|---|---|---|---|
| 1.18 | **Embeddings spike, then build.** Choose a small local model (ONNX inside Horus, or Ollama), embed pages and entries in chunks, store vectors encrypted, refresh like the search index. | Core | (measured: speed and size on your laptop) | L |
| 1.19 | **Semantic search** in Ctrl+K ("by meaning") and as `semantic_search` through the door. Private content never served to apps that cannot see it. | Core UI Door | Find a note by what it means | M |
| 1.20 | **Idea: change feed.** "What changed since X" so a RAG updates cheaply. | Core Door | Your apps stay current | M |

### 1F. Life polish

| # | Slice | Layers | You will see | Size |
|---|---|---|---|---|
| 1.21 | **Tags view** and **drag to reorder and nest pages**. | Core Cmd UI | Browse by topic, organise by dragging | M |
| 1.22 | **Daily note** (Ctrl+D, a Private Journal entry) and **quick capture** (Ctrl+Shift+Space, lands in the Inbox). | Core UI | A diary page a day; ideas in two seconds | S |
| 1.23 | **Idea: math, page icons, templates.** | UI | IB Maths notes that look right | M each |

---

## Feature 2: Projects, a map your agents can read

Goal: projects are plain data that agents read and update all the time, and the graph makes a project understandable at a glance, for you and for them.

### 2A. Out of the encrypted vault

| # | Slice | Layers | You will see | Size |
|---|---|---|---|---|
| 2.1 | **Plain project store.** Projects, their links, tags and tours move from the vault into an unencrypted `projects.db` in the data folder (plain SQLite, WAL). A one-time migration at the first unlock after the update removes the old rows. The Projects screens read the new store. Backups include it. | DB Core Cmd UI | Projects look the same; `sqlite3 projects.db` opens without a passphrase | M |
| 2.2 | **Check: project notes.** Today notes about a project are encrypted Life pages. Decide: (a) they stay in Life, readable only while unlocked, or (b) new project notes are plain Markdown in `projects.db` that agents write freely. The plan assumes (b), with existing notes left in Life. | — | — | — |

### 2B. Projects through the door

| # | Slice | Layers | You will see | Size |
|---|---|---|---|---|
| 2.3 | **Answer while locked.** Horus serves the door whenever it runs; Projects tools answer while locked, everything else still refuses. Tools `list_projects` and `get_project(id)`: README excerpt, languages, size, branch, recent commits (the data the cards already show). | Core Door | With the vault locked, Claude still answers "what are my projects and what are they written in?" | M |
| 2.4 | **The graph as data.** `project_graph(id, depth?)` returns the nodes and edges the Map draws (folders, files, notes, links, tags, tours). | Core Door | An agent gets a project's structure in one call | S |
| 2.5 | **Agents write back.** `add_project_note`, `tag`, `link`, `add_tour_step`, with a write scope. Changes appear live in the graph and are logged. | Core Door UI | Ask Claude to note "auth lives in session.rs" and it pops into the graph | M |

### 2C. Graph for understanding

| # | Slice | Layers | You will see | Size |
|---|---|---|---|---|
| 2.6 | **Agent activity in the graph.** Nodes touched by an agent in the last day get a subtle mark; the side panel lists what each app added. | Core UI | See what your agents learned about a project | S |
| 2.7 | **Idea: cross-project map.** One graph of all projects, linked by shared tags, notes and Life pages. | Core UI | How your projects relate | M |
| 2.8 | **Idea: tours written by agents.** An agent drafts a guided tour of a project into the Inbox; you accept it. | Door UI | A walkthrough you did not have to write | M |

---

## Feature 3: Keys

Goal: a separate section for passwords, API keys and secure notes. Only visible and editable inside Horus; nothing outside can ever read it.

| # | Slice | Layers | You will see | Size |
|---|---|---|---|---|
| 3.1 | **Add and reveal a password.** `keys` table (name, kind, username, url, secret, notes), commands with one permission each, a Keys section in the sidebar with a list and a detail view, secret hidden until Reveal. A test proves no door route reaches Keys. | DB Core Cmd UI | Save your Wi-Fi password and see it again | M |
| 3.2 | **Copy and clear.** Copy puts the secret on the clipboard and clears it after 30 seconds and at lock. Secrets never reach logs, search, embeddings or export. | Core Cmd UI | 30 s after pasting, the clipboard is empty | S |
| 3.3 | **Kinds and search.** Password, API key, secure note, each with its fields. Search by name, username and url only. Reachable from Ctrl+K (opens the item, never shows the secret). | Core Cmd UI | Type "openai" and find the key | S |
| 3.4 | **Password generator** in the add form. | UI | Strong passwords in one click | S |
| 3.5 | **Source secrets live here.** Calendar links and the Google token (Feature 4) are Keys entries marked "used by <source>". Built together with 4.6. | Core UI | One list of every secret Horus holds | S |
| 3.6 | **Idea: breach check** with Have I Been Pwned (only a hash prefix leaves the machine), opt-in. | Core UI | Warned about leaked passwords | M |

---

## Feature 4: Calendar, everything in one place

Goal: your Vklass timetable, the IB deadlines sheet, Google calendars and your own events in one compact view, updated by itself, with a notification when something changes.

### 4A. Your own events, end to end

| # | Slice | Layers | You will see | Size |
|---|---|---|---|---|
| 4.1 | **Today and upcoming.** A built-in Events collection (start, end, all-day, kind, location, status, source, external id) with range queries, a Calendar section showing today and "Coming up" for 14 days with "in 3 days" labels, a quick-add form, and `list_events(from, to)` through the door. | DB Core Cmd UI Door | Add "Chem test Friday"; Claude can see it too | M |
| 4.2 | **Edit, delete, Private; natural typing** ("Chem test fri 9:00"). | Core Cmd UI | Two-second entry | S |
| 4.3 | **Repeating events** with an end date (RFC 5545). | Core UI | Your weekly plans fill themselves | M |

### 4B. Sources

| # | Slice | Layers | You will see | Size |
|---|---|---|---|---|
| 4.4 | **Connector runner on the fake connector.** Rust starts a connector over MCP stdio, validates every answer, writes events by source and replaces only the covered window. A Sync now button for one test source. **Done** (`connector_host.rs`). | Core Cmd UI Conn | Fake school events in Calendar | L |
| 4.5 | **Check: two-week feed test.** Save the Vklass ICS once a day for two weeks and compare around a known cancelled lesson: does it disappear, stay, or get marked? Are UIDs stable? | — | — | S (you) |
| 4.6 | **Sources panel.** Add a source, fill its fields (secrets in Keys, 3.5), enable, disable, last sync, errors. | DB Core Cmd UI | Add and remove sources yourself | M |
| 4.7 | **Vklass live.** The `ical` connector with your Vklass link (`includeLectures=true`), synced every 15 minutes and at unlock, with conditional GET. **Superseded by decision 0008:** the live connector is the signed-in scraper (timetable, tests and homework) and messages, synced by Horus. | Conn Core UI | Your real timetable in Horus | M |

### 4C. Changes and notifications

| # | Slice | Layers | You will see | Size |
|---|---|---|---|---|
| 4.8 | **Detect changes.** At each sync, compare with stored events by external id: added, removed (inside both windows), moved (time or room). One "Schedule updated" notice for bulk re-imports; never compare against a failed or empty feed. Contract gets optional `status` and `sequence`. A "What changed" list. **Done.** | DB Core Cmd UI Conn | "Maths moved 10:15 → 13:00, room B204" | M |
| 4.9 | **Notifications and reminders.** A system notification per change, and reminders (15 min before classes; 1 day and 1 hour before exams and deadlines), each once. On start, one summary of what changed while Horus was closed. **Done** (in-app notice; the OS-notification route is out of scope by decision 0009 — reminders are an in-app notice from a Rust scheduler that stops at lock). | Core Cmd UI | A notification when a lesson moves | M |
| 4.10 | **Run in the tray** (off by default) so notifications and Projects for agents keep working with the window closed. **Done** — a tray icon with Show/Quit, a "Close to tray" switch in the Vault panel (off by default), and closing hides the window instead of quitting. | Core UI | Alerts without the window | M |

### 4D. Google and the compact view

| # | Slice | Layers | You will see | Size |
|---|---|---|---|---|
| 4.11 | **Google sign-in.** System browser, loopback, PKCE; token in Keys; short-lived tokens to connectors. **Done, superseded by decision 0009:** manual sign-in in a headed Camoufox window, no OAuth token. | Core Cmd UI | "Connect Google" works | L |
| 4.12 | **Sheets schedule connector** (friend). Checks the sheet's modified time every 2 minutes and fetches only on change; 4.8 applies. **Not built:** the browser connectors (0008, 0009) cover Vklass and Google Classroom; the IB sheet still needs its own connector. | Conn Core | Edit the IB sheet; Horus updates a minute later | L (friend) + S |
| 4.13 | **Google Calendar, Classroom and Contacts connectors** (friend). Contacts land in People. **Partly done, superseded by decision 0009:** one `google` browser connector reads Gmail and Classroom deadlines; Google Calendar and Contacts are not built. | Conn | Every Google calendar and assignment in Horus | L (friend) |
| 4.14 | **Week and month (Schedule-X).** Spike under WebKitGTK and the CSP first; hand-built grid if it fails. All sources merged, one colour per source, filter by source. **Done** — hand-built grid: Schedule-X injects its styles through a runtime `<style>` element, which the production CSP (`style-src 'self'`) blocks; the spike failed exactly as the slice anticipated. | UI | The compact view of all your calendars | L |
| 4.15 | **Link events and pages.** Notes attached to an event; a page can mention an event. **Done** — `[[ an event ]]` from the `[[` menu, a derived `event_links` table gives backlinks, and a selected event shows its linked pages on the Organizer. | Core UI | "Prepare for Chem test" next to the test | M |

### 4E. Vklass beyond the timetable (after the school answers)

Vklass has no student API and its login is bot-protected, so Horus never logs in to Vklass. Full research: `docs/research/vklass.md`. Ask the school: which scheduling system feeds Vklass; whether students get Vklass emails (search your mail for `vklassmail.com`); whether the mailbox is Google or Microsoft and if forwarding or third-party apps are allowed.

| # | Slice | Layers | You will see | Size |
|---|---|---|---|---|
| 4.16 | **Check, then: Vklass emails.** A forwarding rule to a mailbox only Horus reads, or the Gmail API filtered to `from:vklassmail.com`. Contract gets an optional notification `category`. | Conn Core UI | Vklass messages and news in Horus | M |
| 4.17 | **Idea: phone push mirror.** KDE Connect forwards the Vklass app's notifications (Android only); Horus keeps only Vklass ones. Needs a long-running source in the contract. The only near-instant route for cancelled lessons. | Core UI | "Inställd lektion" seconds after the app shows it | L |
| 4.18 | **Idea: the school scheduler's own link** (TimeEdit, Untis), often fresher than Vklass. | Conn | Changes earlier in the day | S |
| 4.19 | **Ideas for a student:** IB tracker (EE, IAs, TOK, CAS), study timer logging to a Study collection, exam countdown, a Today home screen. | — | — | M each |

---

## Feature 5: Documents

Goal: keep your files encrypted in Horus, preview them, export them, and open them in Word to edit, until the Horus suite exists.

| # | Slice | Layers | You will see | Size |
|---|---|---|---|---|
| 5.1 | **Import and export a PDF.** Encrypted file store (each file encrypted in chunks with its own key, in a `files/` folder; metadata in a `documents` table), a Documents section listing files, import by drop or picker, Export writes the original bytes back. Included in backups. | DB Core Cmd UI | Drop a PDF, export it, get the identical file | L |
| 5.2 | **PDF preview** with pdf.js (worker allowed by the CSP, no outside fetches). | UI Cmd | Read the PDF inside Horus | M |
| 5.3 | **Open in Word and save back.** A temporary decrypted copy opens in the system app; when it changes, Horus encrypts the new version back in; the copy is deleted when closed and always at lock. | Core Cmd UI | Edit in Word, close it, Horus has the new version | M |
| 5.4 | **DOCX preview** (mammoth to plain HTML, our own styles). | UI | Read a Word file without Word | M |
| 5.5 | **Search inside documents.** Text extracted in Rust (PDF, DOCX) into the search index and embeddings; hits in Ctrl+K. | Core | Find the essay by a sentence in it | M |
| 5.6 | **Documents through the door.** `search_documents`, `get_document_text(id)` while unlocked; scopes, Private and the log apply. | Core Door | Claude can read your IA draft | S |
| 5.7 | **Folders, tags, links from pages** (`[[` can link a document; replaces the old "file attachments" piece). | DB Core UI | Sources next to your essay notes | M |
| 5.8 | **More previews:** images, XLSX as a table; PPTX opens externally. | UI | Most files readable in place | M |
| 5.9 | **Idea: version history** for files saved back from Word. | DB Core UI | Undo a bad edit | M |

---

## After the five features

### Vault, hardened

| # | Slice | Size |
|---|---|---|
| V.1 | Lock on sleep and screen lock, which also cuts off every paired app (Projects excepted) | M |
| V.2 | Idle lock in Rust; app requests do not count as activity | S |
| V.3 | Backups to a second folder, weekly kept for a month, each verified once (vault, `projects.db` and the file store) | M |
| V.4 | Passphrase strength meter | S |
| V.5 | `docs/THREAT_MODEL.md`: paired apps, the cloud switch, the unencrypted Projects store, Keys | M |

### A release for me

Self-contained SQLCipher build, a Linux package from CI tested on a clean system, auto-update with a signing key, a Settings screen (theme, auto-lock, reminders, backups, connected apps, vault location, version).

### Later

- **Sync and phone.** Iroh 1.0, mDNS, Yjs updates on `yrs`, pairing that hands over the vault key; the same channel becomes the remote door for apps on a server or phone. Traps: compaction must still answer an offline device; locking closes sync; school Wi-Fi blocks discovery, so keep a relay.
- **Horus document suite**: the first slice is built — Markdown documents edit inside Horus, versioned through the encrypted store. The rest (DOCX/ODT editing, richer previews) is still future.
- **Reminders while Horus is closed**: OS scheduler plus a small unencrypted cache of event titles; opt-in only.
- **Public release**: Windows and macOS builds and signing, first-run guide, website, outside review of the encryption.

## Open questions

1. ~~Project notes: plain or encrypted~~ Decided: plain (decision 0004).
2. ~~Which local embedding model~~ Decided: ONNX inside Horus (decision 0003).
3. Do apps need live change notifications, or is "changed since" (1.20) enough?
4. How large may Documents be, and should big files stay on one device once sync exists?
5. The school questions in 4E.
6. Is the repository going to be public? Only matters for the public release.
