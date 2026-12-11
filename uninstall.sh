#!/usr/bin/env bash
set -euo pipefail

BIN_DIR="${XDG_BIN_HOME:-$HOME/.local/bin}"
DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}"
APP_DIR="$DATA_DIR/applications"
ICON_BASE="$DATA_DIR/icons/hicolor"

rm -f "$BIN_DIR/lumagrade"
rm -f "$APP_DIR/lumagrade.desktop"
rm -f "$ICON_BASE/128x128/apps/lumagrade.png"
rm -f "$ICON_BASE/256x256/apps/lumagrade.png"
rm -f "$ICON_BASE/512x512/apps/lumagrade.png"

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f -t "$ICON_BASE" >/dev/null 2>&1 || true
fi

echo "Lumagrade has been removed from your system."
