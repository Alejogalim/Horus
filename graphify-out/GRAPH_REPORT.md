# Graph Report - Horus  (2026-11-14)

## Corpus Check
- 88 files · ~58,145 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 41 file(s) not represented in the graph (top: .toml 38, (none) 2, .css 1)
- WARNING: 41 of 131 files seen (31%) have no supported extractor and are missing from this graph entirely. It may look complete while representing only part of the codebase.

## Summary
- 1105 nodes · 2300 edges · 57 communities (48 shown, 9 thin omitted)
- Extraction: 97% EXTRACTED · 3% INFERRED · 0% AMBIGUOUS · INFERRED: 65 edges (avg confidence: 0.86)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `5a76766c`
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
- backup.rs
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
- Horus roadmap
- updateBatcher.test.ts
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
- ref_vitest
- horus-core
- pnpm-workspace.yaml
- slashCommands.ts
- typescript-eslint@^8.72.2

## God Nodes (most connected - your core abstractions)
1. `AppState` - 49 edges
2. `IpcResult` - 47 edges
3. `Workspace` - 27 edges
4. `Shell()` - 20 edges
5. `compilerOptions` - 18 edges
6. `KdfParams` - 17 edges
7. `unlock()` - 17 edges
8. `Icon()` - 16 edges
9. `ErrorCode` - 16 edges
10. `create_steps()` - 16 edges

## Surprising Connections (you probably didn't know these)
- `Section A: Projects screen` --references--> `Workspace`  [INFERRED]
  docs/plans/v0.3.md → apps/desktop/src/app/Shell.tsx
- `Builder 2: Responsiveness and bug sweep (Section B item 3 and C items 1–5)` --references--> `toMarkdown()`  [INFERRED]
  docs/plans/v0.3.md → apps/desktop/src/lib/markdown.ts
- `Tables` --references--> `size()`  [INFERRED]
  docs/ARCHITECTURE.md → apps/desktop/src/features/vault/VaultPanel.tsx
- `Builder 2: Responsiveness and bug sweep (Section B item 3 and C items 1–5)` --references--> `saveAll()`  [INFERRED]
  docs/plans/v0.3.md → apps/desktop/src/lib/saveRegistry.ts
- `Section C: UI bug sweep` --references--> `saveAll()`  [INFERRED]
  docs/plans/v0.3.md → apps/desktop/src/lib/saveRegistry.ts

## Import Cycles
- 2-file cycle: `crates/horus-core/src/domain/mod.rs -> crates/horus-core/src/domain/projects.rs -> crates/horus-core/src/domain/mod.rs`
- 2-file cycle: `crates/horus-core/src/domain/backup.rs -> crates/horus-core/src/domain/mod.rs -> crates/horus-core/src/domain/backup.rs`
- 2-file cycle: `crates/horus-core/src/domain/index.rs -> crates/horus-core/src/domain/mod.rs -> crates/horus-core/src/domain/index.rs`

## Communities (57 total, 9 thin omitted)

### Community 0 - "vault/mod.rs"
Cohesion: 0.06
Nodes (64): missing_database_is_not_silently_recreated(), a_new_recovery_key_replaces_the_old_one(), a_vault_from_before_recovery_keys_still_opens_and_can_get_one(), AAD_DOMAIN, change_passphrase(), changing_the_passphrase_keeps_the_same_database_key(), claim_new_file(), copy_header() (+56 more)

### Community 1 - "commands.rs"
Cohesion: 0.08
Nodes (67): app_close_ready(), AppState, backup_list(), backup_now(), backup_restore(), BackupDto, export_file_name(), export_markdown() (+59 more)

### Community 2 - "graphModel.ts"
Cohesion: 0.06
Nodes (57): Workspace, ParticleField(), Body, EDGE_LENGTH, FocusTarget, Graph(), isTree(), LINK_LENGTH (+49 more)

### Community 3 - "Error"
Cohesion: 0.12
Nodes (10): a_typo_is_caught_by_the_checksum(), ALPHABET, CHECK_DOMAIN, CHECK_LEN, ENCODED_CHARS, GROUP, RecoveryKey, SECRET_LEN (+2 more)

### Community 4 - "index.rs"
Cohesion: 0.08
Nodes (19): extract(), Extracted, FRAGMENT, fts_query(), links_give_backlinks_and_graph_edges(), MAX_SEARCH_RESULTS, MAX_TAG_CHARS, PAGE_LINK (+11 more)

### Community 5 - "desktop/package.json"
Cohesion: 0.09
Nodes (29): devDependencies, eslint@^10.14.0, @eslint/js@^10.0.1, globals@^17.14.0, happy-dom@^21.0.4, tailwindcss@^4.3.5, @tauri-apps/cli@^2.12.4, @types/node@^26.6.6 (+21 more)

### Community 6 - "ipc.ts"
Cohesion: 0.08
Nodes (25): BackupDto, commands, ErrorCode, FileEntryDto, IpcError, PageDto, PageDto_Deserialize, PageDto_Serialize (+17 more)

### Community 7 - "Horus — Architecture Plan"
Cohesion: 0.06
Nodes (30): 10. Sync (after the single-device app works), 11. Quality practices, 12. Roadmap, 13. Open questions, 14. Revision log, 1. What Horus is, 2. Security model, 3. System architecture (+22 more)

### Community 8 - "session.rs"
Cohesion: 0.14
Nodes (13): a_failed_unlock_releases_the_slot(), Begin, AlreadyUnlocked, Started, Busy, concurrent_unlocks_are_serialised(), DropFlag, Inner (+5 more)

### Community 9 - "Workspace"
Cohesion: 0.21
Nodes (6): ensure_page(), Hlc, now_ms(), open(), pages_nest_and_the_trash_follows_the_tree(), Workspace

### Community 10 - "backup.rs"
Cohesion: 0.18
Nodes (16): a_backup_restores_the_vault_as_it_was(), BACKUP_DIR, BACKUP_INTERVAL_MS, BackupInfo, backups_dir(), BACKUPS_KEPT, create(), list_backups() (+8 more)

### Community 11 - "Horus connectors"
Cohesion: 0.08
Nodes (22): 1. `ical`: calendar links (covers Vklass and Google Calendar), 2. `google-sheets`: the IB deadlines sheet, 3. `google-classroom`: assignments and announcements, Google sign-in, Horus connectors, Not possible: Vklass messages, Set up (5 minutes), Three rules that are easy to break (+14 more)

### Community 12 - "extensions.ts"
Cohesion: 0.15
Nodes (15): BlockKeys, Callout, CalloutTone, Commands, currentBlock(), duplicateBlock(), Highlight, Image (+7 more)

### Community 13 - "UnlockScreen.tsx"
Cohesion: 0.15
Nodes (17): App(), View, Eye(), HorusMark(), LONG, Props, SHORT, Particle (+9 more)

### Community 14 - "PageEditor.tsx"
Cohesion: 0.14
Nodes (22): PageLink, readImage(), countWords(), DATE_FORMAT, fit(), Floating, FROM_BACKEND, MARKS (+14 more)

### Community 15 - "domain/mod.rs"
Cohesion: 0.13
Nodes (11): COMPACT_AFTER_UPDATES, compact_in(), dir_contains(), DocParts, MAX_TITLE_CHARS, MAX_UPDATE_BYTES, merge(), PageState (+3 more)

### Community 16 - "ErrorCode"
Cohesion: 0.11
Nodes (15): ErrorCode, Busy, Corrupt, Internal, InvalidInput, Locked, NoRecoveryKey, NotFound (+7 more)

### Community 17 - "Error"
Cohesion: 0.06
Nodes (38): clean_title(), a_project_lists_its_folder_without_noise(), ensure_project(), FileEntry, list_dir(), listing_cannot_leave_the_project_folder(), MAX_DIR_ENTRIES, names() (+30 more)

### Community 18 - "connectors/package.json"
Cohesion: 0.12
Nodes (21): devDependencies, eslint@^10.14.0, @eslint/js@^10.0.1, globals@^17.14.0, @types/node@^26.6.6, typescript@^6.0.3, typescript-eslint@^8.72.2, vitest@^5.1.0 (+13 more)

### Community 19 - "dependencies"
Cohesion: 0.10
Nodes (21): dependencies, @fontsource-variable/geist@^5.3.0, @fontsource-variable/geist-mono@^5.3.0, react@^19.3.1, @tauri-apps/api@^2.12.4, @tiptap/core@^3.33.1, @tiptap/extension-list@^3.33.1, @tiptap/extension-table@^3.33.1 (+13 more)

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
Cohesion: 0.18
Nodes (17): Section, Shell(), sortPages(), CommandPalette(), GROUPS, ShortcutSheet(), sameProjects(), OPEN_PAGE (+9 more)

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
Cohesion: 0.24
Nodes (10): daysLeft(), EditorSkeleton(), LifeScreen, PageEditor, SHORT_DATE, Props, Page, pages (+2 more)

### Community 28 - "src-tauri/src/lib.rs"
Cohesion: 0.17
Nodes (6): CLOSE_GRACE, data_dir(), on_drag_drop(), on_window_event(), run(), specta_builder()

### Community 29 - "VaultPanel.tsx"
Cohesion: 0.23
Nodes (14): Icon(), BACKUP_DATE, Note, Props, size(), Status(), VaultPanel(), AUTO_LOCK_CHOICES (+6 more)

### Community 30 - "Horus roadmap"
Cohesion: 0.10
Nodes (20): 1A. The dashboard, 1B. Tree and preview, 1C. A graph worth looking at, 2A. Your own events first, 2B. Connectors, 2C. Reminders, 2D. Ideas for a student, Decisions already made (+12 more)

### Community 31 - "updateBatcher.test.ts"
Cohesion: 0.19
Nodes (6): base64ToBytes(), bytesToBase64(), createUpdateBatcher(), UpdateBatcher, UpdateBatcherOptions, yjs

### Community 32 - "saveRegistry.ts"
Cohesion: 0.18
Nodes (10): react-dom@^19.3.1, CLOSE_BLOCKED, installCloseHandler(), saveAll(), Saver, savers, Window, root (+2 more)

### Community 33 - "check.ts"
Cohesion: 0.23
Nodes (11): checkConnector(), call(), CheckOptions, eventProblems(), issuesOf(), Output, Report, Step (+3 more)

### Community 34 - "Connector contract (version 1)"
Cohesion: 0.18
Nodes (10): Changing the contract, Connector contract (version 1), Errors, Events, Fields, How Horus talks to a connector, Notifications, Rules (+2 more)

### Community 35 - ".drop"
Cohesion: 0.27
Nodes (10): append_and_load_round_trip_including_compaction(), auto_compacts_at_threshold(), clock_resumes_after_the_newest_stored_hlc(), insert_update(), old_trash_is_purged_when_the_vault_opens(), read_text(), rejects_bad_input(), rename_pin_trash_restore_and_purge() (+2 more)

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

### Community 48 - "ref_vitest"
Cohesion: 0.20
Nodes (6): @tiptap/extension-collaboration@^3.33.1, @tiptap/starter-kit@^3.33.1, FROM_BACKEND, @tiptap/core, @tiptap/extension-collaboration, @tiptap/starter-kit

### Community 52 - "slashCommands.ts"
Cohesion: 0.32
Nodes (6): DATE, filterCommands(), SLASH_COMMANDS, SlashCommand, slashQuery(), TIME

## Knowledge Gaps
- **38 isolated node(s):** `Locked`, `NoVault`, `Unlocked`, `Busy`, `Corrupt` (+33 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 413 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **9 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `react` connect `UnlockScreen.tsx` to `saveRegistry.ts`, `graphModel.ts`, `desktop/package.json`, `CommandPalette.tsx`, `PageEditor.tsx`, `dependencies`, `Shell.tsx`, `LifeScreen.tsx`, `VaultPanel.tsx`?**
  _High betweenness centrality (0.030) - this node is a cross-community bridge._
- **What connects `Locked`, `NoVault`, `Unlocked` to the rest of the system?**
  _38 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `vault/mod.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.05934065934065934 - nodes in this community are weakly interconnected._
- **Why does `Error` connect `Error` to `vault/mod.rs`, `Error`, `index.rs`, `backup.rs`, `domain/mod.rs`?**
  _High betweenness centrality (0.029) - this node is a cross-community bridge._
- **Should `commands.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.07565543071161049 - nodes in this community are weakly interconnected._
- **Why does `AppState` connect `commands.rs` to `session.rs`, `src-tauri/src/lib.rs`?**
  _High betweenness centrality (0.024) - this node is a cross-community bridge._
- **Should `graphModel.ts` be split into smaller, more focused modules?**
  _Cohesion score 0.0601404741000878 - nodes in this community are weakly interconnected._