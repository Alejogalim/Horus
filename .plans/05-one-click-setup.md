# 05 One-click connector setup

## Goal
In a packaged build (no checkout), the Setup panel has an "Install" button that builds the connector's Python environment in the data folder and downloads Camoufox, with live progress, so the connectors work afterwards.

## Scope (vertical slice)
Path resolution (core), installer (Rust host), commands, Setup panel UI. **Out of scope:** bundling Python itself, installing system Python, Windows polish, auto-updating packages, uninstall UI beyond a "Remove environment" button, touching connector protocol, door and Keys.

## Implementation
Work in `/home/alejogalim/Documents/Projects/Horus`. Builds on plan 04 (Setup panel, `connector_check.rs`, `Connectors`, Experimental switch).
1. **Path resolution** `crates/horus-core/src/connectors/mod.rs` `ConnectorPaths::resolve_with(prefix, default_dir)`: add an optional `venv_dir: Option<&Path>` (new fn `resolve_with_venv`; keep `resolve_with` as wrapper so tests/callers don't break). Python order: env `HORUS_<P>_CONNECTOR_PYTHON` > `<dir>/.venv` python if it is a file (dev checkout) > `<venv_dir>/bin/python` (`Scripts/python.exe` on Windows). Entry unchanged. `Connectors::new(root, data_dir)` in `connector_host.rs` passes `data_dir/connectors/<name>/.venv` as `venv_dir`.
2. **Installer** new `apps/desktop/src-tauri/src/connector_install.rs`: `install(name, paths_info, progress: impl Fn(Step))`. Steps, each a child process with stdout/stderr lines streamed to `progress`:
   1. find system python: `HORUS_SYSTEM_PYTHON` env, else `python3`, else `python` (Windows `py -3`); require >= 3.10 (`<py> -c "import sys;print(sys.version_info[:2]>=(3,10))"`), else fail with a plain message.
   2. `<py> -m venv <venv_dir>`
   3. `<venv>/python -m pip install --disable-pip-version-check -r <connector_dir>/requirements.txt` (requirements are pinned; do not loosen).
   4. `<venv>/python -m camoufox fetch`
   One install at a time (a `Mutex`/`AtomicBool`; second call errors "already installing"). Refuse while Experimental is off. On failure: leave the venv for retry, report the failing step + last 20 lines. Timeouts: 10 min pip, 20 min fetch. Remove half-built venv only via "Remove environment" (`remove_dir_all` of `venv_dir`, only if it is inside `data_dir/connectors`; check the canonical path).
3. **Commands** in a new `connector_install_commands.rs`, registered in `lib.rs`: `connector_install(name: String)` (async, spawns thread, emits Tauri event `connector-install-progress` `{ name, step, line }` and a final `{ name, done, error? }`), `connector_install_remove(name)`. After success call the plan-04 requirements probe so the UI refreshes. Works only for ids `vklass`, `google`; reject others.
4. **UI** `apps/desktop/src/features/connector/ConnectorScreen.tsx` Setup panel (from plan 04): per connector an "Install" button (primary, red accent) shown when python/packages/camoufox problems exist; on click shows a step list (Python found / Environment / Packages / Browser) with a scrolling log of the streamed lines, then re-runs "Check again". Hide the manual fix commands behind "Show manual steps". "Remove environment" as a quiet secondary action. Add wrappers in `ipc.ts` and an event listener hook; never hand-edit `bindings.ts`.
5. **Tests**: core: venv path is used only when `<dir>/.venv` python is absent; env var still wins. Rust: installer with `HORUS_SYSTEM_PYTHON` pointing at a fake script that logs its args asserts the step order and that a failing step stops the run and reports the tail; remove refuses a path outside `data_dir/connectors`; second concurrent install errors. Frontend vitest: Install button shows when problems exist, progress lines render, success clears the panel.

## Acceptance criteria
- [ ] Packaged build (or checkout with `.venv` renamed and no env var) + Experimental on: Setup panel Install builds `<data>/connectors/<name>/.venv`, installs pinned requirements, fetches Camoufox, and the panel disappears.
- [ ] A dev checkout with its own `connectors/<name>/.venv` keeps using it (nothing installed in the data dir).
- [ ] Python missing or older than 3.10: plain message, nothing created.
- [ ] A failed pip step shows the last lines and can be retried; no second install runs at once.
- [ ] Remove environment deletes only the data-dir venv.
- [ ] Door, Keys and the backup/export contents unchanged (venv is outside backups, like sessions).

## Verify
```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
connectors/vklass/.venv/bin/python -m pytest connectors/vklass/tests
pnpm typecheck && pnpm lint && pnpm test
```
All green; `bindings.ts` diff only the new commands. Manual: rename `connectors/*/.venv`, run the app, Install, then `VKLASS_FIXTURES=1` demo works.

## Notes
- Network is used only by pip and `camoufox fetch`, on an explicit click; say so on the button ("Downloads about N MB").
- Keep installs under the data dir and never run as root or with `--user`.
- Concurrency: installer is separate from the `stop`/`enabled` flags; lock during install does not kill it, but connectors spawned after it must still respect them.
- Plan 06 documents this flow in the threat model (new network egress, pinned packages).
