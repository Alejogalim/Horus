# 08 Release installers (GitHub Releases: Linux and Windows)

## Goal
Pushing a tag `vX.Y.Z` builds installers for Linux (AppImage and .deb) and Windows (NSIS .exe and .msi) in GitHub Actions and attaches them to a draft GitHub Release.

## Scope (vertical slice)
CI workflow, bundle config and release docs. **Out of scope:** macOS, code signing (installers will be unsigned: Windows SmartScreen warns), auto-update, Windows door socket and sleep lock (not supported yet, documented), changing app code unless the Windows build does not compile (then fix only that and say so).

## Implementation
1. **`.github/workflows/release.yml`**: triggers `push: tags: ['v*']` and `workflow_dispatch`. `permissions: contents: write`. Matrix `os: [ubuntu-22.04, windows-latest]`, `fail-fast: false`.
   - Steps: checkout; Linux only: install the same apt libraries as `ci.yml` (`libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev librsvg2-dev libayatana-appindicator3-dev libssl-dev pkg-config`, plus `libfuse2` and `patchelf` if the AppImage needs them); `dtolnay/rust-toolchain` using the version in `rust-toolchain.toml`; `Swatinem/rust-cache@v2`; `pnpm/action-setup@v4`; `actions/setup-node@v4` node 22 with pnpm cache; `pnpm install --frozen-lockfile`; then `tauri-apps/tauri-action@v0` with `projectPath: apps/desktop`, `tagName: ${{ github.ref_name }}` (for `workflow_dispatch` use `v0.0.0-test`), `releaseName: 'Horus ${{ github.ref_name }}'`, `releaseDraft: true`, `prerelease: false`, `args` per OS.
   - Windows: OpenSSL is needed if SQLCipher is not vendored. Check `crates/horus-core/Cargo.toml` features; if it is not vendored, install OpenSSL via `choco install openssl` or vcpkg and set `OPENSSL_DIR`; mirror what `scripts/test-desktop.ps1` does for the local Windows build.
   - Also build and attach `horus-mcp` (the door helper) next to the app: Tauri `bundle.externalBin` (needs the target-triple suffix) or a release asset `horus-mcp-<os>`; pick the simplest that makes the installed app find `horus-mcp` next to its exe (`door_commands.rs:207`). On Windows the socket is unsupported, so there only attach it if it builds.
2. **`apps/desktop/src-tauri/tauri.conf.json`** `bundle`: `targets` -> `["appimage","deb","nsis","msi"]`; add `category: "Productivity"`, `shortDescription`, `longDescription`, `publisher`; `windows.nsis.installMode: "currentUser"`; keep `resources` (connector sources). Icons: generate the full set from `icons/icon.png` with `pnpm --filter @horus/desktop tauri icon icons/icon.png` (the source must be square; if 256px is too small for the generator, tell the user and use it anyway); commit the generated icons and list them in `bundle.icon`.
3. **Docs**: README "Releases" section (how to tag, where installers appear, install on Windows and Linux, SmartScreen warning because unsigned, Python 3.10+ needed for connectors, the Windows door limits: HTTP API works, local socket and sleep lock do not). Add a "Release" row update in `docs/ROADMAP.md` "Where things stand". Add a Windows note to `docs/THREAT_MODEL.md` supply chain (TM-008): unsigned artifacts built in CI, checksums published in the release.
4. Add SHA-256 checksums: a final job (or step) that, after the matrix, downloads the release assets and uploads `SHA256SUMS`.
5. Do NOT create or push a tag. The user tags after review.

## Acceptance criteria
- [ ] `release.yml` is valid YAML and does not run on normal pushes or PRs.
- [ ] A manual `workflow_dispatch` run (user does this) produces a draft release with `.AppImage`, `.deb`, `-setup.exe`, `.msi` and `SHA256SUMS`.
- [ ] `cargo build --release` for the Windows target is reasoned to be fine, or the CI run proves it; any Windows-specific fix is minimal and listed.
- [ ] Existing `ci.yml` untouched; icons regenerated and the app still builds (`pnpm build`).
- [ ] README explains tagging, installing and the unsigned warning.

## Verify
```
python3 -c "import yaml;yaml.safe_load(open('.github/workflows/release.yml'))"
pnpm build && cargo check --workspace
git diff --stat   # only .github/, apps/desktop/src-tauri/{tauri.conf.json,icons/}, docs/, README.md, .plans/
```
Real proof is the Actions run after the user triggers it manually; the builder cannot run it. Report anything unverified.

## Notes
- Linux runner is `ubuntu-22.04` so the AppImage works on older glibc.
- The Windows build uses `http://ipc.localhost` already in the CSP; no change.
- Unsigned: no signing secrets exist yet; leave a commented-out placeholder for `TAURI_SIGNING_PRIVATE_KEY` only if updater is added later (not now).
- Connectors need system Python; the Setup panel's Install button covers it (plan 05); Windows uses `py -3`.
