# 0004: Projects live outside the vault

Date: 14 November 2026. Status: accepted. Decided while building Feature 2
(Projects, a map your agents can read).

## Context

Projects are the part of Horus agents use constantly: they ask what a project
is, what it is built from, and they write notes, tags, links and tours back.
Everything else in Horus is encrypted and readable only while the vault is
unlocked (decision 0002). That model is wrong for Projects: an agent working at
night, with the vault locked, still needs the map, and moving every project read
through a passphrase would make the door useless for this feature.

Decision 0002's amendment already states the rule: **Projects are not
encrypted** and are readable and writable through the door whenever Horus runs,
even while the vault is locked. This record fixes how that is built.

## Decisions

1. **Projects are the only unencrypted part of Horus.** Everything about a
   project lives in a plain SQLite database, `projects.db` (WAL), in the data
   folder next to the vault: projects, their folders (device-local), plain
   project notes, project tags, links, tours and tour steps, agent activity,
   pending agent tours, and the Projects access log. Agents read and write
   these freely. File contents are never copied into it: Horus reads a project
   folder on disk and stores only its own data about the project.

2. **Project notes are plain Markdown (option b).** New notes a person or an
   agent writes about a project are rows in `project_notes` in `projects.db`.
   Existing notes — Life pages with a `project_id` — stay in Life and are not
   migrated: their text remains encrypted. The Projects screens and the graph
   show them while the vault is unlocked, and simply omit them while it is
   locked.

3. **Tours are rows, not pages.** A tour is a title plus ordered steps (a path
   relative to the project folder and a sentence), stored in `tours` and
   `tour_steps`. At the one-time move out of the vault, every Life page whose
   title starts with "Tour" and that belongs to a project is converted by the
   Rust port of `parseTour` (`apps/desktop/src/features/projects/tour.ts`). The
   Life page itself is left untouched, and the tour reuses the page's id so a
   retry cannot create it twice.

4. **Authentication while locked uses a mirror.** The app registry stays in the
   vault. `projects.db` mirrors only what Projects needs, and only for apps
   that hold a Projects scope: id, name, token hash, scopes, cloud switch and
   revoked flag. The mirror is updated in the same operation as pair, update,
   revoke and delete, and fully resynced at every unlock. Apps without a
   Projects scope are never mirrored. Token comparison stays constant-time
   against the stored SHA-256.

5. **The door runs whenever Horus runs and at least one app is paired.** While
   unlocked, every tool answers as before. While locked, only Projects tools
   answer; every other tool keeps answering `locked`. Locking therefore does
   not stop the transports when mirrored apps exist: it drops every
   capability except Projects. At app start, the door starts if the mirror
   holds an app.

6. **Two new scopes.** `projects:read` opens the project list, a project and
   its graph. `projects:write` opens notes, tags, links, tour steps and draft
   tours. A write never touches the project's files on disk; it changes only
   Horus's own data. Reads of files (a README excerpt, a tree) go through the
   existing safe path checks: stay inside the project root, follow no symlink
   out of it.

7. **Every Projects request is logged** in `projects.db`: app, time, tool or
   resource, item count and result code. Never content and never a file path.
   The Connected apps screen shows these entries next to the vault log while
   unlocked.

8. **Agent tours are drafts.** An agent's tour goes into `pending_tours`, which
   works while locked. It is shown for review in the Inbox ("Tours waiting")
   and on the project page once unlocked. Accept turns it into a real tour;
   Reject deletes it. The same cap idea as the Inbox applies: at most 50 drafts
   per project and 200 in total, after which new drafts answer `rate_limited`
   with a readable message.

9. **Live updates.** A Projects write through the door emits the Tauri event
   `horus-projects-changed`; the Projects screen also reads the store when it
   regains focus. An open Map redraws without a reload.

## Consequences

- The written threat model must say plainly that project names, folders,
  notes, tags, links, tours, agent activity and the Projects log are readable
  by any program that can read the data folder. Nothing about Life, Keys,
  Calendar or Documents moves out of the vault.
- A backup is a folder holding the vault, its header and `projects.db`. A plain
  store has no key to carry, so the copy is `VACUUM INTO` while the database is
  open, and a restore puts both databases back together (the Tauri layer
  reopens the plain store afterwards).
- The one-time move copies first, verifies every project and folder arrived,
  and only then deletes the project rows from the vault. A marker in
  `projects.db` records completion; an interrupted run finishes on the next
  unlock without duplicating anything.
- Removing a project from Horus never touches its folder and never deletes the
  Life notes that were kept there; it removes the project's plain data.
- The UI stays reachable only while unlocked, as before. That is a UI rule, not
  a security one: the door is the only reader that needs Projects while
  locked.
