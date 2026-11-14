# Graph Report - Horus  (2026-11-15)

## Corpus Check
- 271 files · ~292,782 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 159 file(s) not represented in the graph (top: .toml 156, (none) 2, .css 1)
- WARNING: 159 of 433 files seen (37%) have no supported extractor and are missing from this graph entirely. It may look complete while representing only part of the codebase.

## Summary
- 4802 nodes · 12640 edges · 186 communities (159 shown, 27 thin omitted)
- Extraction: 98% EXTRACTED · 2% INFERRED · 0% AMBIGUOUS · INFERRED: 295 edges (avg confidence: 0.83)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `04000c9f`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- vault/mod.rs
- commands.rs
- ProjectsScreen.tsx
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
- react
- PageEditor.tsx
- domain/mod.rs
- polish_commands.rs
- domain/inbox.rs
- connectors/package.json
- dependencies
- tauri.conf.json
- compilerOptions
- steps
- Shell.tsx
- markdown.ts
- compilerOptions
- contract.ts
- ConnectedAppsPanel.tsx
- src-tauri/src/lib.rs
- VaultPanel.tsx
- Horus roadmap
- UpdateBatcher
- ProjectPage.tsx
- check.ts
- Connector contract (version 1)
- DatabaseKey
- cli.ts
- scripts
- Icon
- .store
- transfer.rs
- scripts
- zod
- contract.test.ts
- default.json
- scripts
- DoorResult
- build.rs
- extract.rs
- horus-core
- pnpm-workspace.yaml
- git.rs
- summary.rs
- mcp.rs
- open_project_path
- Milestone 1 build notes: who builds what
- document_commands.rs
- documents/mod.rs
- AppState
- tour.ts
- 0002: Horus is the database of my life that other apps read
- .create_with_params
- filestore.rs
- keys/mod.rs
- collection_commands.rs
- semantic/mod.rs
- saveIndicator.ts
- registry.rs
- TextPreviewDto
- vault_status_of
- project_git
- Review of a98e4d2 + a0b4868 (read only; I did not run cargo/pnpm tests or the app)
- Fixes after trying Milestone 1 (14 November 2026)
- project_entries
- apps.rs
- project_files
- Uuid
- Visibility
- door_server.rs
- wire.rs
- door_commands.rs
- project_commands.rs
- DocumentsScreen.tsx
- markdown.rs
- projects/mod.rs
- http_api.rs
- super
- Block
- collections/mod.rs
- csv.rs
- AppScopes
- lock_events.rs
- graph.rs
- AppState
- collections.rs
- folders.rs
- life.rs
- KeyForm.tsx
- hardening_commands.rs
- hardening/mod.rs
- clipboard.rs
- unlock
- values.rs
- Mark
- semantic_commands.rs
- MarkdownOptions
- door/inbox.rs
- ratelimit.rs
- service.rs
- views.rs
- Workspace
- tests.rs
- DoorError
- migrate.rs
- generator.rs
- keys_commands.rs
- documents.rs
- chunk.rs
- semantic.rs
- workspace
- markdown_test.rs
- recovery.rs
- changes.rs
- Params
- Workspace
- breach.rs
- inbox_commands.rs
- Uuid
- door_backend.rs
- duration
- transfer_commands.rs
- TestBackend
- run_trigger
- order.rs
- Horus threat model
- door/mod.rs
- Getting Vklass information into Horus, legitimately
- PreviewKind
- Tools
- DocumentSummary
- refresh.rs
- Decisions
- Projects
- PageSummary
- Secret
- strength.rs
- Horus API (version 1)
- Door
- README.md
- 0001 — How Horus gets data from Vklass and Google
- write_block
- FakeWebview
- CellKind
- 0004: Projects live outside the vault
- 8. Features
- Feature 5 — Documents: build report
- Feature 1: Life, readable by your other apps
- ImportTarget
- Workspace
- 2. Security model
- 0003: Embeddings computed locally, inside Horus
- 0006: Documents, encrypted and editor-agnostic
- Feature 4: Calendar, everything in one place
- Documents
- LockReason
- 5. Data model
- Option 2: Read Vklass emails from the student's mailbox
- Apparatus
- everything.md
- Lists
- blocks.md
- documents.md
- math.md
- pictures.md
- unknown.md

## God Nodes (most connected - your core abstractions)
1. `AppState` - 220 edges
2. `DoorResult` - 79 edges
3. `Icon()` - 63 edges
4. `ToolOutput` - 62 edges
5. `IpcResult` - 60 edges
6. `Workspace` - 57 edges
7. `AppScopes` - 55 edges
8. `App` - 47 edges
9. `KdfParams` - 47 edges
10. `Result` - 46 edges

## Surprising Connections (you probably didn't know these)
- `Section C: UI bug sweep` --references--> `saveAll()`  [INFERRED]
  docs/plans/v0.3.md → apps/desktop/src/lib/saveRegistry.ts
- `Decisions` --references--> `parseTour()`  [INFERRED]
  docs/decisions/0004-projects-outside-the-vault.md → apps/desktop/src/features/projects/tour.ts
- `Section A: Projects screen` --references--> `Workspace`  [INFERRED]
  docs/plans/v0.3.md → apps/desktop/src/app/Shell.tsx
- `Backend builder: pieces 1.7, 1.10 (reading) and the file list for 1.11 and 1.12` --references--> `readImage()`  [INFERRED]
  docs/plans/m1.md → apps/desktop/src/features/life/extensions.ts
- `Graph builder: pieces 1.13, 1.14, 1.15, 1.16` --references--> `Graph()`  [INFERRED]
  docs/plans/m1.md → apps/desktop/src/features/projects/Graph.tsx

## Import Cycles
- 2-file cycle: `crates/horus-core/src/domain/mod.rs -> crates/horus-core/src/domain/transfer.rs -> crates/horus-core/src/domain/mod.rs`
- 2-file cycle: `crates/horus-core/src/domain/inbox.rs -> crates/horus-core/src/domain/mod.rs -> crates/horus-core/src/domain/inbox.rs`
- 2-file cycle: `crates/horus-core/src/domain/documents/mod.rs -> crates/horus-core/src/domain/mod.rs -> crates/horus-core/src/domain/documents/mod.rs`
- 2-file cycle: `crates/horus-core/src/domain/index.rs -> crates/horus-core/src/domain/mod.rs -> crates/horus-core/src/domain/index.rs`
- 2-file cycle: `crates/horus-core/src/domain/mod.rs -> crates/horus-core/src/domain/templates.rs -> crates/horus-core/src/domain/mod.rs`
- 2-file cycle: `crates/horus-core/src/projects/content.rs -> crates/horus-core/src/projects/mod.rs -> crates/horus-core/src/projects/content.rs`
- 2-file cycle: `crates/horus-core/src/projects/folders.rs -> crates/horus-core/src/projects/mod.rs -> crates/horus-core/src/projects/folders.rs`
- 2-file cycle: `crates/horus-core/src/projects/graph.rs -> crates/horus-core/src/projects/mod.rs -> crates/horus-core/src/projects/graph.rs`
- 2-file cycle: `crates/horus-core/src/projects/migrate.rs -> crates/horus-core/src/projects/mod.rs -> crates/horus-core/src/projects/migrate.rs`
- 2-file cycle: `crates/horus-core/src/projects/mirror.rs -> crates/horus-core/src/projects/mod.rs -> crates/horus-core/src/projects/mirror.rs`
- 3-file cycle: `crates/horus-core/src/projects/content.rs -> crates/horus-core/src/projects/mod.rs -> crates/horus-core/src/projects/graph.rs -> crates/horus-core/src/projects/content.rs`

## Communities (186 total, 27 thin omitted)

### Community 0 - "vault/mod.rs"
Cohesion: 0.09
Nodes (42): AAD_DOMAIN, claim_new_file(), copy_header(), create(), create_steps(), create_with_params(), Created, DATABASE_FILE (+34 more)

### Community 1 - "commands.rs"
Cohesion: 0.07
Nodes (72): app_close_ready(), backup_dto(), backup_list(), backup_now(), backup_restore(), BackupDto, export_file_name(), export_markdown() (+64 more)

### Community 2 - "ProjectsScreen.tsx"
Cohesion: 0.05
Nodes (88): Arrow(), FileTree(), FolderGlyph(), Row, rowsOf(), TreeProps, Body, EDGE_LENGTH (+80 more)

### Community 3 - "Error"
Cohesion: 0.08
Nodes (25): Error, BackupNotFound, ClipboardUnavailable, Crypto, Database, DatabaseUnreadable, Document, Embedding (+17 more)

### Community 4 - "index.rs"
Cohesion: 0.10
Nodes (20): extract(), Extracted, FRAGMENT, fts_query(), INDEX_BATCH, index_refreshes_in_batches_of_fifty(), links_give_backlinks_and_graph_edges(), MAX_SEARCH_RESULTS (+12 more)

### Community 5 - "desktop/package.json"
Cohesion: 0.07
Nodes (32): devDependencies, eslint@^10.14.0, @eslint/js@^10.0.1, eslint-plugin-react-hooks@^7.1.1, globals@^17.14.0, happy-dom@^21.0.4, tailwindcss@^4.3.5, @tailwindcss/vite@^4.3.5 (+24 more)

### Community 6 - "ipc.ts"
Cohesion: 0.01
Nodes (171): @tauri-apps/api@^2.12.4, ActivityDto, AppDto, AppDto_Deserialize, AppDto_Serialize, AppSummaryDto, BackupDto, BackupStatusDto (+163 more)

### Community 7 - "Horus — Architecture Plan"
Cohesion: 0.14
Nodes (14): 10. Sync (after the single-device app works), 11. Quality practices, 12. Roadmap, 13. Open questions, 14. Revision log, 1. What Horus is, 3. System architecture, 4. Repository layout (+6 more)

### Community 8 - "session.rs"
Cohesion: 0.16
Nodes (12): a_failed_unlock_releases_the_slot(), Begin, AlreadyUnlocked, Started, Busy, concurrent_unlocks_are_serialised(), DropFlag, Inner (+4 more)

### Community 9 - "Workspace"
Cohesion: 0.13
Nodes (14): page_plain_text(), compact_in(), ensure_not_inside(), ensure_page(), Hlc, last_position(), live_subtree_ids(), merge() (+6 more)

### Community 10 - "backup.rs"
Cohesion: 0.10
Nodes (51): a_backup_carries_projects_db_and_restoring_brings_it_back(), a_backup_carries_the_documents_and_restoring_brings_them_back(), a_backup_restores_the_vault_as_it_was(), a_fresh_backup_is_not_repeated_within_a_day(), a_missing_second_folder_fails_the_copy_but_not_the_backup(), a_new_backup_is_verified_once_and_the_manifest_is_written(), a_second_folder_gets_a_copy_that_is_never_overwritten(), an_explicit_second_restore_replaces_a_damaged_local_copy() (+43 more)

### Community 11 - "Horus connectors"
Cohesion: 0.18
Nodes (11): 1. `ical`: calendar links (covers Vklass and Google Calendar), 2. `google-sheets`: the IB deadlines sheet, 3. `google-classroom`: assignments and announcements, Google sign-in, Horus connectors, Not possible: Vklass messages, Set up (5 minutes), Three rules that are easy to break (+3 more)

### Community 12 - "extensions.ts"
Cohesion: 0.12
Nodes (22): BlockKeys, Callout, CalloutTone, Commands, currentBlock(), duplicateBlock(), Highlight, Image (+14 more)

### Community 13 - "react"
Cohesion: 0.08
Nodes (55): CollectionsScreen, messageOf(), withoutKey(), Board(), CollectionTable(), Props, Confirm(), CsvImportDialog() (+47 more)

### Community 14 - "PageEditor.tsx"
Cohesion: 0.11
Nodes (26): normalizeUrl(), pageLinkQuery(), countWords(), DATE_FORMAT, fit(), Floating, FROM_BACKEND, MARKS (+18 more)

### Community 15 - "domain/mod.rs"
Cohesion: 0.06
Nodes (31): BACKUP_DIR, BACKUP_INTERVAL_MS, DAILY_KEPT_MS, SECOND_BACKUP_SUBDIR, WEEKLY_KEPT_MS, DOCUMENT_EMBED_BATCH, MAX_DOCUMENT_NAME_CHARS, MAX_PREVIEW_BYTES (+23 more)

### Community 16 - "polish_commands.rs"
Cohesion: 0.07
Nodes (40): ErrorCode, Busy, Corrupt, Internal, InvalidInput, Locked, NoApp, NoRecoveryKey (+32 more)

### Community 17 - "domain/inbox.rs"
Cohesion: 0.07
Nodes (43): a_missing_inbox_is_created_again(), a_note_cannot_be_filed_into_the_inbox_itself(), a_suggestion_shows_the_difference_and_accepting_replaces_the_body(), a_suggestion_whose_page_was_trashed_stops_counting(), accepting_a_stale_suggestion_waits_for_confirmation(), add_to_inbox_turns_markdown_into_a_waiting_page(), check_body(), clean_app() (+35 more)

### Community 18 - "connectors/package.json"
Cohesion: 0.12
Nodes (21): devDependencies, eslint@^10.14.0, @eslint/js@^10.0.1, globals@^17.14.0, @types/node@^26.6.6, typescript@^6.0.3, typescript-eslint@^8.72.2, vitest@^5.1.0 (+13 more)

### Community 19 - "dependencies"
Cohesion: 0.07
Nodes (37): dependencies, @fontsource-variable/geist@^5.3.0, @fontsource-variable/geist-mono@^5.3.0, highlight.js@^11.12.0, katex@0.19.1, pdfjs-dist@6.4.299, react@^19.3.1, react-dom@^19.3.1 (+29 more)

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
Cohesion: 0.06
Nodes (48): App(), View, Section, Shell(), sortPages(), todayIso(), Eye(), HorusMark() (+40 more)

### Community 24 - "markdown.ts"
Cohesion: 0.15
Nodes (15): block(), blocks(), cellText(), DocNode, escapeAlt(), indent(), inline(), list() (+7 more)

### Community 25 - "compilerOptions"
Cohesion: 0.11
Nodes (17): compilerOptions, isolatedModules, jsx, lib, module, moduleResolution, noEmit, noFallthroughCasesInSwitch (+9 more)

### Community 26 - "contract.ts"
Cohesion: 0.14
Nodes (15): ConnectorHandlers, Handler, In, Out, serveConnector(), CONTRACT_VERSION, dateOnly, dateTime (+7 more)

### Community 27 - "ConnectedAppsPanel.tsx"
Cohesion: 0.09
Nodes (39): canPair(), DEFAULT_SCOPES, isRefusal(), KNOWN_SCOPES, mcpCommand(), parseTagList(), resultLabel(), scopeLabel() (+31 more)

### Community 28 - "src-tauri/src/lib.rs"
Cohesion: 0.14
Nodes (7): sync_and_stop_sessions(), CLOSE_GRACE, data_dir(), on_drag_drop(), on_window_event(), run(), specta_builder()

### Community 29 - "VaultPanel.tsx"
Cohesion: 0.06
Nodes (43): Workspace, Particle, ParticleField(), PassphraseMeter(), Props, Props, RecoveryKeyCard(), BACKUP_DATE (+35 more)

### Community 30 - "Horus roadmap"
Cohesion: 0.12
Nodes (16): 2A. Out of the encrypted vault, 2B. Projects through the door, 2C. Graph for understanding, A release for me, After the five features, Decisions already made, Feature 2: Projects, a map your agents can read, Feature 3: Keys (+8 more)

### Community 32 - "ProjectPage.tsx"
Cohesion: 0.06
Nodes (66): compareNames(), countLabel(), formatBytes(), isPinned(), MONTHS, orderProjects(), percentOf(), ProjectPrefs (+58 more)

### Community 33 - "check.ts"
Cohesion: 0.25
Nodes (10): checkConnector(), call(), eventProblems(), issuesOf(), Output, Report, Step, Event (+2 more)

### Community 34 - "Connector contract (version 1)"
Cohesion: 0.18
Nodes (10): Changing the contract, Connector contract (version 1), Errors, Events, Fields, How Horus talks to a connector, Notifications, Rules (+2 more)

### Community 35 - "DatabaseKey"
Cohesion: 0.12
Nodes (8): apply_key(), key(), MIGRATIONS, opens_migrates_and_reopens(), quick_check_file(), Store, wrong_key_is_rejected(), DatabaseKey

### Community 36 - "cli.ts"
Cohesion: 0.22
Nodes (8): CheckOptions, argv, cmdAt, config, configPath, root, takeFlag(), usage()

### Community 37 - "scripts"
Cohesion: 0.20
Nodes (9): name, packageManager, private, scripts, build, dev, lint, test (+1 more)

### Community 38 - "Icon"
Cohesion: 0.09
Nodes (38): CommandPalette(), Entry, PaletteItem, Props, Icon(), ICON_NAMES, IconName, PATHS (+30 more)

### Community 39 - ".store"
Cohesion: 0.06
Nodes (46): Workspace, a_trashed_entry_disappears_and_lists_exclude_it(), an_entry_is_a_page_with_a_body_and_a_title(), books(), CollectionEntry, filters_sorting_and_links_work_across_entries(), set_many_values_validates_everything_before_writing(), values_are_typed_and_survive_field_renames() (+38 more)

### Community 40 - "transfer.rs"
Cohesion: 0.05
Nodes (61): decode_path(), BINARY_SNIFF_BYTES, flags_binary_files(), image_mime(), is_visible(), judges_pictures_by_their_magic_bytes(), MAX_IMAGE_BYTES, MAX_TEXT_BYTES (+53 more)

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

### Community 46 - "DoorResult"
Cohesion: 0.08
Nodes (42): LockedProjects, DoorResult, now_ms(), a_draft_tour_is_stored_and_can_be_reviewed(), a_projects_only_app_gets_no_life_notes_even_when_unlocked(), a_write_needs_the_write_scope_and_announces_the_change(), add_project_note(), add_tour_step() (+34 more)

### Community 48 - "extract.rs"
Cohesion: 0.06
Nodes (62): TablePreviewDto, TableSheetDto, a_pdf_with_a_text_layer_gives_its_words(), a_text_file_format_with_no_readable_text_is_empty_not_an_error(), a_zip_bomb_is_refused_by_the_entry_and_size_caps(), append_capped(), attribute(), build_zip() (+54 more)

### Community 50 - "horus-core"
Cohesion: 0.67
Nodes (3): horus-core, horus-desktop, horus-mcp

### Community 52 - "git.rs"
Cohesion: 0.07
Nodes (31): a_plain_folder_has_no_git_info(), an_empty_repository_shows_its_branch_and_no_commits(), ChangedFile, Commit, git(), git_available(), git_info(), git_runs_fsmonitor() (+23 more)

### Community 53 - "summary.rs"
Cohesion: 0.13
Nodes (22): a_nested_gitignore_applies_to_its_own_folder(), a_symlinked_readme_is_not_read(), DATA_LANGUAGES, FileInfo, folder_modified_ms(), folder_summary(), FolderSummary, is_skipped_dir() (+14 more)

### Community 54 - "mcp.rs"
Cohesion: 0.05
Nodes (26): DoorClient, default_data_dir(), dirs_data_dir(), main(), Options, options_read_the_token_from_the_flag_or_the_environment(), print_help(), run() (+18 more)

### Community 55 - "open_project_path"
Cohesion: 0.10
Nodes (20): is_desktop_id(), is_text_file(), only_plain_desktop_ids_reach_gtk_launch(), OPEN_DIR, OPEN_OTHER, open_project_path(), open_steps(), OPEN_TEXT (+12 more)

### Community 56 - "Milestone 1 build notes: who builds what"
Cohesion: 0.15
Nodes (13): readImage(), p(), 1A. The dashboard, 1B. Tree and preview, Backend builder: pieces 1.2 and 1.3, Backend builder: pieces 1.7, 1.10 (reading) and the file list for 1.11 and 1.12, Backend fixer, Fixes after the review (+5 more)

### Community 57 - "document_commands.rs"
Cohesion: 0.11
Nodes (49): DEBOUNCE, document_all(), document_create_folder(), document_delete_folder(), document_done_editing(), document_embed_batch(), document_export(), document_folder_list() (+41 more)

### Community 58 - "documents/mod.rs"
Cohesion: 0.08
Nodes (35): DOCUMENT_COLUMNS, MAX_FOLDER_NAME_CHARS, MAX_TAG_CHARS, a_fake_editor_that_deletes_the_file_is_reported_and_leaves_no_version(), a_fake_editor_that_renames_over_the_original_makes_one_version(), a_fake_editor_that_writes_in_place_makes_exactly_one_version(), a_long_running_session_expires_and_a_task_can_end_it(), a_second_open_shows_the_first_session() (+27 more)

### Community 59 - "AppState"
Cohesion: 0.10
Nodes (12): a_revoke_that_lands_before_a_lock_is_never_lost(), AppState, cached_walk(), CachedSummary, pair_projects_app(), the_door_starts_with_the_first_pair_and_stops_with_the_last_revoke(), the_projects_mirror_follows_pair_and_lock_and_keeps_the_door_up(), unlocked_state() (+4 more)

### Community 60 - "tour.ts"
Cohesion: 0.19
Nodes (13): DiffKind, DiffLine, lineDiff(), kinds(), BLOCKS, findTourNote(), fragmentText(), isTourTitle() (+5 more)

### Community 61 - "0002: Horus is the database of my life that other apps read"
Cohesion: 0.17
Nodes (9): 0002: Horus is the database of my life that other apps read, Amendment, 14 November 2026: the five-feature map, Consequences, Context, Decisions, Not decided yet, 0005: Keys live in the vault and have no door, Consequences (+1 more)

### Community 62 - ".create_with_params"
Cohesion: 0.40
Nodes (3): files_dir_for(), model_dir_for(), model_dir()

### Community 63 - "filestore.rs"
Cohesion: 0.08
Nodes (31): a_round_trip_gives_back_every_byte(), BlobStore, BlobStore<'a>, BlobStream, chunk_aad(), CHUNK_AAD_DOMAIN, CHUNK_BYTES, damaged() (+23 more)

### Community 64 - "keys/mod.rs"
Cohesion: 0.09
Nodes (35): a_breach_check_stores_the_count_and_sends_only_the_prefix(), a_vault_backup_contains_keys(), clean_notes(), clean_optional(), clean_required(), clean_secret(), dir_text(), input() (+27 more)

### Community 65 - "collection_commands.rs"
Cohesion: 0.07
Nodes (58): an_oversized_csv_is_refused_from_its_size_before_being_read(), ChoiceDtoInput, clear_csv_cache(), clearing_the_cache_forgets_previews(), collection_create(), collection_csv_import(), collection_csv_pick(), collection_delete() (+50 more)

### Community 66 - "semantic/mod.rs"
Cohesion: 0.06
Nodes (33): DocumentSemanticHit, Item, MAX_PAGE, a_model_folder_reports_its_size(), cosine(), embed(), Embedder, FakeEmbedder (+25 more)

### Community 67 - "saveIndicator.ts"
Cohesion: 0.37
Nodes (10): SaveIndicator(), advance(), nextWake(), NO_MARKS, SAVED_SHOW_MS, SaveMarks, SaveNotice, saveNotice() (+2 more)

### Community 69 - "registry.rs"
Cohesion: 0.06
Nodes (43): every_collection_tool_names_its_scope_and_route(), routes(), tools(), routes(), tools(), routes(), tools(), routes() (+35 more)

### Community 71 - "vault_status_of"
Cohesion: 0.33
Nodes (7): locked_state_rejects_data_access(), vault_status(), vault_status_of(), VaultStatus, Locked, NoVault, Unlocked

### Community 72 - "project_git"
Cohesion: 0.50
Nodes (3): ChangedFileDto, CommitDto, GitInfoDto

### Community 73 - "Review of a98e4d2 + a0b4868 (read only; I did not run cargo/pnpm tests or the app)"
Cohesion: 0.33
Nodes (5): 1. Each problem, 2. Security (all verified by reading), 3. Correctness, Findings, most severe first, Review of a98e4d2 + a0b4868 (read only; I did not run cargo/pnpm tests or the app)

### Community 74 - "Fixes after trying Milestone 1 (14 November 2026)"
Cohesion: 0.40
Nodes (4): Builder L: Life blinking (problem 3), Builder P: Projects (problems 1 and 2), Done means, Fixes after trying Milestone 1 (14 November 2026)

### Community 76 - "apps.rs"
Cohesion: 0.10
Nodes (44): a_token_authenticates_once_and_only_its_hash_is_stored(), active_count(), App, APP_COLUMNS, apps_need_a_name_and_a_read_scope(), authenticate(), create(), from_row() (+36 more)

### Community 78 - "Uuid"
Cohesion: 0.12
Nodes (28): a_note_can_be_about_a_folder_or_a_file(), a_tour_holds_at_most_two_hundred_steps(), accepting_a_draft_is_one_transaction_and_keeps_the_app(), activity_records_each_write_for_the_last_day(), bulk_notes(), bulk_tours(), draft_tours_are_capped_per_project_and_in_total(), drafts_wait_for_review_and_accept_into_a_real_tour() (+20 more)

### Community 80 - "Visibility"
Cohesion: 0.08
Nodes (14): DoorContext<'a>, a_collection_allow_list_limits_which_entries_are_readable(), a_private_collection_hides_its_entries_and_their_children(), a_subtree_scope_hides_everything_outside_it(), a_tag_scope_only_opens_tagged_pages(), CollectionFacts, DocumentFacts, entries_need_the_collections_scope_even_when_the_collection_is_public() (+6 more)

### Community 81 - "door_server.rs"
Cohesion: 0.09
Nodes (33): a_malformed_line_is_an_invalid_input_error(), answer_socket_line(), answer_socket_line_limited(), backend_call_tools(), bad_tokens_share_one_bucket_so_guessing_is_limited(), bearer_token(), charge_for(), charge_unauthenticated() (+25 more)

### Community 82 - "wire.rs"
Cohesion: 0.07
Nodes (26): bad_request(), ErrorBody, HTTP_FIXED_PORT_ENV, HTTP_PORT_FILE, MAX_REQUEST_BYTES, Op, ToolsCall, ToolsList (+18 more)

### Community 83 - "door_commands.rs"
Cohesion: 0.12
Nodes (31): AppDto, AppState, door_app_log(), door_pair_app(), door_paired_apps(), door_projects_log(), door_revoke_app(), door_status() (+23 more)

### Community 84 - "project_commands.rs"
Cohesion: 0.10
Nodes (24): ActivityDto, AppSummaryDto, CrossGraphDto, GraphEdgeDto, GraphNodeDto, IpcResult, life_mentions(), parse_id() (+16 more)

### Community 85 - "DocumentsScreen.tsx"
Cohesion: 0.11
Nodes (31): DocumentPreview(), HtmlPreview(), ImagePreview(), messageOf(), PdfPreview(), TablePreview(), descendantFolderIds(), documentsInFolder() (+23 more)

### Community 86 - "markdown.rs"
Cohesion: 0.07
Nodes (29): encode_path(), escape(), escape_alt(), FRAGMENT, HIDDEN_DOCUMENT_TEXT, HIDDEN_PAGE_TEXT, href_of(), IMAGE_TAG (+21 more)

### Community 87 - "projects/mod.rs"
Cohesion: 0.07
Nodes (23): clean_tag(), MAX_ACTIVITY_KEPT, MAX_LINKS_PER_PROJECT, MAX_NOTE_BYTES, MAX_NOTE_TITLE_CHARS, MAX_NOTES_PER_PROJECT, MAX_NOTES_TOTAL, MAX_PENDING_TOURS (+15 more)

### Community 88 - "http_api.rs"
Cohesion: 0.11
Nodes (22): a_flood_is_rate_limited_with_retry_after(), a_missing_or_wrong_token_is_unauthorized(), call(), curl_can_read_the_tree_with_a_token(), curl_can_write_a_note_to_the_inbox_but_not_a_private_page(), curl_reads_a_collection_and_its_entries(), error_reply(), handle_connection() (+14 more)

### Community 89 - "super"
Cohesion: 0.11
Nodes (16): WORDS, a_search_without_a_model_is_a_clear_error(), cosine_over_ten_thousand_chunks_is_a_few_milliseconds(), dot(), filtering_never_returns_fewer_results_while_more_visible_ones_exist(), hidden_chunks_never_take_a_slot_or_reach_a_snippet(), page(), the_closest_page_comes_first_and_limit_is_honoured() (+8 more)

### Community 90 - "Block"
Cohesion: 0.08
Nodes (35): Block, Callout, Code, DisplayMath, Heading, List, Paragraph, Picture (+27 more)

### Community 91 - "collections/mod.rs"
Cohesion: 0.07
Nodes (18): BUILT_INS, builtin_id(), CollectionSpec, FieldSpec, NONE, READING_STATUS, STATUS, choices_from() (+10 more)

### Community 92 - "csv.rs"
Cohesion: 0.12
Nodes (28): a_broken_row_is_reported_and_the_rest_is_read(), a_byte_order_mark_crlf_and_empty_rows_are_handled(), cell_kind(), cell_value(), collection_csv(), csv_round_trips_through_parse(), CsvImportSummary, delimiters_and_headers_are_detected() (+20 more)

### Community 93 - "AppScopes"
Cohesion: 0.08
Nodes (20): a_missing_scope_is_forbidden(), AppScopes, COLLECTIONS_READ, default_scopes_read_life_only(), default_sections(), DOCUMENTS_READ, KNOWN_SCOPES, LIFE_INBOX (+12 more)

### Community 94 - "lock_events.rs"
Cohesion: 0.11
Nodes (14): a_source_is_started_only_once(), acquire_inhibitor(), FakeLockSource, LinuxLockSource, LockCallback, LockEventSource, source(), spawn_logind() (+6 more)

### Community 95 - "graph.rs"
Cohesion: 0.14
Nodes (24): a_note_linked_from_two_projects_joins_them(), build_cross_graph(), build_project_graph(), Builder, Builder<'a>, CrossGraph, depth_limits_how_far_folders_expand_and_the_cap_is_reported(), empty_input() (+16 more)

### Community 96 - "AppState"
Cohesion: 0.08
Nodes (7): a_locked_app_still_knows_the_second_folder(), AppState, Hardening, HardeningSettings, SaveGate, SaveGateInner, write_second_folder_hint()

### Community 97 - "collections.rs"
Cohesion: 0.18
Nodes (27): a_collection_allow_list_limits_what_the_app_sees(), a_link_fields_target_collection_is_null_when_the_app_cannot_read_it(), a_link_to_an_entry_the_app_may_not_see_is_null(), a_private_collection_never_leaks_through_any_tool(), a_public_entry_is_found_by_search_but_a_private_ones_collection_is_not(), an_entry_needs_the_collections_scope_through_the_life_tools(), app_with(), books() (+19 more)

### Community 98 - "folders.rs"
Cohesion: 0.16
Nodes (16): a_gitignored_entry_is_not_listed(), a_project_lists_its_folder_without_noise(), clean_project_name(), ensure_project(), FileEntry, gitignore_rules(), is_gitignored(), list_dir() (+8 more)

### Community 99 - "life.rs"
Cohesion: 0.19
Nodes (28): a_private_document_is_never_named_by_a_life_tool(), a_subtree_scope_refuses_a_page_outside_it(), a_tag_scope_limits_search_results(), app_with(), call(), get_page(), get_page_never_names_a_page_the_app_may_not_see(), get_page_refuses_private_out_of_scope_and_trashed_pages() (+20 more)

### Community 100 - "KeyForm.tsx"
Cohesion: 0.18
Nodes (25): KeyForm(), messageOf(), Props, breachText(), classesIn(), draftForKind(), draftFromKey(), emptyDraft() (+17 more)

### Community 101 - "hardening_commands.rs"
Cohesion: 0.16
Nodes (19): backup_second_folder_clear(), backup_second_folder_pick(), BackupStatusDto, hardening_activity_ping(), hardening_set_auto_lock(), hardening_set_lock_on_sleep(), hardening_status(), HardeningStatusDto (+11 more)

### Community 102 - "hardening/mod.rs"
Cohesion: 0.12
Nodes (21): after_unlock(), AppWebview, domain_now(), IDLE_TICK, install(), lock_and_reload(), lock_from_system(), LOCK_PENDING_EVENT (+13 more)

### Community 103 - "clipboard.rs"
Cohesion: 0.15
Nodes (10): SystemClipboard, a_clipboard_holding_something_else_is_left_alone(), a_copied_secret_is_cleared_after_thirty_seconds(), an_unavailable_clipboard_is_a_clear_error_and_keeps_nothing(), Clipboard, CLIPBOARD_CLEAR_MS, ClipboardError, ClipboardGuard (+2 more)

### Community 104 - "unlock"
Cohesion: 0.15
Nodes (28): open(), open(), a_passphrase_change_keeps_documents_readable(), open(), missing_database_is_not_silently_recreated(), open(), a_new_recovery_key_replaces_the_old_one(), a_vault_from_before_recovery_keys_still_opens_and_can_get_one() (+20 more)

### Community 105 - "values.rs"
Cohesion: 0.18
Nodes (21): a_multi_select_dedupes_and_checks_every_choice(), a_select_must_name_one_of_its_choices(), checkboxes_take_booleans_only(), conn(), dates_accept_plain_dates_and_times_and_refuse_nonsense(), describe(), ensure_link_target(), field() (+13 more)

### Community 106 - "Mark"
Cohesion: 0.13
Nodes (14): as_quote(), Builder<'a>, file_name(), Quote, Row, Mark, Bold, Code (+6 more)

### Community 107 - "semantic_commands.rs"
Cohesion: 0.17
Nodes (14): blocking(), IpcResult, load_off_lock(), loading_the_model_does_not_hold_the_vault_lock(), semantic_download_model(), semantic_prepare(), semantic_rebuild(), semantic_refresh_batch() (+6 more)

### Community 108 - "MarkdownOptions"
Cohesion: 0.20
Nodes (21): block(), blocks(), cell_text(), convert(), image(), inline(), list(), MarkdownOptions (+13 more)

### Community 109 - "door/inbox.rs"
Cohesion: 0.18
Nodes (21): a_full_inbox_answers_rate_limited_and_asks_for_review(), a_locked_vault_refuses_the_inbox_writes(), add_to_inbox(), add_to_inbox_creates_a_waiting_page_with_the_app_origin(), add_to_inbox_needs_the_inbox_scope(), add_to_inbox_rejects_bad_input(), add_to_inbox_schema(), app_with() (+13 more)

### Community 110 - "ratelimit.rs"
Cohesion: 0.13
Nodes (17): a_burst_is_allowed_then_the_bucket_empties(), Bucket, BURST, Charge, Allowed, Limited, IDLE_FORGET, idle_keys_are_forgotten() (+9 more)

### Community 111 - "service.rs"
Cohesion: 0.18
Nodes (12): a_locked_vault_refuses_every_request_including_the_tool_list(), a_resource_fetch_is_logged_as_a_resource(), an_unlocked_vault_answers_and_logs(), handle(), handle_as(), handle_resource(), projects_tools_json(), public_tools() (+4 more)

### Community 112 - "views.rs"
Cohesion: 0.23
Nodes (16): a_choice_sorts_by_its_position_not_its_id(), apply(), compare_entries(), compare_values(), conditions_of_every_family_combine_with_and(), empty_and_or_conditions_and_title_filters_work(), entry(), equal_scalar() (+8 more)

### Community 113 - "Workspace"
Cohesion: 0.12
Nodes (5): DocumentFolder, DocumentHit, folder_from_row(), summary_from_row(), Workspace

### Community 114 - "tests.rs"
Cohesion: 0.19
Nodes (21): a_missing_folder_is_reported(), a_picture_path_with_a_space_is_encoded_and_comes_back(), a_symlinked_picture_is_not_imported(), an_exported_folder_imports_into_a_new_vault(), collections_export_as_a_csv_beside_their_pages(), export_everything_writes_one_file_per_page(), export_mirrors_the_page_tree_with_relative_links(), export_pictures_go_to_assets_and_are_referenced_relatively() (+13 more)

### Community 115 - "DoorError"
Cohesion: 0.11
Nodes (14): DoorError, DoorErrorCode, Forbidden, Internal, InvalidInput, Locked, NotFound, RateLimited (+6 more)

### Community 116 - "migrate.rs"
Cohesion: 0.16
Nodes (21): an_interrupted_move_finishes_without_duplicating_anything(), is_migrated(), MARKER, migrate_from_vault(), MigrationOutcome, projects_folders_and_tours_move_out_of_the_vault_once(), title_for_tour(), vault_project() (+13 more)

### Community 117 - "generator.rs"
Cohesion: 0.11
Nodes (20): a_passphrase_uses_the_list_and_the_separator(), a_password_is_the_right_length_and_has_every_selected_class(), alphabet(), AMBIGUOUS, DIGITS, every_character_comes_from_the_allowed_alphabet(), generate_passphrase(), generate_password() (+12 more)

### Community 118 - "keys_commands.rs"
Cohesion: 0.26
Nodes (19): BreachResultDto, IpcResult, key_check_breach(), key_copy_secret(), key_create(), key_delete(), key_generate(), key_get() (+11 more)

### Community 119 - "documents.rs"
Cohesion: 0.19
Nodes (20): MAX_DOOR_TEXT_CHARS, a_folder_allow_list_hides_the_rest(), a_life_only_app_gets_no_document_route(), a_private_document_name_is_redacted_from_a_search_snippet(), app_with(), call(), document_json(), documents_app() (+12 more)

### Community 120 - "chunk.rs"
Cohesion: 0.14
Nodes (23): a_short_page_is_one_chunk(), a_single_huge_paragraph_is_cut_at_words(), an_empty_page_has_no_chunks(), approx_tokens(), blocks(), CHARS_PER_TOKEN, Chunk, chunk_text() (+15 more)

### Community 121 - "semantic.rs"
Cohesion: 0.22
Nodes (19): a_page_private_and_trashed_between_polls_is_reported_removed(), a_private_page_appears_as_removed_for_an_app_that_could_not_see_it(), an_entry_needs_collections_read_for_semantic_search(), app_with(), call(), changes_schema(), changes_since(), limit_argument() (+11 more)

### Community 122 - "workspace"
Cohesion: 0.19
Nodes (19): a_backup_carries_the_documents_and_a_restore_brings_them_back(), a_new_version_re_extracts_and_a_trashed_document_leaves_the_index(), an_identical_new_version_is_not_created(), blob_count(), documents_and_keys_stay_out_of_each_other(), documents_are_searchable_by_meaning_as_a_separate_source(), docx(), folder_allow_lists_open_a_folder_and_its_children_only() (+11 more)

### Community 123 - "markdown_test.rs"
Cohesion: 0.24
Nodes (17): markdown_to_page(), page_to_markdown(), a_page_is_read_as_markdown_and_plain_text(), a_written_page_uses_the_editors_node_and_mark_names(), document_titles(), every_fixture_exports_the_same_markdown_as_the_typescript_converter(), Fixture, fixtures_dir() (+9 more)

### Community 124 - "recovery.rs"
Cohesion: 0.13
Nodes (10): a_typo_is_caught_by_the_checksum(), ALPHABET, CHECK_DOMAIN, CHECK_LEN, ENCODED_CHARS, GROUP, RecoveryKey, SECRET_LEN (+2 more)

### Community 125 - "changes.rs"
Cohesion: 0.15
Nodes (15): Change, ChangeKind, Created, Deleted, Private, Trashed, Updated, ChangePage (+7 more)

### Community 126 - "Params"
Cohesion: 0.14
Nodes (16): document_blob_to_vector(), document_text_hash(), document_vector_to_blob(), SemanticStatus, all_chunks(), blob_to_vector(), clear_index(), Counts (+8 more)

### Community 127 - "Workspace"
Cohesion: 0.20
Nodes (12): a_broken_template_leaves_no_stray_pages(), a_nested_page_is_saved_with_its_own_subtree_and_instantiated_elsewhere(), a_saved_page_tree_is_copied(), a_saved_template_can_be_deleted_but_a_builtin_cannot(), builtins_are_listed_and_create_a_page(), SavedTemplate, TemplatePage, TemplateSummary (+4 more)

### Community 128 - "breach.rs"
Cohesion: 0.17
Nodes (11): a_failed_request_is_an_error_not_a_zero(), a_secret_with_no_match_is_not_leaked(), BreachClient, BreachError, Unavailable, BreachResult, check_secret(), Fake (+3 more)

### Community 129 - "inbox_commands.rs"
Cohesion: 0.26
Nodes (16): inbox_accept_suggestion(), inbox_discard(), inbox_keep(), inbox_list(), inbox_origins(), inbox_reject_suggestion(), inbox_status(), inbox_suggestions() (+8 more)

### Community 132 - "duration"
Cohesion: 0.19
Nodes (8): a_new_choice_restarts_the_count(), a_ping_moves_the_deadline(), AUTO_LOCK_CHOICES, AUTO_LOCK_DEFAULT, IdleTracker, locks_at_the_deadline_and_not_before(), never_disables_the_timer(), the_timer_stops_at_lock_and_restarts_at_unlock()

### Community 133 - "transfer_commands.rs"
Cohesion: 0.21
Nodes (7): blocking(), export_pages_markdown(), ExportSummaryDto, import_markdown_folder(), ImportSummaryDto, IpcResult, pick_folder()

### Community 134 - "TestBackend"
Cohesion: 0.20
Nodes (5): paired(), stopping_the_door_joins_every_connection_before_it_returns(), TestBackend, the_door_only_runs_once_an_app_is_paired(), the_socket_protocol_answers_tool_list_and_calls()

### Community 135 - "run_trigger"
Cohesion: 0.21
Nodes (15): paths(), a_paired_app_request_does_not_count_as_activity(), a_second_trigger_during_the_save_wait_does_not_double_lock(), a_silent_page_locks_after_the_timeout(), a_sleep_event_cuts_off_every_non_projects_capability(), an_ack_locks_only_after_the_page_saved(), every_trigger_runs_the_shared_lock_path(), http_call() (+7 more)

### Community 136 - "order.rs"
Cohesion: 0.18
Nodes (11): clean_folder_name(), between(), DIGITS, FIRST, index(), inserting_before_the_first_key_keeps_working(), inserts_at_both_ends_and_between_without_renumbering(), middle() (+3 more)

### Community 137 - "Horus threat model"
Cohesion: 0.11
Nodes (18): Assets and security objectives, Attacker model, Capabilities, Criticality calibration, Data flows and trust boundaries, Diagram, Entry points and attack surfaces, Executive summary (+10 more)

### Community 138 - "door/mod.rs"
Cohesion: 0.24
Nodes (11): mark_attrs(), write_node(), a_bad_token_is_refused_without_touching_the_log(), an_unknown_tool_and_a_missing_scope_are_refused_and_logged(), paired(), respond(), respond_logged(), run() (+3 more)

### Community 139 - "Getting Vklass information into Horus, legitimately"
Cohesion: 0.12
Nodes (15): Algorithm for Horus core, Detecting "added / moved / cancelled" from repeated ICS syncs, Excluded, Getting Vklass information into Horus, legitimately, Open questions the student must check with the school, Option 1: Poll the Vklass ICS feed and detect changes in Horus, Option 4: Read the school's scheduling system directly, Option 5: SS12000 through the school (+7 more)

### Community 140 - "PreviewKind"
Cohesion: 0.20
Nodes (12): detect(), every_kind_is_declared_once_and_other_is_the_fallback(), extensions_decide_the_handler_and_nothing_else_does(), for_kind(), Handler, HANDLERS, PreviewKind, Html (+4 more)

### Community 141 - "Tools"
Cohesion: 0.15
Nodes (13): text(), `add_to_inbox`, `changes_since`, `get_page`, `list_collections`, `list_entries`, `list_pages`, `page_links` (+5 more)

### Community 142 - "DocumentSummary"
Cohesion: 0.31
Nodes (4): clean_name(), clean_tag(), DocumentSummary, tags_rename_private_and_search_by_words()

### Community 143 - "refresh.rs"
Cohesion: 0.45
Nodes (10): a_model_change_wipes_every_stored_vector(), chunk_rows(), only_stale_pages_are_reindexed_and_batches_release_between_calls(), page_sources(), status_counts_pages_and_the_space_vectors_take(), trashing_a_page_removes_its_chunks_even_before_it_is_reindexed(), vectors_live_only_inside_the_encrypted_database(), Workspace (+2 more)

### Community 144 - "Decisions"
Cohesion: 0.18
Nodes (11): note(), 3.5 IS DEFERRED, BACKUPS, BREACH CHECK (3.6), COPY AND CLEAR (3.2), Decisions, GENERATOR (3.4), NO DOOR, EVER (+3 more)

### Community 145 - "Projects"
Cohesion: 0.18
Nodes (11): file(), `add_project_note`, `add_tour_step`, `draft_tour`, `get_project`, `link`, `list_projects`, `project_graph` (+3 more)

### Community 146 - "PageSummary"
Cohesion: 0.20
Nodes (7): SearchHit, old_trash_is_purged_when_the_vault_opens(), PageState, PageSummary, summary_from_row(), SemanticHit, page_json()

### Community 147 - "Secret"
Cohesion: 0.22
Nodes (3): HeldCopy, debug_never_shows_the_secret(), Secret

### Community 148 - "strength.rs"
Cohesion: 0.40
Nodes (8): every_level_has_a_label_and_a_hint(), level_hint(), level_label(), level_of(), levels_rise_with_the_estimate(), passphrase_strength(), PassphraseStrength, the_result_never_contains_the_passphrase()

### Community 149 - "Horus API (version 1)"
Cohesion: 0.20
Nodes (10): Errors, Horus API (version 1), How an app gets in, HTTP routes, MCP tool shape, Rules, Scopes, Starting the doors (+2 more)

### Community 150 - "Door"
Cohesion: 0.36
Nodes (5): a_half_line_from_one_client_does_not_corrupt_the_next(), an_idle_connection_does_not_block_the_door_and_stop_returns_quickly(), Door, running_door(), the_socket_is_private_and_the_http_port_is_published()

### Community 151 - "README.md"
Cohesion: 0.22
Nodes (4): Development, Horus, Markdown export and import, What Horus does today

### Community 152 - "0001 — How Horus gets data from Vklass and Google"
Cohesion: 0.22
Nodes (9): 0001 — How Horus gets data from Vklass and Google, Decision, Findings, Google, Google's hosted MCP servers, Is MCP the right tool here?, Not verified, Sources (+1 more)

### Community 153 - "write_block"
Cohesion: 0.43
Nodes (4): marks_as_attrs(), write_block(), write_inline(), write_row()

### Community 154 - "FakeWebview"
Cohesion: 0.29
Nodes (4): FakeMode, Ack, Silent, FakeWebview

### Community 155 - "CellKind"
Cohesion: 0.29
Nodes (7): CellKind, Bool, Date, Empty, Number, Text, Url

### Community 156 - "0004: Projects live outside the vault"
Cohesion: 0.29
Nodes (4): 0004: Projects live outside the vault, Consequences, Context, Decisions

### Community 157 - "8. Features"
Cohesion: 0.29
Nodes (7): 8. Features, Life, One graph, not three apps, Organizer, Projects, Today (home screen), Vault

### Community 158 - "Feature 5 — Documents: build report"
Cohesion: 0.29
Nodes (6): Checks (from the repo root, final tree), Commits, Deviations and limits, Feature 5 — Documents: build report, New dependencies (exact pins, all at least two weeks old on 14 November 2026), Per slice

### Community 159 - "Feature 1: Life, readable by your other apps"
Cohesion: 0.29
Nodes (7): 1A. The door, proven on one question, 1B. Writes go to the Inbox, 1C. Markdown out and in, 1D. Collections, 1E. Search by meaning, 1F. Life polish, Feature 1: Life, readable by your other apps

### Community 160 - "ImportTarget"
Cohesion: 0.33
Nodes (6): ImportMapping, ImportTarget, Existing, New, Skip, Title

### Community 162 - "2. Security model"
Cohesion: 0.33
Nodes (6): 2. Security model, Key hierarchy, Runtime rules, The five features and the door, What is not protected (stated openly in the app's docs), What is protected

### Community 163 - "0003: Embeddings computed locally, inside Horus"
Cohesion: 0.33
Nodes (6): 0003: Embeddings computed locally, inside Horus, Costs and limits, Decision, How Horus uses it, Options measured, What has to stay true

### Community 164 - "0006: Documents, encrypted and editor-agnostic"
Cohesion: 0.33
Nodes (5): 0006: Documents, encrypted and editor-agnostic, Consequences, Context, Decisions, Threat note: a copy exists in the clear

### Community 165 - "Feature 4: Calendar, everything in one place"
Cohesion: 0.33
Nodes (6): 4A. Your own events, end to end, 4B. Sources, 4C. Changes and notifications, 4D. Google and the compact view, 4E. Vklass beyond the timetable (after the school answers), Feature 4: Calendar, everything in one place

### Community 166 - "Documents"
Cohesion: 0.40
Nodes (5): folder(), Documents, `get_document_text`, `list_documents`, `search_documents`

### Community 167 - "LockReason"
Cohesion: 0.40
Nodes (4): LockReason, Idle, ScreenLock, Sleep

### Community 168 - "5. Data model"
Cohesion: 0.40
Nodes (5): 5. Data model, Page content is a CRDT document, Projects in a plain store, Rules that apply to every synced table, Tables

### Community 169 - "Option 2: Read Vklass emails from the student's mailbox"
Cohesion: 0.40
Nodes (5): 2a. Forwarding rule to a dedicated mailbox, 2b. Gmail API with a search filter (school uses Google Workspace), 2c. Microsoft Graph `Mail.Read` (school uses Microsoft 365), 2d. Plain IMAP to the school mailbox, Option 2: Read Vklass emails from the student's mailbox

### Community 170 - "Apparatus"
Cohesion: 0.40
Nodes (4): Apparatus, Marks, Method, Sources

## Knowledge Gaps
- **154 isolated node(s):** `horus-desktop`, `NoVault`, `Locked`, `Unlocked`, `System` (+149 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 1188 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **27 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `AppState` connect `AppState` to `commands.rs`, `inbox_commands.rs`, `transfer_commands.rs`, `run_trigger`, `polish_commands.rs`, `Door`, `FakeWebview`, `src-tauri/src/lib.rs`, `DoorResult`, `document_commands.rs`, `documents/mod.rs`, `collection_commands.rs`, `vault_status_of`, `door_commands.rs`, `project_commands.rs`, `AppState`, `hardening_commands.rs`, `hardening/mod.rs`, `clipboard.rs`, `semantic_commands.rs`, `keys_commands.rs`?**
  _High betweenness centrality (0.041) - this node is a cross-community bridge._
- **What connects `horus-desktop`, `NoVault`, `Locked` to the rest of the system?**
  _154 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `vault/mod.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.09200603318250378 - nodes in this community are weakly interconnected._
- **Why does `Result` connect `Error` to `vault/mod.rs`, `index.rs`, `backup.rs`, `domain/mod.rs`, `refresh.rs`, `domain/inbox.rs`, `Workspace`, `DatabaseKey`, `.store`, `transfer.rs`, `DoorResult`, `extract.rs`, `documents/mod.rs`, `filestore.rs`, `keys/mod.rs`, `collection_commands.rs`, `semantic/mod.rs`, `apps.rs`, `Visibility`, `door_commands.rs`, `markdown.rs`, `projects/mod.rs`, `super`, `collections/mod.rs`, `csv.rs`, `AppScopes`, `folders.rs`, `clipboard.rs`, `values.rs`, `migrate.rs`, `generator.rs`, `recovery.rs`, `changes.rs`, `Params`?**
  _High betweenness centrality (0.030) - this node is a cross-community bridge._
- **Should `commands.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.07366771159874608 - nodes in this community are weakly interconnected._
- **Why does `KdfParams` connect `vault/mod.rs` to `index.rs`, `backup.rs`, `door/mod.rs`, `domain/mod.rs`, `refresh.rs`, `domain/inbox.rs`, `.store`, `mcp.rs`, `documents/mod.rs`, `.create_with_params`, `filestore.rs`, `keys/mod.rs`, `collection_commands.rs`, `semantic/mod.rs`, `Visibility`, `door_server.rs`, `http_api.rs`, `super`, `collections/mod.rs`, `csv.rs`, `collections.rs`, `life.rs`, `hardening_commands.rs`, `semantic_commands.rs`, `door/inbox.rs`, `service.rs`, `tests.rs`, `migrate.rs`, `documents.rs`, `semantic.rs`?**
  _High betweenness centrality (0.027) - this node is a cross-community bridge._
- **Should `ProjectsScreen.tsx` be split into smaller, more focused modules?**
  _Cohesion score 0.045688178183894916 - nodes in this community are weakly interconnected._