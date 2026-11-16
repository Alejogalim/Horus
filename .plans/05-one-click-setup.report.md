Implemented plan 05. One-click setup now works end to end.

What changed:
- **Core paths** (`connectors/mod.rs`): added `resolve_with_venv`; interpreter order is env var → checkout `.venv` → data-dir venv. `Connectors::new` passes `data/connectors/<name>/.venv`.
- **Installer** (`connector_install.rs`): finds Python ≥3.10, creates the venv, installs pinned requirements, fetches Camoufox; streams lines, enforces one install at a time, keeps the half-built venv for retry, reports failing step + last 20 lines, and removal only deletes a canonical path inside `data/connectors`.
- **Commands** (`connector_install_commands.rs`): `connector_install` / `connector_install_remove`, registered in `lib.rs`/`build.rs`/capabilities, with generated bindings and permissions.
- **UI**: `ConnectorSetup` gained an Install button (only for python/packages/camoufox problems), live step list + log, retry/remove actions, and manual commands behind “Show manual steps”. Wired through `ipc.ts` + `useConnectorInstall` and the Connector screen, which re-runs the probe when an install settles.

Verification: `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings`, `cargo test --workspace`, `pnpm typecheck`, `pnpm lint`, and `pnpm test` all pass. The Vklass pytest step couldn’t run here because this worktree has no `connectors/*/.venv`.
