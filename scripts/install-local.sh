#!/usr/bin/env bash
# Build Horus in release mode and install it for the current user, Linux only.
#
# Layout (the same one Tauri's own resource lookup expects, translated to $HOME):
#   ~/.local/bin/horus          the app binary
#   ~/.local/bin/horus-mcp      the MCP helper, next to the app binary
#   ~/.local/lib/Horus/         connector sources, found through resource_dir()
#   ~/.local/share/applications/horus.desktop
#   ~/.local/share/icons/hicolor/256x256/apps/horus.png
#
# Tauri resolves resources as <exe dir>/../lib/Horus, so the binary has to live
# in a bin/ folder and the resources in its sibling lib/Horus. The vault data
# folder (~/.local/share/app.horus.desktop) is never touched here.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

bin_dir="$HOME/.local/bin"
lib_dir="$HOME/.local/lib/Horus"
connector_dir="$lib_dir/connectors"
app_dir="$HOME/.local/share/applications"
icon_dir="$HOME/.local/share/icons/hicolor/256x256/apps"

command -v pnpm >/dev/null || {
    echo "install-local: pnpm is required" >&2
    exit 1
}
command -v cargo >/dev/null || {
    echo "install-local: cargo is required" >&2
    exit 1
}

version="$(node -p "require('./apps/desktop/src-tauri/tauri.conf.json').version")"

echo "install-local: Horus $version"

echo "install-local: frontend dependencies"
pnpm install --frozen-lockfile

echo "install-local: release build (app)"
pnpm --filter @horus/desktop tauri build --no-bundle

echo "install-local: release build (horus-mcp)"
cargo build --release -p horus-mcp

app_binary="target/release/horus-desktop"
mcp_binary="target/release/horus-mcp"
for binary in "$app_binary" "$mcp_binary"; do
    if [ ! -x "$binary" ]; then
        echo "install-local: expected $binary after the build" >&2
        exit 1
    fi
done

echo "install-local: binaries into $bin_dir"
install -d "$bin_dir"
install -m755 "$app_binary" "$bin_dir/horus"
install -m755 "$mcp_binary" "$bin_dir/horus-mcp"

# A --no-bundle binary carries no resources, so copy the connector packages
# where resource_dir() looks for them.
echo "install-local: connector sources into $connector_dir"
rm -rf "$connector_dir"
for name in vklass google; do
    case "$name" in
    vklass) package=vklass ;;
    google) package=google_connector ;;
    esac
    src="connectors/$name"
    dst="$connector_dir/$name"
    install -d "$dst/src/$package"
    install -m644 "$src/run.py" "$src/requirements.txt" "$dst/"
    install -m644 "$src/src/$package/"*.py "$dst/src/$package/"
done

echo "install-local: icon"
install -d "$icon_dir"
install -m644 apps/desktop/src-tauri/icons/icon.png "$icon_dir/horus.png"

echo "install-local: desktop entry"
install -d "$app_dir"
cat >"$app_dir/horus.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Horus
Comment=Local encrypted memory
Exec="$bin_dir/horus"
Icon=horus
Terminal=false
Categories=Office;Utility;
StartupWMClass=horus
EOF
chmod 644 "$app_dir/horus.desktop"

command -v update-desktop-database >/dev/null && update-desktop-database "$app_dir" || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -f -t \
    "$HOME/.local/share/icons/hicolor" || true

echo "install-local: done, Horus $version is in the app launcher"
