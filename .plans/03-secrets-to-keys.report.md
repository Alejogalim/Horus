All checks are green. Here's what I implemented for Plan 03:

**Python connector**
- `storage.py`: removed `credentials_file`/`load_credentials`/`save_credentials`; added `remove_legacy_credentials()`.
- `paths.py`: session dir now defaults to `~/.local/share/horus-vklass-dev/session` instead of the repo; removed `credentials_file`; refreshed the docstring. `_write` already sets `0600`, and `session_dir` keeps `0700`.
- `server.py`: starts with empty in-memory credentials, `configure` only assigns them, a stale `credentials.json` is unlinked at startup, and `clear_credentials` no longer touches a file.

**Rust**
- `mcp.rs`: `McpClient::spawn` now takes `envs: &[(&str, &Path)]`.
- `connector_host.rs`: added `session_dir` + in-memory `secrets`; `with_client` creates the 0700 dir, passes `HORUS_VKLASS_SESSION_DIR`, and sends the remembered secrets. Added `set_secrets`; `stop()` forgets them; `set_credentials` rolls back to the previous pair on failure; `sign_out` deletes `storage_state.json` and clears secrets when asked. `Connectors::new(root, data_dir)` wires the vklass session path (Google unchanged).
- `commands.rs`: added `vklass_key`, `upsert_vklass_key` (create once, then update) and `trash_vklass_key`; saving credentials writes Keys only after `check_auth`; sign-out-with-remove trashes the entry; unlock loads the key into the connector before resuming.
- `backup.rs`: test proving no `storage_state.json` or `connectors/` path reaches a backup.
- Tests for secret forgetting, single-entry upsert, and trash-on-sign-out.

**Verification** — all passed: `cargo fmt --check`, clippy `-D warnings`, `cargo test --workspace`, `pytest` (17), `pnpm typecheck/lint/test`, and `bindings.ts` is unchanged.
