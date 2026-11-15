Done. The merge of PR #11 is complete and committed as `3e40c33`, with `d3280cb` (pr-11) as its second parent; no conflict markers remain and the working tree is clean apart from the untracked `.plans/`.

What I finished this turn (the previous run had only done part of it):
- Resolved the remaining conflicts: `commands.rs` (dropped stray markers, fixed the mail `From` impls and test helpers), `build.rs`, `capabilities/default.json`, `lib.rs`, `Shell.tsx`, `ShortcutSheet.tsx`, `index.css`, `ipc.ts`.
- Completed the Inbox→Mail rename: his nine commands are `mail_*`, his permissions renamed plus a new `mail_status.toml`, `emit_mail_*` helpers, `MailScreen.tsx` from his `InboxScreen.tsx`, CSS `.inbox-*` → `.mail-*` for his block, Life `InboxScreen`/`inbox_*` untouched.
- Merged Shell: five original sections keep Ctrl+1–5, Organizer Ctrl+6, Mail Ctrl+7 with the unread badge; Connector keeps its ribbon button and palette entry.
- Updated all test callers of `AppState::new` to the 3-arg signature, renumbered decision docs to 0008/0009 with links fixed, added the README migration note, regenerated bindings.

Verify results:
- `cargo fmt --all --check`: pass (ran `cargo fmt` first)
- `cargo clippy --workspace --all-targets -- -D warnings`: pass
- `cargo test --workspace`: pass (69 desktop unit, 7 http_api, 7 mcp, 2 stdio, 1 projects_locked; 3 ignored need Python)
- `pnpm typecheck`: pass
- `pnpm lint`: pass
- `pnpm test`: pass (127 desktop + 5 connectors)
- `pnpm build`: pass
- `git diff --stat -- apps/desktop/src/lib/bindings.ts` after a second `cargo test -p horus-desktop`: empty
- `horus-desktop` lib test binary ×30: 0 failures
- Python connector tests: skipped — `python3` exists but `pytest` is not installed and no venv is present

Conflicts not covered by a rule, resolved by keeping both:
- The Connector screen has no numeric shortcut now (his Ctrl+5 became Documents); it stays reachable via a ribbon button and command-palette entry.
- Backend event channels remain `inbox://changed` / `inbox://new` because the Mail UI and ipc listen on them; only the UI strings/commands are renamed to Mail.
