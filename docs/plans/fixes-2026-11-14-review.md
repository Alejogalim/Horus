# Review of a98e4d2 + a0b4868 (read only; I did not run cargo/pnpm tests or the app)

## Findings, most severe first
1. HIGH (problem 2 only PARTLY fixed) - apps/desktop/src-tauri/src/commands.rs open_project_path (~l.865-890).
   The Folder step returns Ok(()) when the folder opens, so `Err(NoApp)` is only returned when the folder ALSO fails.
   Trigger: Open a .rs/.json file with no default app and no text/plain app: xdg-open fails, folder opens, command returns Ok,
   screen shows no toast. The "No app is set to open .rs files, so its folder was opened instead." toast
   (ProjectsScreen.tsx:47-53) is unreachable in its intended case. The new unit test only covers open_steps order, not this.
   Fix: after a successful OpenStep::Folder, return Err(NoApp) (the Folder step only exists for file targets; launchers get OPEN_DIR so they stay Ok).
2. LOW - commands.rs text_default_command: `xdg-mime query default` uses .output() with no timeout; a hung xdg-mime hangs the Open call
   (only a blocking-pool thread, not the async runtime). Worst case 5s + hang. Fix: run it with the same try_wait/deadline loop.
3. LOW - commands.rs text_default_command: the .desktop id from xdg-mime is passed to gtk-launch unchecked; an id starting with '-' would be read as an option.
   Source is the user's own mimeapps config, not the webview. Fix: skip ids that start with '-' or do not end in ".desktop".
4. LOW / UNCERTAIN - PageEditor.tsx:76 + SaveIndicator.tsx:22-28: updates are de-duplicated by `at` (performance.now()). Two different save states in the same
   timer tick (coarsened clock) would drop the later one, e.g. an "error" right after another state. Needs same-tick timing; I could not trigger it. Fix: compare a counter, not `at`.
5. LOW (by design) - saveIndicator.ts advance(): after one save succeeds, typing refreshes changedAt, so "Saved" stays up while newer edits wait in the 400 ms debounce.
   It can never hide a failure (failed wins first in saveNotice and is cleared only by a "saved" event), but it can say "Saved" for up to ~0.4 s of unsaved text.

## 1. Each problem
- Panels overflow: DONE as far as the code goes (min-width:0 rules, shortenFilePath + test, title tooltip). I did not look at the CSS rendering or re-run the 1000/700 px check.
- .gitignore: DONE. summary.rs folder_summary uses ignore::WalkBuilder (git_ignore on, parents/global/exclude off, hidden on, follow_links false, SKIPPED_DIRS via filter_entry); list_dir and preview resolve_file also honour it; tests for ignored dir/file, nested, listing, preview.
- Open does nothing: PARTLY (finding 1). Waits for exit status, text fallback, folder fallback, off the async threads all exist; the error/toast path does not fire when the folder opens.
- Life blinking: DONE by reading. Pulsing dot and `breathe` removed from PageEditor/index.css; "Saving…" only after 600 ms; "Saved" fades and leaves after 2 s; red only while `failed`. I did not re-measure animationstart counts.

## 2. Security (all verified by reading)
- Webview only supplies project_id and rel_path; Rust canonicalizes and requires starts_with(root) (projects.rs project_path). Every command line gets that absolute canonical path, so a name starting with '-' becomes "/..." and cannot be an option. xdg-open, gtk-launch, xdg-mime args are fixed strings plus that path (and the xdg-mime id, finding 3).
- Launcher rule holds before any fallback: runs_when_opened (name list + exec bit, on the canonical path, so a symlink to a .sh is caught) makes file=target=folder, so open_steps(is_dir) = [System] only; no text app, no file run.
- 5 s wait: whole open runs in tauri::async_runtime::spawn_blocking; run_opener polls try_wait with sleep(25ms) on that thread and reaps a still-running child on a helper thread. Async runtime not blocked. (Timeout counts as success, documented.)
- .gitignore cannot reveal anything: summary uses hidden(true) and the skip-dir filter, which negation rules do not override; preview checks is_visible (hidden / skipped dirs) first, then gitignore; list_dir keeps its hidden/skip checks ahead of the rules (checked in diff context, not whole file). `!.env` or `!node_modules` therefore reveal nothing. Rules can only hide. follow_links(false) and the symlink skip remain; a symlinked .gitignore can only add hide-patterns. Parents not read.

## 3. Correctness
- Save indicator: failed is set on "error", survives "pending"/"saving", cleared only by "saved". Timer: single setTimeout in useEffect with clearTimeout cleanup; PageEditor is keyed by page.id (LifeScreen.tsx:302), so a page change unmounts the indicator and its timer.
- Walk: MAX_WALK_ENTRIES 50,000 still checked (summary.rs:164) with truncated=true; counted entries are non-hidden, non-symlink, non-skipped, non-ignored, as before. Only change: visit order, so which files are dropped when truncated may differ.

## Status (26 November 2026): every finding is resolved in main

1. FIXED. `open_project_path` now returns `Ok(OpenOutcome::OpenedFolder)` when the Folder step was the one that opened (commands.rs ~1913), and the screen shows the toast on that outcome (`ProjectsScreen.tsx` openInSystem, `ipc.ts` projectOpen → `"opened_folder"`). The intended case is reachable; the Err(NoApp) shape from the original suggestion was superseded by an explicit outcome value, which also tells the screen which message to show (with or without the extension).
2. FIXED. `text_default_command` runs `xdg-mime query default` with the same try_wait/25 ms poll and OPEN_WAIT deadline as the opener (commands.rs ~1839-1858).
3. FIXED. `is_desktop_id` (commands.rs ~1873) rejects ids that do not end in `.desktop`, start with `-`, or contain characters outside `[A-Za-z0-9._-]`.
4. FIXED. `PageEditor.setSaveState` forces each update to a strictly later `at` (`Math.max(performance.now(), previous.at + 0.001)`, PageEditor.tsx ~105), so two states in one clock tick cannot collide. `SaveIndicator` compares `seenAt !== at`, not the timestamp value.
5. Fixed to the intended behaviour: `advance` on "pending" refreshes `changedAt` without touching `savedAt`, which keeps "Saved" up during the 400 ms debounce by design; a failure always wins ("Not saved" until a later save clears it).
