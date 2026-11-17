#!/usr/bin/env bash
# Remove what scripts/install-local.sh installed. The vault data folder is kept.
set -euo pipefail

bin_dir="$HOME/.local/bin"
lib_dir="$HOME/.local/lib/Horus"
app_dir="$HOME/.local/share/applications"
icon_dir="$HOME/.local/share/icons/hicolor/256x256/apps"
vault_dir="$HOME/.local/share/app.horus.desktop"

rm -f "$bin_dir/horus" "$bin_dir/horus-mcp"
rm -rf "$lib_dir"
rm -f "$app_dir/horus.desktop"
rm -f "$icon_dir/horus.png"

command -v update-desktop-database >/dev/null && update-desktop-database "$app_dir" || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -f -t \
    "$HOME/.local/share/icons/hicolor" || true

echo "uninstall-local: Horus removed"
echo "uninstall-local: your vault was kept at $vault_dir"
