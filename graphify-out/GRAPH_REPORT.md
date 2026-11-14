# Graph Report - Horus  (2026-11-14)

## Corpus Check
- 110 files · ~80,622 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 46 file(s) not represented in the graph (top: .toml 43, (none) 2, .css 1)
- WARNING: 46 of 158 files seen (29%) have no supported extractor and are missing from this graph entirely. It may look complete while representing only part of the codebase.

## Summary
- 1359 nodes · 3010 edges · 66 communities (57 shown, 9 thin omitted)
- Extraction: 97% EXTRACTED · 3% INFERRED · 0% AMBIGUOUS · INFERRED: 85 edges (avg confidence: 0.88)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `1aab8fe6`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- vault/mod.rs
- commands.rs
- graphModel.ts
- Error
- index.rs
- desktop/package.json
- ipc.ts
- Horus — Architecture Plan
- session.rs
- Workspace
- Error
- Horus connectors
- extensions.ts
- UnlockScreen.tsx
- PageEditor.tsx
- domain/mod.rs
- ErrorCode
- projects.rs
- connectors/package.json
- dependencies
- tauri.conf.json
- compilerOptions
- steps
- Shell.tsx
- markdown.ts
- compilerOptions
- contract.ts
- LifeScreen.tsx
- src-tauri/src/lib.rs
- VaultPanel.tsx
- Horus roadmap
- updateBatcher.ts
- ProjectPage.tsx
- check.ts
- Connector contract (version 1)
- store/mod.rs
- cli.ts
- scripts
- CommandPalette.tsx
- PageSummary
- desktop/eslint.config.js
- scripts
- zod
- contract.test.ts
- default.json
- scripts
- vite.config.ts
- build.rs
- ref_vitest
- horus-core
- pnpm-workspace.yaml
- git.rs
- summary.rs
- preview.rs
- Milestone 1 build notes: who builds what
- pageTitles.ts
- Plan for v0.3: Projects features, smooth motion, UI bug sweep
- parse_uuid
- tour.ts
- read_doc_parts
- .create_with_params

## God Nodes (most connected - your core abstractions)
1. `AppState` - 66 edges
2. `IpcResult` - 54 edges
3. `Workspace` - 27 edges
4. `Icon()` - 23 edges
5. `ProjectsScreen` - 22 edges
6. `react` - 21 edges
7. `Shell()` - 20 edges
8. `Graph()` - 19 edges
9. `vitest` - 18 edges
10. `Page` - 18 edges

## Surprising Connections (you probably didn't know these)
- `Section A: Projects screen` --references--> `Workspace`  [INFERRED]
  docs/plans/v0.3.md → apps/desktop/src/app/Shell.tsx
- `Graph builder: pieces 1.13, 1.14, 1.15, 1.16` --references--> `Graph()`  [INFERRED]
  docs/plans/m1.md → apps/desktop/src/features/projects/Graph.tsx
- `Map builder: pieces 1.17 and 1.18` --references--> `Graph()`  [INFERRED]
  docs/plans/m1.md → apps/desktop/src/features/projects/Graph.tsx
- `Builder 1: Motion (Section B items 1, 2, 4 and C item 6)` --references--> `Graph()`  [INFERRED]
  docs/plans/v0.3.md → apps/desktop/src/features/projects/Graph.tsx
- `Section B: Motion and responsiveness` --references--> `Graph()`  [INFERRED]
  docs/plans/v0.3.md → apps/desktop/src/features/projects/Graph.tsx

## Import Cycles
- 2-file cycle: `crates/horus-core/src/domain/mod.rs -> crates/horus-core/src/domain/projects.rs -> crates/horus-core/src/domain/mod.rs`
- 2-file cycle: `crates/horus-core/src/domain/index.rs -> crates/horus-core/src/domain/mod.rs -> crates/horus-core/src/domain/index.rs`
- 2-file cycle: `crates/horus-core/src/domain/backup.rs -> crates/horus-core/src/domain/mod.rs -> crates/horus-core/src/domain/backup.rs`
- 3-file cycle: `crates/horus-core/src/domain/mod.rs -> crates/horus-core/src/domain/summary.rs -> crates/horus-core/src/domain/projects.rs -> crates/horus-core/src/domain/mod.rs`
- 3-file cycle: `crates/horus-core/src/domain/mod.rs -> crates/horus-core/src/domain/preview.rs -> crates/horus-core/src/domain/projects.rs -> crates/horus-core/src/domain/mod.rs`

## Communities (66 total, 9 thin omitted)

### Community 0 - "vault/mod.rs"
Cohesion: 0.06
Nodes (63): a_new_recovery_key_replaces_the_old_one(), a_vault_from_before_recovery_keys_still_opens_and_can_get_one(), AAD_DOMAIN, change_passphrase(), changing_the_passphrase_keeps_the_same_database_key(), claim_new_file(), copy_header(), create() (+55 more)

### Community 1 - "commands.rs"
Cohesion: 0.05
Nodes (88): app_close_ready(), AppState, backup_list(), backup_now(), backup_restore(), BackupDto, cached_walk(), CachedSummary (+80 more)

### Community 2 - "graphModel.ts"
Cohesion: 0.05
Nodes (74): CommandPalette(), Arrow(), FileTree(), FolderGlyph(), Row, rowsOf(), TreeProps, Body (+66 more)

### Community 3 - "Error"
Cohesion: 0.12
Nodes (10): a_typo_is_caught_by_the_checksum(), ALPHABET, CHECK_DOMAIN, CHECK_LEN, ENCODED_CHARS, GROUP, RecoveryKey, SECRET_LEN (+2 more)

### Community 4 - "index.rs"
Cohesion: 0.08
Nodes (14): extract(), Extracted, FRAGMENT, fts_query(), INDEX_BATCH, MAX_SEARCH_RESULTS, MAX_TAG_CHARS, PAGE_LINK (+6 more)

### Community 5 - "desktop/package.json"
Cohesion: 0.11
Nodes (19): devDependencies, eslint@^10.14.0, happy-dom@^21.0.4, tailwindcss@^4.3.5, @tauri-apps/cli@^2.12.4, @types/node@^26.6.6, @types/react@^19.3.0, @types/react-dom@^19.3.0 (+11 more)

### Community 6 - "ipc.ts"
Cohesion: 0.05
Nodes (40): base64ToBytes(), bytesToBase64(), BackupDto, ChangedFileDto, commands, CommitDto, ErrorCode, FileEntryDto (+32 more)

### Community 7 - "Horus — Architecture Plan"
Cohesion: 0.06
Nodes (30): 10. Sync (after the single-device app works), 11. Quality practices, 12. Roadmap, 13. Open questions, 14. Revision log, 1. What Horus is, 2. Security model, 3. System architecture (+22 more)

### Community 8 - "session.rs"
Cohesion: 0.15
Nodes (12): a_failed_unlock_releases_the_slot(), Begin, AlreadyUnlocked, Started, Busy, concurrent_unlocks_are_serialised(), DropFlag, Inner (+4 more)

### Community 9 - "Workspace"
Cohesion: 0.23
Nodes (10): append_and_load_round_trip_including_compaction(), auto_compacts_at_threshold(), ensure_page(), Hlc, old_trash_is_purged_when_the_vault_opens(), pages_nest_and_the_trash_follows_the_tree(), pages_trashed_separately_in_the_same_millisecond_stay_separate(), read_text() (+2 more)

### Community 10 - "Error"
Cohesion: 0.08
Nodes (35): a_backup_restores_the_vault_as_it_was(), BACKUP_DIR, BackupInfo, backups_dir(), create(), list_backups(), only_the_newest_backups_are_kept_and_a_fresh_one_is_not_repeated(), pass() (+27 more)

### Community 11 - "Horus connectors"
Cohesion: 0.08
Nodes (22): 1. `ical`: calendar links (covers Vklass and Google Calendar), 2. `google-sheets`: the IB deadlines sheet, 3. `google-classroom`: assignments and announcements, Google sign-in, Horus connectors, Not possible: Vklass messages, Set up (5 minutes), Three rules that are easy to break (+14 more)

### Community 12 - "extensions.ts"
Cohesion: 0.19
Nodes (12): BlockKeys, Callout, CalloutTone, Commands, currentBlock(), duplicateBlock(), Highlight, Image (+4 more)

### Community 13 - "UnlockScreen.tsx"
Cohesion: 0.14
Nodes (18): App(), View, Eye(), HorusMark(), LONG, Props, SHORT, Particle (+10 more)

### Community 14 - "PageEditor.tsx"
Cohesion: 0.14
Nodes (19): normalizeUrl(), pageLinkQuery(), countWords(), DATE_FORMAT, fit(), Floating, FROM_BACKEND, MARKS (+11 more)

### Community 15 - "domain/mod.rs"
Cohesion: 0.10
Nodes (14): BACKUP_INTERVAL_MS, BACKUPS_KEPT, clock_resumes_after_the_newest_stored_hlc(), COMPACT_AFTER_UPDATES, dir_contains(), insert_update(), MAX_TITLE_CHARS, MAX_UPDATE_BYTES (+6 more)

### Community 16 - "ErrorCode"
Cohesion: 0.11
Nodes (15): ErrorCode, Busy, Corrupt, Internal, InvalidInput, Locked, NoRecoveryKey, NotFound (+7 more)

### Community 17 - "projects.rs"
Cohesion: 0.19
Nodes (13): clean_title(), a_project_lists_its_folder_without_noise(), ensure_project(), FileEntry, list_dir(), listing_cannot_leave_the_project_folder(), names(), ProjectSummary (+5 more)

### Community 18 - "connectors/package.json"
Cohesion: 0.12
Nodes (21): devDependencies, eslint@^10.14.0, @eslint/js@^10.0.1, globals@^17.14.0, @types/node@^26.6.6, typescript@^6.0.3, typescript-eslint@^8.72.2, vitest@^5.1.0 (+13 more)

### Community 19 - "dependencies"
Cohesion: 0.09
Nodes (29): dependencies, @fontsource-variable/geist@^5.3.0, @fontsource-variable/geist-mono@^5.3.0, highlight.js@^11.12.0, react@^19.3.1, react-dom@^19.3.1, @tauri-apps/api@^2.12.4, @tiptap/extension-list@^3.33.1 (+21 more)

### Community 20 - "tauri.conf.json"
Cohesion: 0.10
Nodes (20): app, security, windows, withGlobalTauri, build, beforeBuildCommand, beforeDevCommand, devUrl (+12 more)

### Community 21 - "compilerOptions"
Cohesion: 0.10
Nodes (19): compilerOptions, allowImportingTsExtensions, erasableSyntaxOnly, isolatedModules, lib, module, moduleResolution, noEmit (+11 more)

### Community 22 - "steps"
Cohesion: 0.11
Nodes (18): runs-on, steps, env, CARGO_TERM_COLOR, jobs, check, name, on (+10 more)

### Community 23 - "Shell.tsx"
Cohesion: 0.14
Nodes (19): Section, Shell(), sortPages(), GROUPS, ShortcutSheet(), ipc, CLOSE_BLOCKED, installCloseHandler() (+11 more)

### Community 24 - "markdown.ts"
Cohesion: 0.21
Nodes (12): block(), blocks(), cellText(), DocNode, indent(), inline(), list(), MARK_WRAP (+4 more)

### Community 25 - "compilerOptions"
Cohesion: 0.11
Nodes (17): compilerOptions, isolatedModules, jsx, lib, module, moduleResolution, noEmit, noFallthroughCasesInSwitch (+9 more)

### Community 26 - "contract.ts"
Cohesion: 0.14
Nodes (15): ConnectorHandlers, Handler, In, Out, serveConnector(), CONTRACT_VERSION, dateOnly, dateTime (+7 more)

### Community 27 - "LifeScreen.tsx"
Cohesion: 0.20
Nodes (13): Workspace, daysLeft(), EditorSkeleton(), LifeScreen, PageEditor, SHORT_DATE, Props, Page (+5 more)

### Community 28 - "src-tauri/src/lib.rs"
Cohesion: 0.17
Nodes (6): CLOSE_GRACE, data_dir(), on_drag_drop(), on_window_event(), run(), specta_builder()

### Community 29 - "VaultPanel.tsx"
Cohesion: 0.20
Nodes (15): Icon(), Props, RecoveryKeyCard(), BACKUP_DATE, Note, Props, size(), Status() (+7 more)

### Community 30 - "Horus roadmap"
Cohesion: 0.10
Nodes (20): 1A. The dashboard, 1B. Tree and preview, 1C. A graph worth looking at, 2A. Your own events first, 2B. Connectors, 2C. Reminders, 2D. Ideas for a student, Decisions already made (+12 more)

### Community 31 - "updateBatcher.ts"
Cohesion: 0.29
Nodes (3): createUpdateBatcher(), UpdateBatcher, UpdateBatcherOptions

### Community 32 - "ProjectPage.tsx"
Cohesion: 0.06
Nodes (66): compareNames(), countLabel(), formatBytes(), isPinned(), MONTHS, orderProjects(), percentOf(), ProjectPrefs (+58 more)

### Community 33 - "check.ts"
Cohesion: 0.23
Nodes (11): checkConnector(), call(), CheckOptions, eventProblems(), issuesOf(), Output, Report, Step (+3 more)

### Community 34 - "Connector contract (version 1)"
Cohesion: 0.18
Nodes (10): Changing the contract, Connector contract (version 1), Errors, Events, Fields, How Horus talks to a connector, Notifications, Rules (+2 more)

### Community 35 - "store/mod.rs"
Cohesion: 0.20
Nodes (5): key(), MIGRATIONS, opens_migrates_and_reopens(), Store, wrong_key_is_rejected()

### Community 36 - "cli.ts"
Cohesion: 0.22
Nodes (7): argv, cmdAt, config, configPath, root, takeFlag(), usage()

### Community 37 - "scripts"
Cohesion: 0.20
Nodes (9): name, packageManager, private, scripts, build, dev, lint, test (+1 more)

### Community 38 - "CommandPalette.tsx"
Cohesion: 0.31
Nodes (6): Entry, PaletteItem, Props, IconName, PATHS, SearchHit

### Community 39 - "PageSummary"
Cohesion: 0.32
Nodes (3): SearchHit, PageSummary, summary_from_row()

### Community 40 - "desktop/eslint.config.js"
Cohesion: 0.24
Nodes (8): @eslint/js@^10.0.1, eslint-plugin-react-hooks@^7.1.1, globals@^17.14.0, typescript-eslint@^8.72.2, @eslint/js, eslint-plugin-react-hooks, globals, typescript-eslint

### Community 41 - "scripts"
Cohesion: 0.29
Nodes (7): scripts, build, dev, lint, tauri, test, typecheck

### Community 42 - "zod"
Cohesion: 0.29
Nodes (7): dependencies, @modelcontextprotocol/client@^2.4.0, @modelcontextprotocol/server@^2.4.0, zod@^4.6.7, @modelcontextprotocol/client, @modelcontextprotocol/server, zod

### Community 43 - "contract.test.ts"
Cohesion: 0.38
Nodes (3): contractJsonSchema(), timed, target

### Community 44 - "default.json"
Cohesion: 0.33
Nodes (5): description, identifier, permissions, $schema, windows

### Community 45 - "scripts"
Cohesion: 0.33
Nodes (6): scripts, check, lint, schema, test, typecheck

### Community 46 - "vite.config.ts"
Cohesion: 0.25
Nodes (6): @tailwindcss/vite@^4.3.5, @vitejs/plugin-react@^6.3.0, vitest@^5.1.0, @tailwindcss/vite, @vitejs/plugin-react, vitest

### Community 48 - "ref_vitest"
Cohesion: 0.22
Nodes (7): @tiptap/core@^3.33.1, @tiptap/extension-collaboration@^3.33.1, @tiptap/starter-kit@^3.33.1, FROM_BACKEND, @tiptap/core, @tiptap/extension-collaboration, @tiptap/starter-kit

### Community 52 - "git.rs"
Cohesion: 0.14
Nodes (23): a_plain_folder_has_no_git_info(), an_empty_repository_shows_its_branch_and_no_commits(), ChangedFile, Commit, git(), git_available(), git_info(), git_runs_fsmonitor() (+15 more)

### Community 53 - "summary.rs"
Cohesion: 0.14
Nodes (19): a_symlinked_readme_is_not_read(), DATA_LANGUAGES, FileInfo, folder_modified_ms(), folder_summary(), keeps_only_the_five_biggest_languages_and_folds_the_rest_into_other(), language_of(), LanguageInfo (+11 more)

### Community 55 - "preview.rs"
Cohesion: 0.16
Nodes (15): BINARY_SNIFF_BYTES, flags_binary_files(), image_mime(), is_visible(), judges_pictures_by_their_magic_bytes(), MAX_IMAGE_BYTES, MAX_TEXT_BYTES, only_real_pictures_are_returned() (+7 more)

### Community 56 - "Milestone 1 build notes: who builds what"
Cohesion: 0.15
Nodes (13): readImage(), p(), 1A. The dashboard, 1B. Tree and preview, Backend builder: pieces 1.2 and 1.3, Backend builder: pieces 1.7, 1.10 (reading) and the file list for 1.11 and 1.12, Backend fixer, Fixes after the review (+5 more)

### Community 57 - "pageTitles.ts"
Cohesion: 0.19
Nodes (12): PageLink, PageEditor, readingTime(), EXPORT_PAGE, listeners, onPageTitles(), OPEN_PAGE, pageTitle() (+4 more)

### Community 58 - "Plan for v0.3: Projects features, smooth motion, UI bug sweep"
Cohesion: 0.18
Nodes (11): ParticleField(), Builder 1: Motion (Section B items 1, 2, 4 and C item 6), Builder 2: Responsiveness and bug sweep (Section B item 3 and C items 1–5), Done means, Plan for v0.3: Projects features, smooth motion, UI bug sweep, Review (at the end), Rules for every section, Section B: Motion and responsiveness (+3 more)

### Community 59 - "parse_uuid"
Cohesion: 0.32
Nodes (7): index_refreshes_in_batches_of_fifty(), links_give_backlinks_and_graph_edges(), page_update(), search_finds_content_and_titles_and_follows_edits(), Workspace, workspace(), parse_uuid()

### Community 60 - "tour.ts"
Cohesion: 0.36
Nodes (8): BLOCKS, findTourNote(), fragmentText(), isTourTitle(), normalizeRelPath(), parseTour(), parseTourState(), yjs

### Community 61 - "read_doc_parts"
Cohesion: 0.38
Nodes (5): compact_in(), DocParts, merge(), PageState, read_doc_parts()

## Knowledge Gaps
- **38 isolated node(s):** `NoVault`, `Locked`, `Unlocked`, `Busy`, `Corrupt` (+33 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 468 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **9 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `vitest` connect `vite.config.ts` to `ProjectPage.tsx`, `graphModel.ts`, `ipc.ts`, `contract.test.ts`, `PageEditor.tsx`, `ref_vitest`, `dependencies`, `markdown.ts`, `LifeScreen.tsx`, `tour.ts`, `VaultPanel.tsx`?**
  _High betweenness centrality (0.052) - this node is a cross-community bridge._
- **What connects `NoVault`, `Locked`, `Unlocked` to the rest of the system?**
  _38 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `vault/mod.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.062434691745036575 - nodes in this community are weakly interconnected._
- **Why does `react` connect `UnlockScreen.tsx` to `ProjectPage.tsx`, `graphModel.ts`, `CommandPalette.tsx`, `PageEditor.tsx`, `dependencies`, `Shell.tsx`, `LifeScreen.tsx`, `VaultPanel.tsx`?**
  _High betweenness centrality (0.030) - this node is a cross-community bridge._
- **Should `commands.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.05236845394325709 - nodes in this community are weakly interconnected._
- **Why does `size()` connect `VaultPanel.tsx` to `Horus — Architecture Plan`?**
  _High betweenness centrality (0.020) - this node is a cross-community bridge._
- **Should `graphModel.ts` be split into smaller, more focused modules?**
  _Cohesion score 0.05389876880984952 - nodes in this community are weakly interconnected._