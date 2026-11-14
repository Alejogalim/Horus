# 0006: Documents, encrypted and editor-agnostic

Date: 14 November 2026. Status: accepted. Built as Feature 5 (slices 5.1–5.9).

## Context

The owner keeps real files (PDF, Word, LibreOffice, spreadsheets, pictures) and
wants them **inside Horus**: encrypted, previewed, exported byte for byte, and
editable in whatever editor the computer has. There is no Word here, and there
will not be one: the outside application is only the first editing mode. Later
the owner and a collaborator will build an editor inside Horus that edits the
encrypted store directly.

That future editor is the reason the store is a small, editor-agnostic API:
read the bytes of a version, write a new version, list the versions. Everything
else — how a kind is previewed, whether it has text, how it is edited — is a
handler declaration.

## Decisions

| # | Question | Decision |
|---|---|---|
| 1 | Where metadata lives | `documents`, `document_versions`, `document_folders`, `document_tags`, `document_text`, `document_index`, `document_embeddings` and `document_chunks`, in the encrypted vault, migration **0011** (next free after 0010). Rows follow the synced-table rules: UUIDv7, `hlc`, `device_id`, soft deletes. |
| 2 | Where bytes live | One blob per version in `<data dir>/files/`, sharded by the first two characters of the version id. |
| 3 | Encryption | 1 MiB chunks, XChaCha20-Poly1305, under a **random per-file key wrapped by the vault's file key**. The file key is HKDF(`horus/v1/files-key`) from the database key, which is HKDF from the DEK, so a passphrase change or recovery leaves every document readable. Each chunk's AAD binds document id, version id, chunk index and a final-chunk flag. Reordering, truncation, a flipped byte and a blob swapped with another file all fail loudly. The wrapped key's AAD binds the same two ids, so a header swap fails too. |
| 4 | Memory | Streaming only: one chunk at a time, both ways. Text extraction is the exception because PDF and ZIP formats are random-access; it is capped at 64 MB of input. |
| 5 | Size cap | **100 MB** per file, refused with a clear sentence before a blob is written. |
| 6 | Backups | `domain::backup` copies the `files/` tree into every snapshot (encrypted bytes, no plaintext), and a restore replaces the store with the snapshot's. A test proves a restored document exports its original bytes and that no backup holds document plaintext. |
| 7 | Kinds and handlers | `domain/documents/handlers.rs`: pdf, docx, odt, xlsx, ods, pptx, odp, image (png/jpg/gif/webp), other. A handler declares its preview (`pdf`, `html`, `table`, `image`, `none`), whether text is extracted, and whether it opens externally. A new kind is one entry. |
| 8 | Import and export | Native dialogs in Rust; the webview never sends a path. A dropped file arrives from Tauri's OS drop event, and the webview only tells Rust that Documents is on top (a boolean). Export writes the identical original bytes, for any version. Debug overrides: `HORUS_PICK_FILE`, `HORUS_SAVE_DIR`. |
| 9 | Previews | PDF through **pdf.js 6.4.299**, bundled locally, worker from `'self'`, no CDN, CSP unchanged. DOCX/ODT converted to HTML in Rust and passed through a whitelist sanitizer (scripts, event handlers, remote pictures and links removed). XLSX/ODS through `calamine`, capped at 2000 rows × 50 columns per sheet with a visible note. Images decoded from the store into a `data:` URL. PPTX/ODP have no preview. Preview data is built on demand from the decrypted version and never cached in plaintext on disk. |
| 10 | Text extraction and search | Rust extraction for PDF, DOCX, ODT, XLSX, ODS, PPTX and ODP, with caps on ZIP entries, uncompressed size and output text. The desktop reads the decrypted bytes under the vault lock and parses **outside** it, one document at a time. Text goes into a `document_fts` FTS5 table next to `page_fts` (a document is not a page and must never appear in a Life answer) and into `document_chunks` for search by meaning. Removed when a document is trashed or purged; re-extracted when a version changes. |
| 11 | Outside editing | Decrypt into `$XDG_RUNTIME_DIR/horus-open-<random>/` (else `<data dir>/open/`), folder 0700, file 0600, real file name, system default application. Watch with `notify` 8.2.1, one-second debounce, one-second poll fallback. Compare SHA-256 with the current version; a different hash becomes exactly one `external_edit` version, an identical save becomes none. In-place saves and write-temp-then-rename saves are both handled. Editor side files (`.~lock.*#`, `~$*`, `*.tmp`, `*~`) are ignored. Sessions end on "Done editing", ten seconds after an observed lock file disappears, or twelve hours, whichever is first; each ends with a final sync and zeros-overwrite plus deletion. Every copy is also deleted at lock, app exit and app start (stale folders). Opening the same document twice shows the running session. |
| 12 | Versions | Every version has number, time, size, SHA-256 and source (`import`, `external_edit`, `restore`). The latest **25** are kept; older ones are pruned (never the current), with a visible note in the UI. Restoring creates a new version and never destroys one. |
| 13 | Organisation | Nested folders, tags, rename, move, trash with 30-day restore and delete-forever (blobs removed), Private mark. In the Life editor `[[` links pages and documents with the same node; Markdown export renders `[[Name]]`, and both converters share the fixture. |
| 14 | The door | Scope `documents:read` plus a per-app **document-folder allow-list** (ids or names, subfolders included) on the Connected apps screen. Tools `list_documents`, `search_documents`, `get_document_text`; HTTP `GET /v1/documents`, `/v1/documents/search?q=`, `/v1/documents/{id}/text`. **Never the original bytes, never a path.** Locked vault refuses; Private and scopes are enforced in the central visibility code; every request is logged. A Life answer redacts a document name this app may not know. |
| 15 | UI | Sidebar section (Ctrl+5): folder tree, list with kind, size and time, detail with preview, versions, tags, Private, Open in your editor, Export and trash. A visible banner while an editing session is live. |

## Threat note: a copy exists in the clear

While an outside-editor session is open, the document **exists unencrypted on
disk**. The folder is mode 0700 and the file mode 0600, the copy is overwritten
with zeros before it is unlinked, and every copy is removed at lock, at app exit
and at app start. But:

- anyone who can read the disk while the editor is open can read the file;
- **external editors may leave their own recovery, autosave or backup copies
  elsewhere**, in places Horus does not know about and cannot delete.

This is the price of using Word, LibreOffice or any other outside application.
It goes away when the future Horus editor edits the encrypted store directly;
the store already exposes only read-bytes / write-version / list-versions, so
that editor needs no change below it.

## Consequences

- Documents are encrypted like Life. Other apps read names and extracted text
  while unlocked, never bytes and never the store's path.
- Keys stay untouched: no document decision reaches the Keys tables, and the
  registry test that walks every tool, route and scope still proves Keys have no
  route.
- A PDF renderer (pdf.js) is a web dependency in the app; the PDF file itself
  never leaves the machine and no CDN is involved.
- Previews are built from the decrypted version each time, so there is no
  plaintext preview cache to clean up.
