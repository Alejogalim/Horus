# Graph Report - Horus  (2026-11-14)

## Corpus Check
- 87 files · ~55,008 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 41 file(s) not represented in the graph (top: .toml 38, (none) 2, .css 1)
- WARNING: 41 of 130 files seen (32%) have no supported extractor and are missing from this graph entirely. It may look complete while representing only part of the codebase.

## Summary
- 1084 nodes · 2280 edges · 57 communities (46 shown, 11 thin omitted)
- Extraction: 97% EXTRACTED · 3% INFERRED · 0% AMBIGUOUS · INFERRED: 65 edges (avg confidence: 0.86)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `2a6c2edd`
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
- projects.rs
- Horus connectors
- extensions.ts
- UnlockScreen.tsx
- PageEditor.tsx
- domain/mod.rs
- ErrorCode
- Error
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
- Store
- ref_vitest
- saveRegistry.ts
- check.ts
- Connector contract (version 1)
- .drop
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
- desktop/package.json
- horus-core
- pnpm-workspace.yaml
- UpdateBatcher
- typescript-eslint@^8.72.2

## God Nodes (most connected - your core abstractions)
1. `AppState` - 49 edges
2. `IpcResult` - 47 edges
3. `Workspace` - 27 edges
4. `Shell()` - 20 edges
5. `compilerOptions` - 18 edges
6. `KdfParams` - 17 edges
7. `unlock()` - 17 edges
8. `ProjectsScreen` - 16 edges
9. `Icon()` - 16 edges
10. `ErrorCode` - 16 edges

## Surprising Connections (you probably didn't know these)
- `Section A: Projects screen` --references--> `Workspace`  [INFERRED]
  docs/plans/v0.3.md → apps/desktop/src/app/Shell.tsx
- `Builder 1: Motion (Section B items 1, 2, 4 and C item 6)` --references--> `ParticleField()`  [INFERRED]
  docs/plans/v0.3.md → apps/desktop/src/components/ParticleField.tsx
- `Section B: Motion and responsiveness` --references--> `ParticleField()`  [INFERRED]
  docs/plans/v0.3.md → apps/desktop/src/components/ParticleField.tsx
- `Builder 1: Motion (Section B items 1, 2, 4 and C item 6)` --references--> `Graph()`  [INFERRED]
  docs/plans/v0.3.md → apps/desktop/src/features/projects/Graph.tsx
- `Section B: Motion and responsiveness` --references--> `Graph()`  [INFERRED]
  docs/plans/v0.3.md → apps/desktop/src/features/projects/Graph.tsx

## Import Cycles
- 2-file cycle: `crates/horus-core/src/domain/mod.rs -> crates/horus-core/src/domain/projects.rs -> crates/horus-core/src/domain/mod.rs`
- 2-file cycle: `crates/horus-core/src/domain/backup.rs -> crates/horus-core/src/domain/mod.rs -> crates/horus-core/src/domain/backup.rs`
- 2-file cycle: `crates/horus-core/src/domain/index.rs -> crates/horus-core/src/domain/mod.rs -> crates/horus-core/src/domain/index.rs`

## Communities (57 total, 11 thin omitted)

### Community 0 - "vault/mod.rs"
Cohesion: 0.06
Nodes (63): a_new_recovery_key_replaces_the_old_one(), a_vault_from_before_recovery_keys_still_opens_and_can_get_one(), AAD_DOMAIN, change_passphrase(), changing_the_passphrase_keeps_the_same_database_key(), claim_new_file(), copy_header(), create() (+55 more)

### Community 1 - "commands.rs"
Cohesion: 0.08
Nodes (67): app_close_ready(), AppState, backup_list(), backup_now(), backup_restore(), BackupDto, export_file_name(), export_markdown() (+59 more)

### Community 2 - "graphModel.ts"
Cohesion: 0.08
Nodes (45): Body, EDGE_LENGTH, FocusTarget, Graph(), isTree(), LINK_LENGTH, MASS, Props (+37 more)

### Community 3 - "Error"
Cohesion: 0.12
Nodes (10): a_typo_is_caught_by_the_checksum(), ALPHABET, CHECK_DOMAIN, CHECK_LEN, ENCODED_CHARS, GROUP, RecoveryKey, SECRET_LEN (+2 more)

### Community 4 - "index.rs"
Cohesion: 0.08
Nodes (19): extract(), Extracted, FRAGMENT, fts_query(), links_give_backlinks_and_graph_edges(), MAX_SEARCH_RESULTS, MAX_TAG_CHARS, PAGE_LINK (+11 more)

### Community 5 - "desktop/package.json"
Cohesion: 0.12
Nodes (17): devDependencies, eslint@^10.14.0, globals@^17.14.0, happy-dom@^21.0.4, tailwindcss@^4.3.5, @types/react@^19.3.0, @types/react-dom@^19.3.0, typescript@^6.0.3 (+9 more)

### Community 6 - "ipc.ts"
Cohesion: 0.08
Nodes (25): BackupDto, commands, ErrorCode, FileEntryDto, IpcError, PageDto, PageDto_Deserialize, PageDto_Serialize (+17 more)

### Community 7 - "Horus — Architecture Plan"
Cohesion: 0.06
Nodes (30): 10. Sync (after the single-device app works), 11. Quality practices, 12. Roadmap, 13. Open questions, 14. Revision log, 1. What Horus is, 2. Security model, 3. System architecture (+22 more)

### Community 8 - "session.rs"
Cohesion: 0.15
Nodes (13): a_failed_unlock_releases_the_slot(), Begin, AlreadyUnlocked, Started, Busy, concurrent_unlocks_are_serialised(), DropFlag, Inner (+5 more)

### Community 9 - "Workspace"
Cohesion: 0.24
Nodes (4): Hlc, open(), pages_nest_and_the_trash_follows_the_tree(), Workspace

### Community 10 - "projects.rs"
Cohesion: 0.15
Nodes (13): a_project_lists_its_folder_without_noise(), ensure_project(), FileEntry, list_dir(), listing_cannot_leave_the_project_folder(), MAX_DIR_ENTRIES, names(), ProjectSummary (+5 more)

### Community 11 - "Horus connectors"
Cohesion: 0.08
Nodes (22): 1. `ical`: calendar links (covers Vklass and Google Calendar), 2. `google-sheets`: the IB deadlines sheet, 3. `google-classroom`: assignments and announcements, Google sign-in, Horus connectors, Not possible: Vklass messages, Set up (5 minutes), Three rules that are easy to break (+14 more)

### Community 12 - "extensions.ts"
Cohesion: 0.12
Nodes (22): @tiptap/pm@^3.33.1, BlockKeys, Callout, CalloutTone, Commands, currentBlock(), duplicateBlock(), Highlight (+14 more)

### Community 13 - "UnlockScreen.tsx"
Cohesion: 0.14
Nodes (18): App(), View, Eye(), HorusMark(), LONG, Props, SHORT, Particle (+10 more)

### Community 14 - "PageEditor.tsx"
Cohesion: 0.12
Nodes (24): Image, normalizeUrl(), pageLinkQuery(), readImage(), countWords(), DATE_FORMAT, fit(), Floating (+16 more)

### Community 15 - "domain/mod.rs"
Cohesion: 0.13
Nodes (12): clean_title(), COMPACT_AFTER_UPDATES, compact_in(), dir_contains(), DocParts, MAX_TITLE_CHARS, MAX_UPDATE_BYTES, merge() (+4 more)

### Community 16 - "ErrorCode"
Cohesion: 0.11
Nodes (15): ErrorCode, Busy, Corrupt, Internal, InvalidInput, Locked, NoRecoveryKey, NotFound (+7 more)

### Community 17 - "Error"
Cohesion: 0.06
Nodes (41): a_backup_restores_the_vault_as_it_was(), BACKUP_DIR, BACKUP_INTERVAL_MS, BackupInfo, backups_dir(), BACKUPS_KEPT, create(), list_backups() (+33 more)

### Community 18 - "connectors/package.json"
Cohesion: 0.12
Nodes (21): devDependencies, eslint@^10.14.0, @eslint/js@^10.0.1, globals@^17.14.0, @types/node@^26.6.6, typescript@^6.0.3, typescript-eslint@^8.72.2, vitest@^5.1.0 (+13 more)

### Community 19 - "dependencies"
Cohesion: 0.11
Nodes (19): dependencies, @fontsource-variable/geist@^5.3.0, @fontsource-variable/geist-mono@^5.3.0, react@^19.3.1, @tauri-apps/api@^2.12.4, @tiptap/extension-list@^3.33.1, @tiptap/extension-table@^3.33.1, @tiptap/extensions@^3.33.1 (+11 more)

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
Cohesion: 0.16
Nodes (16): react-dom@^19.3.1, Section, Shell(), sortPages(), GROUPS, ShortcutSheet(), setPageTitles(), apply() (+8 more)

### Community 24 - "markdown.ts"
Cohesion: 0.19
Nodes (12): block(), blocks(), cellText(), DocNode, indent(), inline(), list(), MARK_WRAP (+4 more)

### Community 25 - "compilerOptions"
Cohesion: 0.11
Nodes (17): compilerOptions, isolatedModules, jsx, lib, module, moduleResolution, noEmit, noFallthroughCasesInSwitch (+9 more)

### Community 26 - "contract.ts"
Cohesion: 0.14
Nodes (15): ConnectorHandlers, Handler, In, Out, serveConnector(), CONTRACT_VERSION, dateOnly, dateTime (+7 more)

### Community 27 - "LifeScreen.tsx"
Cohesion: 0.22
Nodes (12): Workspace, daysLeft(), EditorSkeleton(), LifeScreen, PageEditor, SHORT_DATE, Page, pages (+4 more)

### Community 28 - "src-tauri/src/lib.rs"
Cohesion: 0.17
Nodes (6): CLOSE_GRACE, data_dir(), on_drag_drop(), on_window_event(), run(), specta_builder()

### Community 29 - "VaultPanel.tsx"
Cohesion: 0.25
Nodes (13): Icon(), BACKUP_DATE, Note, Props, size(), Status(), VaultPanel(), AUTO_LOCK_CHOICES (+5 more)

### Community 31 - "ref_vitest"
Cohesion: 0.12
Nodes (12): @tiptap/core@^3.33.1, @tiptap/extension-collaboration@^3.33.1, @tiptap/starter-kit@^3.33.1, FROM_BACKEND, base64ToBytes(), bytesToBase64(), createUpdateBatcher(), UpdateBatcherOptions (+4 more)

### Community 32 - "saveRegistry.ts"
Cohesion: 0.11
Nodes (18): ipc, CLOSE_BLOCKED, installCloseHandler(), saveAll(), Saver, savers, Window, Builder 1: Motion (Section B items 1, 2, 4 and C item 6) (+10 more)

### Community 33 - "check.ts"
Cohesion: 0.23
Nodes (11): checkConnector(), call(), CheckOptions, eventProblems(), issuesOf(), Output, Report, Step (+3 more)

### Community 34 - "Connector contract (version 1)"
Cohesion: 0.18
Nodes (10): Changing the contract, Connector contract (version 1), Errors, Events, Fields, How Horus talks to a connector, Notifications, Rules (+2 more)

### Community 35 - ".drop"
Cohesion: 0.31
Nodes (10): append_and_load_round_trip_including_compaction(), auto_compacts_at_threshold(), clock_resumes_after_the_newest_stored_hlc(), ensure_page(), insert_update(), old_trash_is_purged_when_the_vault_opens(), read_text(), rejects_bad_input() (+2 more)

### Community 36 - "cli.ts"
Cohesion: 0.22
Nodes (7): argv, cmdAt, config, configPath, root, takeFlag(), usage()

### Community 37 - "scripts"
Cohesion: 0.20
Nodes (9): name, packageManager, private, scripts, build, dev, lint, test (+1 more)

### Community 38 - "CommandPalette.tsx"
Cohesion: 0.27
Nodes (7): CommandPalette(), Entry, PaletteItem, Props, IconName, PATHS, SearchHit

### Community 39 - "PageSummary"
Cohesion: 0.28
Nodes (4): SearchHit, PageState, PageSummary, summary_from_row()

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
Cohesion: 0.40
Nodes (4): @tailwindcss/vite@^4.3.5, @vitejs/plugin-react@^6.3.0, @tailwindcss/vite, @vitejs/plugin-react

### Community 48 - "desktop/package.json"
Cohesion: 0.15
Nodes (12): @eslint/js@^10.0.1, @tauri-apps/cli@^2.12.4, @types/node@^26.6.6, vite@^8.3.8, @eslint/js, @types/node, name, private (+4 more)

## Knowledge Gaps
- **38 isolated node(s):** `horus-desktop`, `NoVault`, `Locked`, `Unlocked`, `Busy` (+33 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 395 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **11 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `Error` connect `Error` to `vault/mod.rs`, `Error`, `index.rs`, `projects.rs`, `domain/mod.rs`?**
  _High betweenness centrality (0.027) - this node is a cross-community bridge._
- **What connects `horus-desktop`, `NoVault`, `Locked` to the rest of the system?**
  _38 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `vault/mod.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.06017478152309613 - nodes in this community are weakly interconnected._
- **Why does `react` connect `UnlockScreen.tsx` to `graphModel.ts`, `CommandPalette.tsx`, `PageEditor.tsx`, `desktop/package.json`, `dependencies`, `Shell.tsx`, `LifeScreen.tsx`, `VaultPanel.tsx`?**
  _High betweenness centrality (0.025) - this node is a cross-community bridge._
- **Should `commands.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.07565543071161049 - nodes in this community are weakly interconnected._
- **Why does `size()` connect `VaultPanel.tsx` to `Horus — Architecture Plan`?**
  _High betweenness centrality (0.022) - this node is a cross-community bridge._
- **Should `graphModel.ts` be split into smaller, more focused modules?**
  _Cohesion score 0.08148148148148149 - nodes in this community are weakly interconnected._