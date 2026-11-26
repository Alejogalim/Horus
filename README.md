# Horus

Self-Managed Memory: a local, encrypted desktop app that keeps your notes, projects, collections and secrets in one place, and lets your other apps and AI agents read them through a door you control.

## What Horus does today

**Life** (encrypted)
- Block editor with slash commands, nested pages, drag to reorder and nest, links and backlinks, tags, tables, pictures, callouts, math (KaTeX), page icons, templates, trash with 30-day restore, and a Private mark that hides a page from every app.
- Full-text search and search by meaning: a small embedding model runs on your computer and the vectors stay in the encrypted vault.
- Daily note (Ctrl+D, a Private Journal entry) and quick capture (Ctrl+Shift+Space) into the Inbox.
- Markdown export of one page tree or everything, and import from a folder or an Obsidian vault.
- Collections: typed databases (text, number, date, checkbox, select, multi-select, link to entry, URL) with table and board views, filters, sorting, saved views, relations shown both ways, CSV import and export, and built-in Tasks, People, Journal, Reading and Expenses (Journal, People and Expenses start Private). Every entry is also a page.
- Inbox: apps drop notes and suggested edits there; you keep, discard, accept or reject.

**Projects** (plain `projects.db`, the one part that is not encrypted, so agents can use it freely)
- Project cards with README, languages, git activity and a file tree with preview; an interactive graph, a size map, guided tours and a map of all projects.
- Notes on a project, a folder or a file; tags and links; marks showing what agents changed in the last day.

**Keys** (encrypted, no door at all)
- Passwords, API keys and secure notes; secrets hidden until Reveal; copy that clears the clipboard after 30 seconds and at lock; password and passphrase generator; opt-in leak check that sends only a 5-character hash prefix; search by label, never by secret.

**Documents** (encrypted)
- PDF, Word, LibreOffice (ODT, ODS, ODP), Excel, PowerPoint and images stored encrypted in chunks, each file with its own key, up to 100 MB; export returns the identical original.
- Previews for PDF, DOCX, ODT, images and spreadsheets; text extraction feeds Ctrl+K and search by meaning.
- "Open in your editor": the file opens in whatever application the computer has (Word, LibreOffice...), and every save becomes a new version automatically. Version history keeps the latest 25 and restores any of them. While a file is open, an unencrypted temporary copy exists; Horus deletes it when you finish, at lock and at exit, but editors may keep their own recovery copies (see `docs/decisions/0006-documents.md`).
- Folders, tags, Private, trash, and `[[` links from Life pages. Apps read only the extracted text, with their own permission.

**Calendar and Mail** (from Vklass and Google, read-only)
- Vklass timetable, tests and homework; Gmail threads and Google Classroom deadlines. Each source is read by a local Python connector that drives a pinned Camoufox browser.
- Off by default: turn on **Experimental connectors** in the Vault panel. The Connector screen then shows a Setup panel that names anything missing and an **Install** button that builds the connector's environment in the app data folder (Python 3.10 or newer, pinned packages, Camoufox) with live progress. Manual steps stay behind "Show manual steps", and "Remove environment" deletes only the data-folder venv.
- Read-only. Sign in manually where a source requires it. The Vklass username and password live in Keys; browser sessions are bearer tokens in private folders (Vklass in the data folder, Google in its connector folder), outside backups, and are cleared at sign-out. Apps can read events and mail only with the `calendar:read` or `mail:read` scope, and never from a source marked **Hidden from apps**.

**The door for other apps**
- An MCP server (the `horus-mcp` helper) and a local HTTP API on `127.0.0.1`, both generated from one tool list. Apps are paired with a token shown once, scoped per section, tag, page subtree and collection, rate-limited, logged and revocable, with a per-app cloud switch.
- Tools: search, semantic search, pages as Markdown, page tree and links, collections and entries, add to Inbox, suggest an edit, changes since a cursor, and the Projects tools (list, graph, notes, tags, links, tours), which also answer while the vault is locked. Keys are never reachable. See [`docs/API.md`](docs/API.md).

**Vault**
- Passphrase with Argon2id and a strength meter, SQLCipher database, recovery key, passphrase change, lock on idle, on sleep and on screen lock (Linux), daily backups with an optional second folder, retention and verification, and restore. The threat model is in [`docs/THREAT_MODEL.md`](docs/THREAT_MODEL.md).

**Planned:** an editor inside Horus for documents, then release work. See [`docs/ROADMAP.md`](docs/ROADMAP.md).

## Development

Prerequisites: Rust (stable), Node 22+, pnpm, a C toolchain, `pkg-config`, OpenSSL 3 development files, and on Linux the Tauri 2 system libraries (webkit2gtk-4.1, libsoup-3.0, GTK 3). [mise](https://mise.jdx.dev) installs Rust and pnpm from `mise.toml`; if you use it, prefix `cargo` and `pnpm` with `mise exec --`.

The Tauri crate embeds `apps/desktop/dist`, so run `pnpm install` and `pnpm build` once before any `cargo` command on a fresh clone; otherwise cargo fails.

The first `cargo` build also needs network access: the embedding dependency's build script (`ort-download-binaries`) fetches the ONNX Runtime binaries for this platform and links them in. That is a build dependency only; at runtime nothing is fetched until the owner clicks "Download model" in the vault settings.

```sh
pnpm install                                   # frontend dependencies
pnpm build                                     # production frontend build into apps/desktop/dist (needed by cargo)

pnpm dev                                       # run the desktop app with hot reload (Tauri + Vite)
HORUS_DATA_DIR=/tmp/horus-dev pnpm dev         # same, with a throwaway vault (debug builds only)
                                               # (/tmp is wiped on reboot: use it for experiments only)

cargo fmt --all --check                        # Rust formatting
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace                         # also regenerates apps/desktop/src/lib/bindings.ts
cargo build -p horus-desktop                   # debug build of the Tauri app

pnpm typecheck                                 # TypeScript
pnpm lint                                      # ESLint
pnpm test                                      # Vitest
```

### Install on this computer

Linux only. Builds a release copy for the current user, so Horus opens from the app launcher with its icon and needs no terminal or checkout afterwards.

```sh
scripts/install-local.sh      # build and install
scripts/uninstall-local.sh    # remove the install; the vault is kept
```

It installs the app and `horus-mcp` into `~/.local/bin`, the connector sources into `~/.local/lib/Horus/connectors`, and a desktop entry plus icon under `~/.local/share`. The vault data folder (`~/.local/share/app.horus.desktop`) is never touched, so re-running the script only replaces the install.

Your real vault lives in the app data folder (`~/.local/share/app.horus.desktop` on Linux) and survives restarts; the unlock screen shows the exact path.

In debug builds these environment variables skip the system dialogs so a flow can be tested unattended: `HORUS_SAVE_DIR` for the single-page and vault Markdown export destinations and for a document export, `HORUS_PICK_FOLDER` for the folder picker used by import and projects, `HORUS_PICK_CSV` for the file chosen by a collection's CSV import, and `HORUS_PICK_FILE` for the file chosen when adding a document. They are ignored in release builds. Editing sessions put their temporary decrypted copy under `$XDG_RUNTIME_DIR` (or `<data dir>/open/` in debug builds without one) and delete it at lock and at exit.

Connector tests run without the app. Create that connector's virtualenv, install its pinned requirements and `pytest`, then run, for example, `connectors/vklass/.venv/bin/python -m pytest connectors/vklass/tests` (the Google equivalent is `connectors/google/...`). The `connectors-python` CI job does the same for both on every pull request. Start at [`connectors/README.md`](connectors/README.md).

Vaults made with this branch's own early connector migrations (schema versions 3 and 4) must be recreated: those version numbers are now used by the app's own migrations (index and door), so an old connector vault cannot be opened in place.

`apps/desktop/src/lib/bindings.ts` is generated by tauri-specta and committed. After changing a Tauri command or its types, run `cargo test -p horus-desktop` and commit the result.

## Releases

Pushing a tag builds the installers in CI. After review, publish:

```sh
git tag vX.Y.Z
git push origin vX.Y.Z
```

The [Release workflow](.github/workflows/release.yml) then attaches to a **draft** GitHub Release: `Horus_<version>_amd64.AppImage` and `Horus_<version>_amd64.deb` for Linux, a `-setup.exe` (NSIS, per-user install) and `.msi` for Windows, plus `SHA256SUMS` with checksums for every asset. Verify your download against `SHA256SUMS` — the artifacts are unsigned.

- **Linux:** run the `.AppImage` directly (`chmod +x`, then launch; `libfuse2` must be installed), or install the `.deb` with `sudo dpkg -i Horus_*_amd64.deb`. The AppImage is built on Ubuntu 22.04 so it works on older glibc.
- **Windows:** run the `-setup.exe`. Because the binaries are unsigned, SmartScreen shows "Windows protected your PC" — choose "More info" → "Run anyway". The per-user install needs no administrator rights.
- **Connectors** need system Python 3.10+ (`python3` on Linux, `py -3` on Windows); the Setup panel's Install button creates the connector environments.
- **Windows limits of the door:** the door's HTTP API works, but the local socket path and the sleep-based lock trigger are not supported on Windows yet. On Linux everything works.

`horus-mcp`, the helper your paired apps run (`claude mcp add horus -- …`), is built in the same workflow; download the matching asset and put it next to the Horus executable (the app looks for it beside its own binary, or set `HORUS_MCP_BIN`).

## Markdown export and import

Life can be moved in and out as plain Markdown, from the command palette (Ctrl+K) or the "Markdown" dialog. Export writes an unencrypted copy of one page tree or of everything; import reads a folder of notes back into the vault.

**Export layout.** It mirrors the page tree. A page with subpages becomes a folder holding `index.md`; a page without subpages becomes `Title.md`. So `School` with `Chemistry IA` inside and `Lab 1` inside that becomes:

```
School/
  index.md
  Chemistry IA/
    index.md
    Lab 1.md
assets/colourimeter-1a2b3c4d.png
```

File and folder names are made safe on every platform (no `/ \ : * ? " < > |`, no leading dot) and de-duplicated within their folder. Pictures are written once to `assets/` at the root and referenced by a path relative to the page that shows them. `[[Page links]]` become relative Markdown links to the exported files (percent-encoded), or stay `[[Title]]` when the target is outside the exported tree. Pages in the trash are not exported.

**Import.** Pick a folder: every `.md`/`.markdown` file becomes a page and every folder a parent page, all under one new "Imported YYYY-MM-DD" page. `[[links]]` and `[[link|alias]]` become page links, resolved once every page exists — by page title first, then by file name. Relative `.md` links written by an export are resolved by the file they name. YAML front matter is dropped. Local pictures named by a relative path are read into the page (the same embedded form the editor uses), so nothing is left pointing outside the vault. Large folders are read on a worker thread, so the window stays responsive.

The Rust converters behind this are the same ones the rest of the app uses; `fixtures/markdown/` holds the shared cases that keep them byte-identical to `apps/desktop/src/lib/markdown.ts`.
