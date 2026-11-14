# Feature 5 — Documents: build report

Branch `Alejogalim/feature-5-documents`, branched from `feature/projects-dashboard`.
All nine slices are implemented through their roadmap layers. Every Rust and
frontend check listed in the brief passes, and the `horus-desktop` lib test
binary passed 30 consecutive runs with zero failures.

## Commits

| Commit | What |
|---|---|
| `886e03a` | Record the Documents decisions (decision 0006, including the temp-copy threat note) |
| `82932b2` | Store documents encrypted and serve their text (core, door, converters, fixtures, API) |
| `e2b6826` | Open documents in your own editor and save back (Tauri commands, permissions, bindings) |
| `0f6bb3e` | Add the Documents section and document links from pages (React, docs) |
| `8da1d15` | Cover the document endpoints over HTTP (loopback integration test, preview caps) |
| `77129cc` | Tidy the document list and trash (kind glyph, text cache removal) |
| `3cf1de9` | Make renames searchable and failed opens clean |
| `3a030e5` | Keep session polling alive and document clocks in step |

## Per slice

| Slice | Implementation | Verified by |
|---|---|---|
| 5.1 import/export + encrypted store | Migration 0011; `documents/` chunked XChaCha20-Poly1305 store (1 MiB, per-file key wrapped by HKDF file key, AAD binds document/version/chunk/final); 100 MB cap; native import picker + OS drop handler; export identical bytes; backups include `files/`. | `a_round_trip_gives_back_every_byte`, `tampering_is_detected` (flip/drop/reorder/swap), `no_plaintext_is_written_to_disk`, `import_and_export_give_the_identical_original_bytes` (SHA-256 equal), `the_size_cap_is_a_hundred_megabytes…`, `a_passphrase_change_keeps_documents_readable`, `a_backup_carries_the_documents…`, HTTP `/v1/documents`. |
| 5.2 PDF preview | pdf.js 6.4.299, locally bundled worker, loaded only for a PDF, no CDN, CSP unchanged. | Core byte preview + build emits the local worker; **not visually verified** (no display). |
| 5.3 open in your editor, save back | Private temp folder (0700/0600, real name), `notify` 8.2.1 watcher with 1 s debounce and 1 s poll fallback, SHA-256 comparison, in-place and rename saves, editor side files ignored, lock-gone-10 s and 12 h limits, final sync + zero-overwrite cleanup, cleanup at lock/exit/start, second open reuses the session. | Fake editors: in-place, write-temp-and-rename, delete; identical-save; second-open; cleanup tests. Real Word was not available. |
| 5.9 version history | List, export any version, restore as a new version, prune to the newest 25 (never current), visible note. | `versions_are_pruned_to_twenty_five_and_restore_never_destroys`, `an_identical_new_version_is_not_created`. |
| 5.4 DOCX/ODT preview | Rust conversion to a narrow HTML subset + whitelist sanitizer (scripts, handlers, remote images, links removed); app styles. | `docx_becomes_clean_html`, `odt_becomes_clean_html…`, sanitizer tests (script/onerror/remote image/javascript link/table spans). |
| 5.5 text extraction and search | PDF (pdf-extract), DOCX, ODT, XLSX/ODS (calamine), PPTX/ODP (zip + XML); ZIP caps; 64 MB extraction input; 2M-char text cap; desktop reads bytes under the lock and parses outside it; `document_fts` and `document_chunks`; re-extract on version change; removed on trash/purge. | PDF fixture, DOCX/ODT/PPTX/ODP extraction tests, ODS/XLSX table+text tests, zip-bomb caps, batch split API test, full-text and semantic-hit tests. |
| 5.6 through the door | `documents:read`, folder allow-list (ids/names, subfolders; top level excluded when set), `list_documents`, `search_documents`, `get_document_text`, three HTTP routes, logged, capped, no bytes/paths, Private `not_found`; Life snippets and `get_page` redact names. | `door::documents` tests, Life private-document redaction test, HTTP end-to-end test, registry scope/routes test, Keys isolation test. |
| 5.7 folders, tags, links | Nested folders (create/rename/move/delete), tags, rename/move, Private, trash with 30-day restore and forever-delete that removes blobs; `[[` links pages and documents; both Markdown converters render `[[Name]]`; shared fixture. | Folder/tag/trash tests, `documents.json`/`.md` fixture through both converters, frontend model tests. |
| 5.8 images, spreadsheets, slides | Image bytes through a Rust command and a `data:` URL; XLSX/ODS read-only tables capped at 2000×50 with a note; PPTX/ODP externally only. | `image_types_are_judged_by_their_bytes`, ODS/XLSX table test; not visually verified. |

## Checks (from the repo root, final tree)

- `cargo fmt --all --check` — pass.
- `cargo clippy --workspace --all-targets -- -D warnings` — pass.
- `cargo test --workspace` — pass (377 core, 44 desktop lib, 7 HTTP, 7 projects-locked, 2 MCP, plus others).
- `pnpm typecheck` — pass.
- `pnpm lint` — pass.
- `pnpm test` — pass (127 desktop, 5 connectors; includes the new converter fixture and documents model tests).
- `pnpm build` — pass; pdf.js is a lazy chunk and its worker is a local asset.
- `cargo test -p horus-desktop --lib` 30 times — zero failures.

## New dependencies (exact pins, all at least two weeks old on 14 November 2026)

- `horus-core`: `calamine = "=0.37.0"` (18 Oct 2026), `pdf-extract = "=0.12.1"` (16 Sep 2026), `quick-xml = "=0.42.0"` (22 Aug 2026), `zip = "=9.1.3"` with `deflate` (27 Oct 2026).
- `horus-desktop`: `notify = "=8.2.1"` (25 Oct 2026).
- Desktop npm: `pdfjs-dist = "6.4.299"` exact (3 Oct 2026). Its optional native `@napi-rs/canvas-linux-x64-gnu` is in the lockfile only for Node tooling and is not bundled.

## Deviations and limits

1. **DOCX/ODT conversion is in Rust**, not mammoth; the brief allowed either. The sanitizer is Rust and tested directly.
2. **The sanitized HTML is rendered in a container in the app's own DOM**, not an iframe. The file cannot inject scripts (whitelist + escaping, no attributes but numeric spans) and the CSP is unchanged; an `srcdoc` iframe risked needing a `frame-src` change. This is the closest "sandboxed container" without loosening the CSP.
3. **Documents use their own index tables** (`document_fts`, `document_chunks`) rather than appending to the page `page_sources` hook. A document is not a page and must never appear through a Life tool; Ctrl+K and "by meaning" merge both sources in the UI.
4. **Extraction and previews are capped at 64 MB.** A larger file is still stored, exported and opened in the outside editor, but Horus refuses to preview it or extract its text, with a clear message; the 100 MB store cap is unaffected.
5. **The editing banner does not name the application** because the system's default handler is not known without querying desktop files; it says "Open in your editor as <file>" and that changes are saved automatically.
6. **Not verified without a display**: the PDF.js render, native file dialogs, launching the system editor, drag-and-drop, and the visual screens. The logic beneath each is covered by core and loopback tests. **Word's real save behaviour was not tested**; only fake editors that save in place and that write a temp file then rename over the original.
7. **Embedded pictures inside DOCX/ODT are not shown** in the HTML preview: the sanitizer removes all pictures, which is how remote images are kept out. Text, headings, lists and tables show.
8. **`[[document]]` links export as `[[Name]]`** as required, but a Markdown re-import resolves `[[Name]]` to a page; documents are not reconstructed from Markdown. Document links are created in the editor.
9. **Export writes directly to the chosen path**; a failed decrypt could leave a partial file. The bytes written for a successful export are the original, proven by hash.
10. **A scanned PDF with no text layer extracts no words** (it is still stored, previewed and exported).
11. **Backup store copy happens after the database snapshot**: a version added during the copy is an unreferenced extra blob (harmless); a purge racing a backup could leave a metadata reference without its blob.
12. **No `changes_since` entries for documents**: the change feed is the Life page feed; documents are reachable through `list_documents`, `search_documents` and `get_document_text`, which is what the brief asks for.
