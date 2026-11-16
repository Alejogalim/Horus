# 04 Experimental switch and connector status screen

## Goal
Browser connectors (Vklass, Google) are off until the user turns on "Experimental connectors" in the Vault panel; when on but Python/Camoufox is missing, a status screen says exactly what is missing and how to fix it.

## Scope (vertical slice)
Vault settings, Rust host gate, requirements probe command, Tauri bundle resources, UI (Vault panel toggle, nav gate, status screen). **Out of scope:** the one-click installer (plan 05), docs/CI (06), removing connectors from any build (they ship in release builds), Windows specifics, changing connector protocol.

## Implementation
Work in `/home/alejogalim/orca/workspaces/Horus/experimental-switch`.
1. **Setting** `apps/desktop/src-tauri/src/hardening/mod.rs` (+ `hardening_commands.rs`): follow how `HardeningSettings` loads/saves from the vault `settings` table. Add a bool `experimental_connectors`, default `false`, with commands `experimental_get() -> bool` and `experimental_set(enabled: bool)`. Register in `lib.rs` (`collect_commands` list). Persist only in the unlocked vault; it is not readable while locked.
2. **Host gate** `apps/desktop/src-tauri/src/connector_host.rs`: `Connectors` gets `set_enabled(bool)` (an `AtomicBool`, default false, shared by both hosts). `with_client` returns `Error::Connector("experimental connectors are turned off")` when disabled, before spawning anything. `set_enabled(false)` calls `stop_all()` then `resume_all()` semantics must stay valid (disabled flag separate from the `stop` flag used by locking). On unlock (where `resume_all()` is called in `commands.rs`) load the setting and call `set_enabled`. `experimental_set` applies it immediately.
3. **Requirements probe** new `apps/desktop/src-tauri/src/connector_check.rs`: `pub fn check(paths: &ConnectorPaths) -> Requirements { python_found, entry_found, packages_ok, camoufox_ok, problems: Vec<String> }`. `python_found`/`entry_found` come from `ConnectorPaths` fields; `packages_ok` runs `<python> -c "import camoufox, mcp"` (5s timeout, exit code); `camoufox_ok` runs `<python> -m camoufox path` (verify the subcommand exists in the pinned Camoufox version; if not, fall back to checking the import only and say so in a comment). `problems` holds one plain sentence each plus the exact fix command (e.g. `python3 -m venv connectors/vklass/.venv && connectors/vklass/.venv/bin/pip install -r connectors/vklass/requirements.txt`, `.venv/bin/python -m camoufox fetch`). Command `connectors_requirements() -> Vec<ConnectorRequirementsDto>` (one per connector id, blocking thread like `connector_status`). Works when disabled or locked (it spawns no connector, only the probes).
4. **Bundle** `apps/desktop/src-tauri/tauri.conf.json` `bundle.resources`: ship each connector's `run.py`, `requirements.txt` and `src/` (not `.venv`, tests, `__pycache__`) under `connectors/<name>/`, matching what `connectors_root` expects in non-debug builds (`resource_dir/connectors`). Confirm with `cargo tauri build --no-bundle` or inspect the resolved paths; a missing venv is expected here (plan 05 creates it).
5. **UI**:
   - `apps/desktop/src/features/vault/VaultPanel.tsx`: new "Experimental connectors" toggle with one-line warning ("Runs a local browser to read Vklass and Google; may break"). Wrap calls in `ipc.ts` (`experimentalGet/Set`, `connectorsRequirements`).
   - `apps/desktop/src/app/Shell.tsx`: hide the Connector nav item and its command-palette entry when off. Any Mail/Organizer button that starts a connector sign-in/sync shows "Turn on Experimental connectors in Vault settings" instead of an error.
   - `apps/desktop/src/features/connector/ConnectorScreen.tsx`: new top panel "Setup" (above the tool console) shown when enabled and `connectors_requirements` reports problems: per-connector checklist (Python, packages, Camoufox, connector files) with the fix commands in copyable code blocks and a "Check again" button. Hide it when all ok. Style with existing tokens (dark + red, restrained).
6. **Tests**: Rust: default is off and `with_client` errors while disabled without spawning; enabling then disabling stops the client; `check` on a `ConnectorPaths` with missing python/entry yields problems (no process spawned); setting round-trips through the vault. Frontend vitest: toggle calls `experimentalSet`, nav item hidden when off, Setup panel lists problems.

## Acceptance criteria
- [ ] Fresh vault: Connector item hidden, no Python process ever starts, Mail/Organizer connect buttons point to the switch.
- [ ] Turning the switch on shows the Connector item; turning it off stops running connectors immediately and survives lock/unlock.
- [ ] With the venv removed (or `HORUS_VKLASS_CONNECTOR_PYTHON` pointing nowhere) and the switch on, the Setup panel names what is missing with the exact fix command; "Check again" clears it after fixing.
- [ ] With everything installed, no Setup panel and connectors work as before (`VKLASS_FIXTURES=1` demo).
- [ ] Release bundle contains the connector sources; door and Keys untouched.

## Verify
```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
connectors/vklass/.venv/bin/python -m pytest connectors/vklass/tests
pnpm typecheck && pnpm lint && pnpm test
```
All green; `bindings.ts` regenerates via `cargo test -p horus-desktop` and the diff should contain only the new commands. Manual: run the app, toggle, rename a `.venv`, see the panel.

## Notes
- Existing users of the connectors lose nothing but must flip the switch once; default off is deliberate.
- Keep `stop` (lock) and `enabled` (switch) separate flags.
- Never hand-edit `bindings.ts`.
- Plan 05 will add the installer to this panel; leave the checklist structure easy to extend (a `fix` per problem).
