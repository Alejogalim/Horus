# Graph Report - Horus  (2026-11-14)

## Corpus Check
- 115 files · ~84,944 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 46 file(s) not represented in the graph (top: .toml 43, (none) 2, .css 1)
- WARNING: 46 of 163 files seen (28%) have no supported extractor and are missing from this graph entirely. It may look complete while representing only part of the codebase.

## Summary
- 1418 nodes · 3128 edges · 80 communities (66 shown, 14 thin omitted)
- Extraction: 97% EXTRACTED · 3% INFERRED · 0% AMBIGUOUS · INFERRED: 90 edges (avg confidence: 0.87)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `b582bcd4`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- vault/mod.rs
- IpcResult
- Graph.tsx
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
- commands.rs
- Milestone 1 build notes: who builds what
- Shell.tsx
- Plan for v0.3: Projects features, smooth motion, UI bug sweep
- AppState
- tour.ts
- graphModel.test.ts
- .create_with_params
- ProjectsScreen.tsx
- graphModel.ts
- saveIndicator.ts
- project_add
- FileTree.tsx
- parse_project_id
- vault_status_of
- project_git
- Review of a98e4d2 + a0b4868 (read only; I did not run cargo/pnpm tests or the app)
- Fixes after trying Milestone 1 (14 November 2026)
- project_entries
- page_load
- project_files

## God Nodes (most connected - your core abstractions)
1. `AppState` - 66 edges
2. `IpcResult` - 55 edges
3. `Workspace` - 27 edges
4. `ProjectsScreen` - 23 edges
5. `Icon()` - 23 edges
6. `react` - 22 edges
7. `Shell()` - 20 edges
8. `Graph()` - 19 edges
9. `vitest` - 19 edges
10. `ProjectPage()` - 18 edges

## Surprising Connections (you probably didn't know these)
- `Section C: UI bug sweep` --references--> `saveAll()`  [INFERRED]
  docs/plans/v0.3.md → apps/desktop/src/lib/saveRegistry.ts
- `Section A: Projects screen` --references--> `Workspace`  [INFERRED]
  docs/plans/v0.3.md → apps/desktop/src/app/Shell.tsx
- `Graph builder: pieces 1.13, 1.14, 1.15, 1.16` --references--> `Graph()`  [INFERRED]
  docs/plans/m1.md → apps/desktop/src/features/projects/Graph.tsx
- `Map builder: pieces 1.17 and 1.18` --references--> `Graph()`  [INFERRED]
  docs/plans/m1.md → apps/desktop/src/features/projects/Graph.tsx
- `Builder 1: Motion (Section B items 1, 2, 4 and C item 6)` --references--> `Graph()`  [INFERRED]
  docs/plans/v0.3.md → apps/desktop/src/features/projects/Graph.tsx

## Import Cycles
- 2-file cycle: `crates/horus-core/src/domain/mod.rs -> crates/horus-core/src/domain/projects.rs -> crates/horus-core/src/domain/mod.rs`
- 2-file cycle: `crates/horus-core/src/domain/backup.rs -> crates/horus-core/src/domain/mod.rs -> crates/horus-core/src/domain/backup.rs`
- 2-file cycle: `crates/horus-core/src/domain/index.rs -> crates/horus-core/src/domain/mod.rs -> crates/horus-core/src/domain/index.rs`
- 3-file cycle: `crates/horus-core/src/domain/mod.rs -> crates/horus-core/src/domain/summary.rs -> crates/horus-core/src/domain/projects.rs -> crates/horus-core/src/domain/mod.rs`
- 3-file cycle: `crates/horus-core/src/domain/mod.rs -> crates/horus-core/src/domain/preview.rs -> crates/horus-core/src/domain/projects.rs -> crates/horus-core/src/domain/mod.rs`

## Communities (80 total, 14 thin omitted)

### Community 0 - "vault/mod.rs"
Cohesion: 0.07
Nodes (62): a_new_recovery_key_replaces_the_old_one(), a_vault_from_before_recovery_keys_still_opens_and_can_get_one(), AAD_DOMAIN, change_passphrase(), changing_the_passphrase_keeps_the_same_database_key(), claim_new_file(), copy_header(), create() (+54 more)

### Community 1 - "IpcResult"
Cohesion: 0.16
Nodes (29): app_close_ready(), backup_list(), backup_now(), backup_restore(), BackupDto, IpcResult, page_append_update(), page_backlinks() (+21 more)

### Community 2 - "Graph.tsx"
Cohesion: 0.15
Nodes (18): Body, EDGE_LENGTH, LINK_LENGTH, MASS, Props, RADIUS, GraphControls(), LegendItem (+10 more)

### Community 3 - "Error"
Cohesion: 0.12
Nodes (10): a_typo_is_caught_by_the_checksum(), ALPHABET, CHECK_DOMAIN, CHECK_LEN, ENCODED_CHARS, GROUP, RecoveryKey, SECRET_LEN (+2 more)

### Community 4 - "index.rs"
Cohesion: 0.08
Nodes (22): extract(), Extracted, FRAGMENT, fts_query(), INDEX_BATCH, index_refreshes_in_batches_of_fifty(), links_give_backlinks_and_graph_edges(), MAX_SEARCH_RESULTS (+14 more)

### Community 5 - "desktop/package.json"
Cohesion: 0.12
Nodes (17): devDependencies, eslint@^10.14.0, happy-dom@^21.0.4, tailwindcss@^4.3.5, @tauri-apps/cli@^2.12.4, @types/node@^26.6.6, @types/react-dom@^19.3.0, typescript@^6.0.3 (+9 more)

### Community 6 - "ipc.ts"
Cohesion: 0.05
Nodes (42): base64ToBytes(), bytesToBase64(), BackupDto, ChangedFileDto, commands, CommitDto, ErrorCode, FileEntryDto (+34 more)

### Community 7 - "Horus — Architecture Plan"
Cohesion: 0.06
Nodes (30): 10. Sync (after the single-device app works), 11. Quality practices, 12. Roadmap, 13. Open questions, 14. Revision log, 1. What Horus is, 2. Security model, 3. System architecture (+22 more)

### Community 8 - "session.rs"
Cohesion: 0.15
Nodes (12): a_failed_unlock_releases_the_slot(), Begin, AlreadyUnlocked, Started, Busy, concurrent_unlocks_are_serialised(), DropFlag, Inner (+4 more)

### Community 9 - "Workspace"
Cohesion: 0.22
Nodes (11): append_and_load_round_trip_including_compaction(), auto_compacts_at_threshold(), clean_title(), ensure_page(), Hlc, old_trash_is_purged_when_the_vault_opens(), pages_nest_and_the_trash_follows_the_tree(), pages_trashed_separately_in_the_same_millisecond_stay_separate() (+3 more)

### Community 10 - "Error"
Cohesion: 0.05
Nodes (53): a_backup_restores_the_vault_as_it_was(), BACKUP_DIR, BACKUP_INTERVAL_MS, BackupInfo, backups_dir(), BACKUPS_KEPT, create(), list_backups() (+45 more)

### Community 11 - "Horus connectors"
Cohesion: 0.08
Nodes (22): 1. `ical`: calendar links (covers Vklass and Google Calendar), 2. `google-sheets`: the IB deadlines sheet, 3. `google-classroom`: assignments and announcements, Google sign-in, Horus connectors, Not possible: Vklass messages, Set up (5 minutes), Three rules that are easy to break (+14 more)

### Community 12 - "extensions.ts"
Cohesion: 0.12
Nodes (22): @tiptap/pm@^3.33.1, BlockKeys, Callout, CalloutTone, Commands, currentBlock(), duplicateBlock(), Highlight (+14 more)

### Community 13 - "UnlockScreen.tsx"
Cohesion: 0.13
Nodes (18): App(), View, Eye(), HorusMark(), LONG, Props, SHORT, IconName (+10 more)

### Community 14 - "PageEditor.tsx"
Cohesion: 0.15
Nodes (19): @tiptap/core@^3.33.1, normalizeUrl(), pageLinkQuery(), countWords(), DATE_FORMAT, fit(), Floating, FROM_BACKEND (+11 more)

### Community 15 - "domain/mod.rs"
Cohesion: 0.11
Nodes (16): clock_resumes_after_the_newest_stored_hlc(), COMPACT_AFTER_UPDATES, compact_in(), dir_contains(), DocParts, insert_update(), MAX_TITLE_CHARS, MAX_UPDATE_BYTES (+8 more)

### Community 16 - "ErrorCode"
Cohesion: 0.10
Nodes (16): ErrorCode, Busy, Corrupt, Internal, InvalidInput, Locked, NoApp, NoRecoveryKey (+8 more)

### Community 17 - "projects.rs"
Cohesion: 0.18
Nodes (15): a_gitignored_entry_is_not_listed(), a_project_lists_its_folder_without_noise(), ensure_project(), FileEntry, gitignore_rules(), is_gitignored(), list_dir(), listing_cannot_leave_the_project_folder() (+7 more)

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
Cohesion: 0.17
Nodes (12): ipc, CLOSE_BLOCKED, installCloseHandler(), saveAll(), Saver, savers, Window, apply() (+4 more)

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
Cohesion: 0.21
Nodes (12): Workspace, daysLeft(), EditorSkeleton(), LifeScreen, PageEditor, SHORT_DATE, Props, Page (+4 more)

### Community 28 - "src-tauri/src/lib.rs"
Cohesion: 0.17
Nodes (6): CLOSE_GRACE, data_dir(), on_drag_drop(), on_window_event(), run(), specta_builder()

### Community 29 - "VaultPanel.tsx"
Cohesion: 0.23
Nodes (14): Icon(), BACKUP_DATE, Note, Props, size(), Status(), VaultPanel(), AUTO_LOCK_CHOICES (+6 more)

### Community 30 - "Horus roadmap"
Cohesion: 0.10
Nodes (20): 1A. The dashboard, 1B. Tree and preview, 1C. A graph worth looking at, 2A. Your own events first, 2B. Connectors, 2C. Reminders, 2D. Ideas for a student, Decisions already made (+12 more)

### Community 31 - "updateBatcher.ts"
Cohesion: 0.20
Nodes (6): PageEditor, readingTime(), registerSaver(), createUpdateBatcher(), UpdateBatcher, UpdateBatcherOptions

### Community 32 - "ProjectPage.tsx"
Cohesion: 0.07
Nodes (65): compareNames(), countLabel(), formatBytes(), isPinned(), MONTHS, orderProjects(), percentOf(), ProjectPrefs (+57 more)

### Community 33 - "check.ts"
Cohesion: 0.23
Nodes (11): checkConnector(), call(), CheckOptions, eventProblems(), issuesOf(), Output, Report, Step (+3 more)

### Community 34 - "Connector contract (version 1)"
Cohesion: 0.18
Nodes (10): Changing the contract, Connector contract (version 1), Errors, Events, Fields, How Horus talks to a connector, Notifications, Rules (+2 more)

### Community 35 - "store/mod.rs"
Cohesion: 0.16
Nodes (6): key(), MIGRATIONS, opens_migrates_and_reopens(), Store, wrong_key_is_rejected(), DatabaseKey

### Community 36 - "cli.ts"
Cohesion: 0.22
Nodes (7): argv, cmdAt, config, configPath, root, takeFlag(), usage()

### Community 37 - "scripts"
Cohesion: 0.20
Nodes (9): name, packageManager, private, scripts, build, dev, lint, test (+1 more)

### Community 38 - "CommandPalette.tsx"
Cohesion: 0.53
Nodes (4): Entry, PaletteItem, Props, SearchHit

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
Cohesion: 0.29
Nodes (5): @tiptap/extension-collaboration@^3.33.1, @tiptap/starter-kit@^3.33.1, FROM_BACKEND, @tiptap/extension-collaboration, @tiptap/starter-kit

### Community 52 - "git.rs"
Cohesion: 0.14
Nodes (23): a_plain_folder_has_no_git_info(), an_empty_repository_shows_its_branch_and_no_commits(), ChangedFile, Commit, git(), git_available(), git_info(), git_runs_fsmonitor() (+15 more)

### Community 53 - "summary.rs"
Cohesion: 0.12
Nodes (22): SKIPPED_DIRS, a_nested_gitignore_applies_to_its_own_folder(), a_symlinked_readme_is_not_read(), DATA_LANGUAGES, FileInfo, folder_modified_ms(), folder_summary(), is_skipped_dir() (+14 more)

### Community 55 - "commands.rs"
Cohesion: 0.07
Nodes (36): is_desktop_id(), is_external_url(), is_text_file(), MAX_DROPPED_IMAGE_BYTES, MAX_EXPORT_BYTES, MAX_URL_CHARS, only_plain_desktop_ids_reach_gtk_launch(), only_web_and_mail_links_are_opened() (+28 more)

### Community 56 - "Milestone 1 build notes: who builds what"
Cohesion: 0.15
Nodes (13): readImage(), p(), 1A. The dashboard, 1B. Tree and preview, Backend builder: pieces 1.2 and 1.3, Backend builder: pieces 1.7, 1.10 (reading) and the file list for 1.11 and 1.12, Backend fixer, Fixes after the review (+5 more)

### Community 57 - "Shell.tsx"
Cohesion: 0.24
Nodes (12): Section, Shell(), sortPages(), CommandPalette(), GROUPS, ShortcutSheet(), sameProjects(), setPageTitles() (+4 more)

### Community 58 - "Plan for v0.3: Projects features, smooth motion, UI bug sweep"
Cohesion: 0.17
Nodes (12): ParticleField(), Builder 1: Motion (Section B items 1, 2, 4 and C item 6), Builder 2: Responsiveness and bug sweep (Section B item 3 and C items 1–5), Done means, Plan for v0.3: Projects features, smooth motion, UI bug sweep, Review (at the end), Rules for every section, Section B: Motion and responsiveness (+4 more)

### Community 59 - "AppState"
Cohesion: 0.15
Nodes (12): AppState, cached_walk(), CachedSummary, LanguageDto, project_summary(), ProjectSummaryDto, ReadmeDto, vault_create() (+4 more)

### Community 60 - "tour.ts"
Cohesion: 0.25
Nodes (10): BLOCKS, findTourNote(), fragmentText(), isTourTitle(), normalizeRelPath(), parseTour(), parseTourState(), 2. Findings, most severe first (+2 more)

### Community 61 - "graphModel.test.ts"
Cohesion: 0.14
Nodes (16): fileDetail(), Graph(), isTree(), entryParts(), folderSlot(), languageLabel(), languageOf(), languageSlot() (+8 more)

### Community 64 - "ProjectsScreen.tsx"
Cohesion: 0.18
Nodes (15): FocusTarget, foldersIn(), pageSignature(), pagesOfTag(), sameEntries(), samePageGraph(), Show, Target (+7 more)

### Community 66 - "graphModel.ts"
Cohesion: 0.17
Nodes (14): buildGraph(), Built, EdgeKind, firstMatch(), LANGUAGE_EXTENSIONS, LANGUAGE_LABEL, LANGUAGE_SLOT, LanguageKey (+6 more)

### Community 67 - "saveIndicator.ts"
Cohesion: 0.37
Nodes (10): SaveIndicator(), advance(), nextWake(), NO_MARKS, SAVED_SHOW_MS, SaveMarks, SaveNotice, saveNotice() (+2 more)

### Community 68 - "project_add"
Cohesion: 0.21
Nodes (9): export_file_name(), export_markdown(), export_names_cannot_leave_the_chosen_folder(), index_stale_pages(), pick_folder(), project_add(), project_list(), ProjectDto (+1 more)

### Community 69 - "FileTree.tsx"
Cohesion: 0.38
Nodes (9): Arrow(), FileTree(), FolderGlyph(), Row, rowsOf(), TreeProps, entryNode(), projectNode() (+1 more)

### Community 70 - "parse_project_id"
Cohesion: 0.24
Nodes (7): parse_project_id(), project_read_image(), project_read_text(), project_relink(), project_remove(), project_rename(), TextPreviewDto

### Community 71 - "vault_status_of"
Cohesion: 0.29
Nodes (7): locked_state_rejects_data_access(), vault_status(), vault_status_of(), VaultStatus, Locked, NoVault, Unlocked

### Community 72 - "project_git"
Cohesion: 0.40
Nodes (4): ChangedFileDto, CommitDto, GitInfoDto, project_git()

### Community 73 - "Review of a98e4d2 + a0b4868 (read only; I did not run cargo/pnpm tests or the app)"
Cohesion: 0.33
Nodes (5): 1. Each problem, 2. Security (all verified by reading), 3. Correctness, Findings, most severe first, Review of a98e4d2 + a0b4868 (read only; I did not run cargo/pnpm tests or the app)

### Community 74 - "Fixes after trying Milestone 1 (14 November 2026)"
Cohesion: 0.40
Nodes (4): Builder L: Life blinking (problem 3), Builder P: Projects (problems 1 and 2), Done means, Fixes after trying Milestone 1 (14 November 2026)

## Knowledge Gaps
- **44 isolated node(s):** `NoVault`, `Locked`, `Unlocked`, `System`, `TextDefault` (+39 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 488 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **14 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `vitest` connect `vite.config.ts` to `ProjectPage.tsx`, `Graph.tsx`, `saveIndicator.ts`, `ipc.ts`, `contract.test.ts`, `PageEditor.tsx`, `ref_vitest`, `VaultPanel.tsx`, `dependencies`, `markdown.ts`, `LifeScreen.tsx`, `tour.ts`, `graphModel.test.ts`?**
  _High betweenness centrality (0.050) - this node is a cross-community bridge._
- **What connects `NoVault`, `Locked`, `Unlocked` to the rest of the system?**
  _44 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `vault/mod.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.06788128122245078 - nodes in this community are weakly interconnected._
- **Why does `react` connect `UnlockScreen.tsx` to `ProjectPage.tsx`, `ProjectsScreen.tsx`, `Graph.tsx`, `saveIndicator.ts`, `CommandPalette.tsx`, `PageEditor.tsx`, `dependencies`, `Shell.tsx`, `Shell.tsx`, `LifeScreen.tsx`, `VaultPanel.tsx`?**
  _High betweenness centrality (0.028) - this node is a cross-community bridge._
- **Should `Graph.tsx` be split into smaller, more focused modules?**
  _Cohesion score 0.14624505928853754 - nodes in this community are weakly interconnected._
- **Why does `size()` connect `VaultPanel.tsx` to `Horus — Architecture Plan`?**
  _High betweenness centrality (0.022) - this node is a cross-community bridge._
- **Should `Error` be split into smaller, more focused modules?**
  _Cohesion score 0.11956521739130435 - nodes in this community are weakly interconnected._