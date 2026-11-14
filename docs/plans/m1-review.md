# Horus review: Milestone 0 and Milestone 1

Branch `feature/projects-dashboard`. Read-only review; no files changed.

Checked: `pnpm test` (13 files, 59 tests pass). NOT run: cargo fmt/clippy/test (cargo test rewrites `bindings.ts`, which this review must not do), pnpm build, and the app itself. Everything below comes from reading the code. Items I could not confirm by running are marked (reading only).

## 1. Plan check

| # | Status | Evidence |
|---|---|---|
| 0.1 | done | `LifeScreen.tsx` (3ea1fca) sums `offsetTop` up to the list; `.pages` is `position: relative` (index.css:507), so the loop stops at the list |
| 0.2 | done | `dabae01` Merge pull request #3 on main |
| 0.3 | partly | Rust reads dropped PNG/JPEG/GIF/WebP up to 1.5 MB and `PageEditor.tsx` inserts at `posAtCoords`. Missing: (a) a drop is not limited to the editor, so a picture dropped on the sidebar or topbar goes in at the cursor; (b) with no page open (Projects or blank Life) the picture is lost with no message, because `__horusDropImage` is unset and `images` was counted anyway (`lib.rs` drop handler); (c) type is judged by extension only, and the file is read in full before the size check (`dropped_image`) |
| 0.4 | done | `ParticleField.tsx`: draws every 33 ms, stops after 20 s without `pointermove`, restarts on move |
| 0.5 | partly | `index.rs` `INDEX_BATCH = 50`, `refresh_index_batch`, lock released between batches (`commands.rs` `refresh_index_in_batches`). Not "background": `search`, `page_backlinks` and `page_graph` still wait for every batch, and `Workspace::search` still calls the full `refresh_index()` inside the lock. Saves are not blocked; the first search still is slow |
| 1.1 | done | `ProjectCards.tsx`: name, path, changed time, files, size, language bar, notes count, branch + last commit, missing state with "Choose folder again"; Map tab in `ProjectsScreen.tsx:616-634` |
| 1.2 | partly | `summary.rs` `folder_summary` (skip list, 50k cap, README, languages top 5 + Other), cache in `commands.rs` `cached_walk` (folder mtime or 30 s), `spawn_blocking`. Missing: README excerpt follows symlinks (finding 2). Data formats (JSON/TOML/YAML/XML) are left out of the language bar, which the plan did not ask for |
| 1.3 | partly | `git.rs`: fixed args, `GIT_OPTIONAL_LOCKS=0`, 5 s deadline, None when git is missing. Missing: it runs with the repo's own config (finding 1), and a repo with no commits returns None instead of a branch (finding 4) |
| 1.4 | done | `ProjectPage.tsx`: README text, languages, commits, changes, notes, Open folder / New note / Map; rename and relink moved here |
| 1.5 | done | `dashboard.ts` stores only ids and the sort in localStorage; pin button and sort control in `ProjectCards.tsx` |
| 1.6 | done | `FileTree.tsx`, shares the `open` map with the Map (`ProjectsScreen.tsx:58`); folders with arrow, indent guides, icons by type |
| 1.7 | partly | `preview.rs` `read_text`: 256 KB cap, NUL sniff, canonicalize + starts_with, hidden/skipped names refused. Missing: the hidden/skipped rule is checked on the typed path, not the resolved one, so an in-project symlink gets around it (finding 3) |
| 1.8 | done | `PreviewPane.tsx` with line numbers, "Binary file", "Showing the first 256 KB", errors, Open button |
| 1.9 | done | `highlight.ts`: highlight.js core + 10 languages; `PreviewPane.tsx:139` is the only `dangerouslySetInnerHTML` and its input is hljs output; hljs token colours use theme tokens in index.css. Highlighting runs in render, unmemoised (finding 9) |
| 1.10 | done | `read_image` checks magic bytes (png/jpeg/gif/webp), 5 MB cap, no SVG, returns a data URL; shown in `PreviewPane.tsx` |
| 1.11 | done | Ctrl+P on the project page (`ProjectsScreen.tsx:301-326`) over the cached `files` list; `p` shortcut removed from `Shell.tsx`. The palette shows at most 40 rows (`CommandPalette.tsx:31`) |
| 1.12 | done | "Recently changed" panel, 10 newest by `modifiedAt` (`files.ts` `recentFiles`) |
| 1.13 | done | `Graph.tsx` `withinHops` + `FOCUS_FADE`, depth slider in `GraphControls.tsx`, Escape on the focused canvas, background click clears; positions are not touched |
| 1.14 | done | Language and folder colour modes, legend, ten `--g0..--g9` tokens in both themes (index.css:3016-3037) |
| 1.15 | partly | Files and labels fade in with zoom (`fileDetail`, `Graph.tsx:58`, 363). Missing: the edges to hidden files are still drawn at low zoom (edge loop `Graph.tsx:334` ignores `detail`), so the hairball of lines stays; hidden files are still simulated |
| 1.16 | partly | Priority-ordered, non-overlapping labels (`Graph.tsx:416-434`), larger text. Missing: "show all on hover" is only the hovered node's neighbours, not all labels; cost per frame (finding 8) |
| 1.17 | partly | `Treemap.tsx`: squarified, nested, zoom by click, breadcrumb, picker, click file opens preview. Hover and click hit-testing and drawing are in the wrong coordinate space (finding 2b below, listed as finding 5) |
| 1.18 | partly | `tour.ts`, Start tour on page and map, Next/Previous/End, test exists. Missing: formatted text breaks parsing (finding 6) |

## 2. Findings, most severe first

1. **Security: git runs a command from the project's own config.** `crates/horus-core/src/domain/git.rs:110-123` (`run_git`) and `:67-86`. `git status` honours `core.fsmonitor` (and `core.hooksPath`-style config) from the repo's `.git/config`. Trigger: add a cloned repo whose `.git/config` has `[core] fsmonitor = <command>`; opening the card or the project page runs it. This breaks "executing nothing from a project". Fix: pass `-c core.fsmonitor=false -c core.untrackedCache=false` (and `--no-optional-locks`) before the subcommand, or set `GIT_CONFIG_GLOBAL`/`GIT_CONFIG_SYSTEM` empty and `-c` those keys. High confidence from reading; git's behaviour is documented, not run here.

2. **Security: README is read through a symlink.** `summary.rs:252-278` (`readme_excerpt`). `root.join("README.md")` is opened with `File::open` and `metadata().is_file()`, both follow symlinks. Trigger: a project whose `README.md` is a symlink to `~/.ssh/id_rsa` or any file; the first 2 KB shows on the card and the project page. Fix: `symlink_metadata` and refuse symlinks, or canonicalize and require `starts_with(root)`.

3. **Security: hidden and skipped files can be previewed through an in-project symlink.** `preview.rs:39-62` (`resolve_file`). The `.`-prefix and `SKIPPED_DIRS` checks run on the typed path; the symlink target is only checked against `root`. Trigger: `notes.txt -> .env` (or `docs -> node_modules/x`) inside the project; `project_read_text` returns the `.env`. Needs the symlink to be requested by path (the tree and walk skip symlinks), so it is hard to reach from the UI but the command itself allows it. Fix: after `canonicalize`, re-run the hidden/skipped check on the path relative to `root`.

4. **Correctness: a repo with no commits shows no git info.** `git.rs:53-70`. `rev-parse --abbrev-ref HEAD` and `git log` both exit 128 in a fresh repo (checked with a temp repo), and `?` returns None, though the comment says an empty repo is handled. Trigger: `git init` a folder and add it. Fix: read the branch with `symbolic-ref --short HEAD`, and treat a failing `log` as an empty list.

5. **Correctness: size map hit-testing and drawing are in the wrong size.** `Treemap.tsx:226` measures `.treemap` (whole component including header and padding), while the canvas fills `.treemap-canvas-wrap` (index.css:3201-3214), which is smaller. The layout is drawn at the bigger size and then shrunk by CSS, and `cellAt` compares client offsets against the bigger layout. Trigger: open Map > Size map and hover near the bottom or right edge: the highlighted/clicked cell is not the one under the pointer; clicking can open the wrong file or folder. (reading only; not run.) Fix: observe `.treemap-canvas-wrap` instead of `.treemap`.

6. **Correctness: tour lines with formatting break.** `tour.ts:80-92` (`fragmentText`) uses `Y.XmlText.toString()`, which wraps marked text in tags. I confirmed with the repo's yjs: bold/code text comes back as `<code>src/main.rs ...</code>`. Trigger: a Tour note where the path is in code format (a likely way to write a path): the stop path becomes `<code>src/main.rs` and the node is not found. Fix: build the line from `toDelta()` inserts instead of `toString()`.

7. **Stale data on the project page.** `ProjectsScreen.tsx:158-175`: the file list (quick open, Recently changed) is read once per opened project, and `projectData.ts` reads summary/git once per project object. After "Choose folder again", or edits on disk while the page is open, the list, preview and git panels show the old folder until you leave and re-open. Fix: re-read `files` and clear `preview` when `openedProject.path` changes, and re-read on window focus.

8. **Slow rendering: graph cost grows with node count.** `Graph.tsx:416-434` places labels with a linear overlap scan per label and `measureText` per label every frame (O(n^2)), sorted every frame, while `graphSim.ts:36-60` is an O(n^2) pair loop that still includes files hidden by 1.15. With a few projects open (up to 400 entries per folder) the animation frames get heavy. The loop does go idle when cooled (`Graph.tsx:439-451`), and hover only repaints, so idle cost is fine. Fix: skip hidden files in `step` and in the edge loop, cache label widths, and cap labels per frame.

9. **Slow rendering: syntax highlighting on every render.** `PreviewPane.tsx:125` calls `highlight(...)` in `TextBody`'s render with no `useMemo`, on up to 256 KB of text, on the UI thread; any parent re-render (toast, `report`, poll updates) re-runs it, and the line gutter builds a string of every line each time. Fix: `useMemo` on `[preview.text, language]` and skip colouring above about 100 KB.

10. **Minor: git status output.** `git.rs:104-117` parses `status --porcelain` without `-z`: names with spaces or non-ASCII come back quoted/escaped, and renames show `old -> new` as one path; output is read unbounded and the whole list is sent to the webview (the page shows 20). Fix: use `-z` and stop reading after a few thousand entries.

11. **Minor: duplicate walks and large clones.** `commands.rs` `cached_walk`: when the cards call `project_summary` and the page calls `project_files` together on a cold cache, both miss and walk the folder twice; every hit clones the whole 50,000-entry `file_list` even for `project_summary`, which discards it. Fix: cache in an `Arc<FolderSummary>` and hold a per-project in-flight guard.

12. **Minor: dropped picture handling (0.3).** See table: silent loss when no page is open; whole file read before the 1.5 MB check; extension-only type. Fix: check `metadata().len()` first, sniff magic bytes (reuse `preview.rs` `image_mime`), and have the webview report when `__horusDropImage` is missing.

13. **Visual direction (uncertain).** The ten-hue graph palette (`index.css:3016-3037`) and treemap palette follow the roadmap ("about 10 hues"), but the saved direction is dark + red and elegant and rejected a colourful look; worth a look in the app.

No inline `<style>`, `backdrop-filter`, `filter: blur` or View Transitions were found in the Milestone 1 code. Each new command has one `allow-` entry in `build.rs`, `lib.rs` and `capabilities/default.json`, and the webview sends only a project id and a relative path. The only HTML injection point is `PreviewPane.tsx:139` with highlight.js output. `project_open` (existing code) refuses to launch executables and shows their folder.
