# 07 Local release (installed on my computer)

## Goal
One command builds Horus in release mode and installs it for the current user, so it opens from the app launcher with its icon, with no terminal and no checkout needed to run it.

## Scope (vertical slice)
Build script + desktop entry + icon, Linux only (the user's machine is Arch/Omarchy, so no `.deb`). **Out of scope:** installers for other systems (plan 08), code signing, auto-update, tray, any Rust or frontend code change.

## Implementation
Work in the repo root.
1. **`scripts/install-local.sh`** (bash, `set -euo pipefail`, executable):
   - `pnpm install --frozen-lockfile`, then `pnpm --filter @horus/desktop tauri build --no-bundle` (plain release binary; the frontend is built by `beforeBuildCommand`). Also builds `horus-mcp`: `cargo build --release -p horus-mcp`.
   - Install to `~/.local/share/horus/`: `horus` (the Tauri binary, `target/release/horus` or the actual binary name from `apps/desktop/src-tauri/Cargo.toml`) and `horus-mcp` **in the same folder** (the app finds the MCP helper next to its own exe, `door_commands.rs:207`). Symlink `~/.local/bin/horus` -> the binary.
   - The connector sources are bundled resources in `tauri.conf.json`; a `--no-bundle` binary does not carry them. Copy `connectors/vklass` and `connectors/google` (only `run.py`, `requirements.txt`, `src/`) to `~/.local/share/horus/connectors/` and check how `ConnectorPaths` (`crates/horus-core/src/connectors/mod.rs`) finds them for a non-bundled binary; if it cannot, use `pnpm tauri build --bundles appimage` instead and install the AppImage as `~/.local/share/horus/Horus.AppImage` (still one command, still no code change). Pick whichever works and write the choice in Notes of the report.
   - Icon: copy `apps/desktop/src-tauri/icons/icon.png` to `~/.local/share/icons/hicolor/256x256/apps/horus.png`.
   - Desktop entry `~/.local/share/applications/horus.desktop`: `Name=Horus`, `Comment=Local encrypted memory`, `Exec=<installed binary>`, `Icon=horus`, `Terminal=false`, `Type=Application`, `Categories=Office;Utility;`, `StartupWMClass=horus` (confirm the real window class with the app running and fix it). Then `update-desktop-database ~/.local/share/applications` and `gtk-update-icon-cache -f -t ~/.local/share/icons/hicolor` if present (ignore failures).
   - Idempotent: running it again replaces the install. Never touches `~/.local/share/app.horus.desktop` (the vault data folder).
2. **`scripts/uninstall-local.sh`**: removes exactly the files above, and prints that the vault data folder is kept.
3. **README** "Development": a short "Install on this computer" section with the two commands.
4. No version bump here; read it from `tauri.conf.json`.

## Acceptance criteria
- [ ] `scripts/install-local.sh` completes on a clean checkout with Rust, pnpm and the Tauri system libraries installed.
- [ ] Horus appears in the app launcher with the Horus icon and starts from there with no terminal; the vault opens and the existing data is intact.
- [ ] The door's MCP helper works from the installed copy (Settings shows a valid `horus-mcp` path that exists).
- [ ] Connector Setup panel finds the bundled connector sources from the installed copy (Experimental on).
- [ ] Re-running the script replaces the install; `uninstall-local.sh` removes it and leaves the vault data folder.

## Verify
```
bash -n scripts/install-local.sh scripts/uninstall-local.sh
scripts/install-local.sh
test -x ~/.local/bin/horus && test -f ~/.local/share/applications/horus.desktop && desktop-file-validate ~/.local/share/applications/horus.desktop
```
Manual: launch from the launcher, unlock the vault, confirm the icon and the Connector screen. No Rust or frontend file may change (`git diff --stat` shows only `scripts/` and `README.md`).

## Notes
- Icon is 256x256 only; fine for the launcher. A larger icon set belongs to plan 08.
- Do not run the installed app against a real vault during the script; the script only installs.
- Wayland (Hyprland): the window class comes from the app id `app.horus.desktop`; `StartupWMClass` may need that value.
