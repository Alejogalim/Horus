# 03 Vklass secrets to Keys, sessions to the data folder

## Goal
Saving the Vklass sign-in puts the password in Keys as an entry "used by Vklass" (no plaintext file anywhere), and the browser session lives in a private folder in the data dir, outside backups.

## Scope (vertical slice)
Python connector storage, MCP spawn env, Rust connector host, Tauri commands, Keys screen shows the entry. **Out of scope:** Experimental switch and status screen (04), docs/threat model/CI (05), migrating an old `credentials.json` (no real users yet: just ignore and delete it if found), an editable "used by" field in `KeyForm`, the Google connector (leave its storage as is), Windows ACLs.

## Implementation
Work in `/home/alejogalim/Documents/Projects/Horus`.
1. **Python** `connectors/vklass/src/vklass/storage.py`, `server.py`, `paths.py`:
   - Credentials are memory only. Delete `credentials_file()`, `save_credentials`, `load_credentials`. In `server.py` start with `username, password = "", ""` (line ~33); `configure` just assigns the incoming secrets (keep the fixtures branch); drop the `load_credentials` fallback. `clear_credentials` clears memory + session + `browser.close()` (already does) and no longer touches a credentials file.
   - On startup, if an old `credentials.json` exists in the session dir, unlink it.
   - `paths.session_dir()`: no default inside the repo. If `HORUS_VKLASS_SESSION_DIR` is unset, use `~/.local/share/horus-vklass-dev/session` (dev fallback only). Keep `mkdir` + `chmod 0o700`; also `chmod 0o600` on `storage_state.json` after write (check `_write`).
   - Update the stale docstring in `paths.py`.
2. **Spawn env** `crates/horus-core/src/connectors/mcp.rs`: `McpClient::spawn` gains `envs: &[(&str, &Path)]` (apply with `command.env`); update the callers/tests (`spawn(.., &[])`).
3. **Host** `apps/desktop/src-tauri/src/connector_host.rs`:
   - `ConnectorHost` gets `session_dir: Option<PathBuf>` (set by `Connectors::new(root, data_dir)` → `data_dir/connectors/vklass/session`; Google gets `None` and is unchanged) and `secrets: Mutex<Option<(String, String)>>` (in-memory only).
   - `with_client`: create the session dir (0700, create_dir_all + `set_permissions`, unix only), pass `HORUS_VKLASS_SESSION_DIR` via `spawn`, and send the in-memory secrets (not `{}`) in the initial `configure`.
   - New `pub fn set_secrets(&self, Option<(String, String)>)`. `stop()` also sets secrets to `None` (so locking forgets the password).
   - `set_credentials`: keep the order configure → clear_session → check_auth; on success keep the pair in `secrets`; on failure reset `secrets` to the previous value.
   - `sign_out(remove_credentials)`: after `clear_session`, delete `storage_state.json` from `session_dir` if still there; if `remove_credentials`, set `secrets = None`.
   - Update `Connectors::new` call in `lib.rs:228` (use the data dir already available there) and the test at `connector_host.rs:401`.
4. **Keys glue** `apps/desktop/src-tauri/src/commands.rs` (+ `keys_commands.rs` helpers if cleaner):
   - Helper `vklass_key(ws) -> Option<KeySummary>`: first non-trashed key from `ws.list_keys()` with `used_by == Some("Vklass")`.
   - `vklass_set_credentials`: after `set_credentials` succeeds, upsert via `with_workspace`: `update_key` (new secret, username) if the entry exists, else `create_key` with name "Vklass sign-in", `used_by: Some("Vklass")`, username, secret = password, a suitable existing `KeyKind` (login/password), no url. Never write Keys before `check_auth` passes.
   - `vklass_sign_out(remove_credentials=true)`: `trash_key` the entry too (recoverable from Keys trash).
   - Where the unlock path calls `vklass.resume()` (~L403 and the other resume spots), first read the key (`key_secret`) and call `vklass.set_secrets(Some((username, password)))`, or `None` if there is no entry. If the user deleted the entry in Keys, the connector then reports not configured.
5. **Backups** `crates/horus-core/src/domain/backup.rs` (test only): add a test that after `backup()` no file under the backup folder is named `storage_state.json` or sits under a `connectors/` path, with a fake `connectors/vklass/session/storage_state.json` placed next to the vault.
6. **Tests**: Python `connectors/vklass/tests/` — update tests that used `credentials_file`/`save_credentials`; add: `configure` never writes a credentials file; old `credentials.json` is removed on startup; `storage_state.json` is 0600 and the folder 0700 (skip on Windows). Rust: host `set_secrets`/`stop` clears; Keys upsert creates once then updates (no duplicate); sign-out with remove trashes the entry.

## Acceptance criteria
- [ ] After saving the Vklass sign-in, Keys lists "Vklass sign-in" with used-by "Vklass"; searching "Vklass" finds it.
- [ ] No `credentials.json` exists anywhere after sign-in; `grep -r` for the password under the data dir and `connectors/` finds nothing in plaintext files.
- [ ] `<data_dir>/connectors/vklass/session` is mode 0700 and `storage_state.json` 0600.
- [ ] A wrong password leaves no session file and no Keys entry.
- [ ] Locking then unlocking restores the connector without asking for the password again; the password never touches disk.
- [ ] Sign-out deletes `storage_state.json`; sign-out with "remove credentials" also moves the Keys entry to trash and the connector reports not configured.
- [ ] Deleting the Keys entry by hand makes Vklass report not configured at the next unlock.
- [ ] Backups never contain the session folder.
- [ ] Door and change feed expose nothing new (Keys stay unreachable from the door).

## Verify
```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
connectors/vklass/.venv/bin/python -m pytest connectors/vklass/tests
pnpm typecheck && pnpm lint && pnpm test
git diff --exit-code apps/desktop/src/lib/bindings.ts
```
All green. Manual demo: run the app, sign in to Vklass (or use `VKLASS_FIXTURES=1`), open Keys and see the entry, `ls -ld`/`ls -l` the session folder, lock and unlock.

## Notes
- The Keys entry is encrypted by the vault's SQLCipher only; the door has no route to Keys. Keep the read in the vault-unlocked path.
- Fixtures mode (`VKLASS_FIXTURES=1`) must keep working with no password.
- Tests use `HORUS_VKLASS_SESSION_DIR` with a temp dir; keep that override.
- `bindings.ts` regenerates with `cargo test -p horus-desktop`; never hand-edit. This slice adds no new commands, so it should not change.
