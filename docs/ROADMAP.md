# Horus roadmap

What is left to build, in the order to build it. Last updated 14 November 2026: Milestones 0 and 1 are done.

## How to use this plan

- Work goes **milestone by milestone**. Each milestone is split into **pieces**.
- **One piece = one small branch or commit you can see working.** Every piece says what you will see when it is done, so you can open the app and check it before moving on.
- Size: **S** an hour or two, **M** half a day to a day, **L** a few days. Anything bigger than L is split further.
- A piece is done when the usual checks pass (`cargo fmt`, `clippy`, `cargo test`, `pnpm typecheck`, `lint`, `test`, `build`) and you have looked at it in the app.
- The rules in `docs/ARCHITECTURE.md` and `docs/plans/v0.3.md` still apply: English only, no inline `<style>`, the webview never sends file paths, every new command gets exactly one permission.
- Pieces marked **Idea** are suggestions. Keep, change or drop them.

## Decisions already made

| Question | Answer |
|---|---|
| Projects main view | Both: a **dashboard with file tree and preview**, and a **more readable graph** |
| Git in Projects | **Read-only**: branch, recent commits, changed files. Nothing from git is stored in the vault |
| Organizer first screen | **Today + upcoming list**; week and month one click away |
| After the Organizer | **Polish and release the desktop app.** Sync and a phone app come later |
| Calendar library | **Schedule-X** (MIT, small, no injected styles). Hand-built grid as fallback |
| Reminders | **Only while Horus is running**. No background service |

## Where things stand

| Area | State |
|---|---|
| Vault | Done: encryption, recovery key, passphrase change, auto-lock, daily backups, restore |
| Life | Done: editor, slash menu, nested pages, page links and backlinks, search, tables, pictures, Markdown export, trash |
| Projects | Done (Milestone 1): project cards and page with git activity, file tree, preview with syntax colours, quick open, recent files, a focusable graph coloured by language, size map, guided tours |
| Organizer | Not started. Connector contract and fake connector exist in `connectors/` |
| Today screen | Not started |
| Release | Not started. Linux CI only |
| Sync, phone | Later |

---

## Milestone 0: Close v0.3 (done)

Small things to finish before new features.

| # | Piece | You will see | Size |
|---|---|---|---|
| 0.1 | **Fix the selection box after switching sections.** When you come back to Life, the red box sits 14 px below the selected page. The rows are still sliding in when the box measures them. Measure the resting position (`offsetTop` up to the list, which ignores the slide), not the drawn one. | Go to Projects and back: the box sits exactly on the selected page | S |
| 0.2 | **Open and merge the v0.3 pull request** (`feature/links-search-graph` into `main`) with version notes. | v0.3 on `main`; branch deleted | S |
| 0.3 | **Drag a picture into a page.** Today a drop anywhere is treated as a project folder. Let a picture dropped on the editor go into the page; folders still become projects. | Drop a PNG on a page and it appears where you dropped it | M |
| 0.4 | **Unlock screen at rest.** The particles animate forever while the unlock screen is open. Slow them to 30 frames per second and pause after 20 seconds without mouse movement. | Unlock screen still moves when you move the mouse, otherwise goes still | S |
| 0.5 | **Index in the background.** The first search after an update indexes every page at once and can delay saving. Index in batches of 50. | No pause when searching a big vault for the first time | M |

---

## Milestone 1: Projects you can actually read (done)

Goal: open Projects and immediately see what each project is, what is in it and what changed recently, without hunting through dots.

### 1A. The dashboard

| # | Piece | You will see | Size |
|---|---|---|---|
| 1.1 | **Project cards.** The Projects screen opens on a grid of cards, one per project: name, folder, last modified, file count, your notes count. The graph moves to a "Map" tab. | A tidy grid of projects instead of a cloud of dots | M |
| 1.2 | **Project summary (backend).** One command that walks the folder once (same skip list, capped at 50,000 entries, cached until the folder changes) and returns: README excerpt, languages by size, file and folder count, total size, last modified. | Cards show size and a coloured language bar | M |
| 1.3 | **Git activity (backend, read-only).** Current branch, last 10 commits (message, author, time), files changed since the last commit. Runs `git` only with read commands, and shows nothing if git is missing. | Cards show the branch and "last commit 2 hours ago" | M |
| 1.4 | **Project page.** Clicking a card opens a project page: README rendered as text, languages, recent commits, changed files, your notes for this project, and buttons Open folder, New note, Map. | A real home for each project | M |
| 1.5 | **Idea: pin and sort projects.** Pin favourites to the top; sort by recent activity or name. | Your active projects first | S |

### 1B. Tree and preview

| # | Piece | You will see | Size |
|---|---|---|---|
| 1.6 | **File tree.** A tree on the left of the project page: folders expand with an arrow, with indent guides and file icons by type. Shares its state with the Map. | Familiar, VS Code-like navigation | M |
| 1.7 | **Text preview (backend).** One command reading a text file inside the project, at most 256 KB, refusing binary files and anything outside the folder. | (nothing yet) | S |
| 1.8 | **Preview pane.** Clicking a file in the tree shows it on the right with line numbers. Markdown is shown as plain text for now. | Read any file without leaving Horus | M |
| 1.9 | **Syntax colours.** `highlight.js` core with about 10 languages (TS, JS, Rust, Python, JSON, TOML, CSS, HTML, Markdown, shell), colours from the theme tokens. | Code in colour, in both themes | S |
| 1.10 | **Picture preview.** Images inside the project show in the preview pane, sized to fit. | Click a PNG and see it | S |
| 1.11 | **Quick open.** Ctrl+P inside a project: type part of a file name, Enter shows it in the preview. Uses the cached walk from 1.2. | Jump to any file in two keystrokes | M |
| 1.12 | **Recent files.** A "Recently changed" list on the project page, from file modification times. | See what you were working on yesterday | S |

### 1C. A graph worth looking at

| # | Piece | You will see | Size |
|---|---|---|---|
| 1.13 | **Focus mode.** Selecting a node shows it and its neighbours up to N steps away (slider 1 to 3); everything else fades out. Escape shows all again. | The graph stops being a hairball | S |
| 1.14 | **Colour by type.** Files are coloured by language or extension, with a small legend; toggle "colour by folder" instead. | Find the CSS or the tests at a glance | S |
| 1.15 | **Levels of detail.** Zoomed out, only projects and folders are drawn; files and labels appear as you zoom in. | Zooming feels like a map, not a mess | S |
| 1.16 | **Bigger, readable labels.** Labels never overlap: hide the less important ones when crowded, show all on hover. | Text you can read | M |
| 1.17 | **Idea: size map (treemap).** A second view in the Map tab: rectangles sized by file size, coloured by language. Answers "what is big in here". | Instantly spot the heavy folder | M |
| 1.18 | **Idea: guided tour.** Write a short tour of a project (a list of nodes with a sentence each); Next/Previous pans the graph. Good for explaining a project to someone else. | A walkthrough of your own code | M |

---

## Milestone 2: Organizer

Goal: one place for classes, exams, IB deadlines and your own events, fed by Vklass and Google through your friend's connectors.

### 2A. Your own events first

| # | Piece | You will see | Size |
|---|---|---|---|
| 2.1 | **Events table (backend).** Migration with `events` (title, start, end, all-day, kind, notes, source, external id), same sync rules as other tables. Commands to list by date range, create, edit, delete. | (nothing yet) | M |
| 2.2 | **Today screen of the Organizer.** Today's events in time order, then "Coming up": the next 14 days of exams and deadlines with "in 3 days" labels. | Your day at a glance | M |
| 2.3 | **Add and edit an event.** A quick form (title, date, time or all-day, type) plus natural typing like "Chem test fri 9:00". | Events you type in show up immediately | M |
| 2.4 | **Week and month views (Schedule-X).** First a spike: mount Schedule-X under WebKitGTK and check it keeps to the CSP. If it fails, build the month grid by hand. | Switch Today, Week, Month | L |
| 2.5 | **Repeating events.** Weekly classes with an end date, using Schedule-X's recurrence (RFC 5545). | Your timetable fills itself | M |
| 2.6 | **Link events and pages.** Attach notes to an event; a page can mention an event. "Prepare for Chem test" lives next to the test. | Notes where you need them | M |

### 2B. Connectors

| # | Piece | You will see | Size |
|---|---|---|---|
| 2.7 | **Connector runner (backend).** Rust starts a connector over MCP stdio, calls the contract, validates every answer, stores events by source and replaces only the covered window. | (nothing yet; tested against the fake connector) | L |
| 2.8 | **Sources panel.** Add a source, fill its fields (secrets go to the vault), Sync now, last sync time, error state. | Fake school events appear in your calendar | M |
| 2.9 | **Calendar-link connector** (your friend's first one). Vklass schedule link and Google Calendar secret link. | Your real Vklass timetable in Horus | M (friend) |
| 2.10 | **Scheduled sync.** Every 30 minutes and at unlock, while Horus runs. | Stays up to date by itself | S |
| 2.11 | **Google sign-in.** Horus does the Google login once (system browser, loopback, PKCE), keeps the token in the vault, hands connectors short-lived tokens. | "Connect Google" button that works | L |
| 2.12 | **Sheets and Classroom connectors** (friend). IB deadlines sheet, Classroom assignments. | IA and TOK deadlines appear automatically | L (friend) |

### 2C. Reminders

| # | Piece | You will see | Size |
|---|---|---|---|
| 2.13 | **Reminders while Horus is open.** A Rust timer checks every minute and shows a system notification before an event (default: 15 minutes before classes, 1 day and 1 hour before exams and deadlines). Each reminder fires once. | A notification before your exam | M |
| 2.14 | **Run in the tray.** Closing the window can keep Horus in the tray (vault stays locked after auto-lock), so reminders still arrive. Off by default. | Reminders without the window open | M |

### 2D. Ideas for a student

| # | Piece | You will see | Size |
|---|---|---|---|
| 2.15 | **Idea: IB tracker.** A view of the big IB items: Extended Essay, each IA, TOK essay and exhibition, CAS. Status, next deadline, linked pages. | All of IB on one screen | M |
| 2.16 | **Idea: study timer.** A focus timer (Pomodoro-style) you can start from an event or a page; logs time per subject. You already have a page about one. | See how long you studied each subject this week | M |
| 2.17 | **Idea: exam countdown.** A small countdown to your next exam session on the Today screen. | Motivation, or panic | S |

---

## Milestone 3: Today, the home screen

Goal: open Horus and see your day, your recent work and what needs attention.

| # | Piece | You will see | Size |
|---|---|---|---|
| 3.1 | **Today screen.** A fourth section and the default after unlock: greeting and date, today's events, next deadlines, pages you edited recently, projects with recent commits. | One screen that answers "what now?" | M |
| 3.2 | **Daily note.** A button (and Ctrl+D anywhere) opens today's page, created from a template if missing, filed under a "Journal" page. | A diary that writes itself a page each day | S |
| 3.3 | **Quick capture.** A small box (Ctrl+Shift+Space while Horus is focused) to jot a thought; it lands in an "Inbox" page. | Ideas captured in two seconds | S |
| 3.4 | **Idea: page templates.** Save any page as a template; "New page from template" in the menu (lab report, essay plan, weekly review). | Consistent notes with no setup | M |
| 3.5 | **Idea: weekly review.** Every Sunday the Today screen offers a review page prefilled with the week's events, pages and commits. | A habit built into the app | M |

---

## Milestone 4: Life, finished

| # | Piece | You will see | Size |
|---|---|---|---|
| 4.1 | **File attachments.** Drop or pick any file (PDF, document); stored encrypted in the vault, shown as a card, opened with the system app from a temporary decrypted copy that is deleted afterwards. | PDFs inside your notes | L |
| 4.2 | **Markdown import.** Import a `.md` file or a folder of them (for example from Obsidian) as pages, with `[[links]]` turned into page links. | Bring your old notes in | M |
| 4.3 | **Export a page tree or everything** as a folder of Markdown files with pictures. | A full, readable backup outside Horus | M |
| 4.4 | **Tags view.** A list of all #tags; clicking one shows its pages. | Browse by topic | S |
| 4.5 | **Drag to reorder and nest pages** in the sidebar. | Organise pages by dragging | M |
| 4.6 | **Idea: page icons and covers.** An emoji or symbol per page, shown in the sidebar and title. | Easier to scan the list | S |
| 4.7 | **Idea: math.** Inline and block formulas for IB Maths and Physics notes. | Equations that look right | M |

---

## Milestone 5: Vault, hardened

| # | Piece | You will see | Size |
|---|---|---|---|
| 5.1 | **Lock on sleep and screen lock.** Rust listens for the system going to sleep or the session locking and locks the vault. | Close the lid and it is locked | M |
| 5.2 | **Idle lock in Rust.** The auto-lock timer moves from the webview to Rust, which is the trusted side. | Same behaviour, harder to bypass | S |
| 5.3 | **Backups elsewhere.** Choose a second folder (external drive, synced folder) for a copy of each backup; weekly backups kept for a month. | Survives a dead laptop | M |
| 5.4 | **Passphrase strength meter** when creating or changing it. | Warned before choosing a weak passphrase | S |
| 5.5 | **Backup check.** Each backup is opened once after it is made to prove it is readable. | "Last backup verified" in the vault panel | S |

---

## Milestone 6: Release v1 (desktop)

Goal: someone outside the team can install Horus and keep it updated.

| # | Piece | You will see | Size |
|---|---|---|---|
| 6.1 | **Self-contained encryption library.** Switch SQLCipher to the build with its own OpenSSL, so builds work the same on every system. | (nothing; builds get reliable) | S |
| 6.2 | **Linux packages.** AppImage and .deb from CI, tested on a clean distro in a VM (WebKitGTK bundling is the known risk). | A file a friend can install | M |
| 6.3 | **Auto-update.** Tauri updater with a signing key; "A new version is ready" in the app. | Updates without reinstalling | M |
| 6.4 | **Windows build.** Unsigned installer first; apply for free open-source signing (SignPath) if the project is public. | Runs on Windows | M |
| 6.5 | **macOS build.** Ad-hoc signed for testing; Apple notarisation needs the $99/year developer account. | Runs on a Mac | M |
| 6.6 | **Settings screen.** Theme, auto-lock, reminders, backups, vault location, about and version. | Everything adjustable in one place | M |
| 6.7 | **First-run guide.** Three short screens after creating a vault: the recovery key, Life, Projects, Organizer. | New users are not lost | S |
| 6.8 | **Written threat model and outside review** of the encryption design (`docs/THREAT_MODEL.md`). | Confidence before strangers trust it | L |
| 6.9 | **Website or download page** with screenshots and the security model in plain words. | Something to send people | M |

---

## Later: sync and phone

Kept here so the design stays compatible; not scheduled.

- **Sync between two computers.** Iroh 1.0 (stable since June 2026) for direct, encrypted connections, found on the same Wi-Fi with mDNS. Pages sync as Yjs updates written directly on `yrs` (not the old `y-sync` crate). Pairing with a QR or short code that also hands over the vault key. First prototype about a week; full version about a month.
  - Known traps: page compaction must still answer "everything since this point" to a device that was offline; locking must close sync connections; school Wi-Fi often blocks local discovery, so keep a relay option.
- **Phone app** (Tauri mobile), once sync works.
- **Reminders while Horus is closed**: would need an OS scheduler and a small unencrypted cache of event titles. Only as an explicit opt-in.

## Open questions for later

1. Is the repository going to be public? Free Windows signing (SignPath) requires it.
2. Should project notes sync when a project's folder exists on only one computer? The current plan says yes.
3. How large may attachments be, and should big files stay on one device?
