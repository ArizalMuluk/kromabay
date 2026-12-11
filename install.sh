#!/usr/bin/env bash
set -euo pipefail

# ==============================================================================
# Lumagrade Linux Installer
# Installs the `lumagrade` binary, application icons, and Desktop Menu entry.
#
# Install latest release from GitHub:
#   curl -fsSL https://raw.githubusercontent.com/ArizalMuluk/lumagrade/main/install.sh | bash
#
# Or build and install from a local clone (requires Rust/Cargo):
#   ./install.sh --from-source
# ==============================================================================

REPO="${LUMAGRADE_REPO:-ArizalMuluk/lumagrade}"
VERSION="${LUMAGRADE_VERSION:-latest}"
FROM_SOURCE=0

while [[ $# -gt 0 ]]; do
    case "$1" in
        --repo)
            REPO="$2"
            shift 2
            ;;
        --version)
            VERSION="$2"
            shift 2
            ;;
        --from-source)
            FROM_SOURCE=1
            shift 2
            ;;
        -h|--help)
            echo "Usage: $0 [--repo OWNER/REPO] [--version vX.Y.Z|latest] [--from-source]"
            exit 0
            ;;
        *)
            echo "Unknown argument: $1" >&2
            exit 1
            ;;
    esac
done

BIN_DIR="${XDG_BIN_HOME:-$HOME/.local/bin}"
DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}"
APP_DIR="$DATA_DIR/applications"
ICON_BASE="$DATA_DIR/icons/hicolor"

mkdir -p "$BIN_DIR" "$APP_DIR" \
    "$ICON_BASE/128x128/apps" \
    "$ICON_BASE/256x256/apps" \
    "$ICON_BASE/512x512/apps"

install_desktop_and_icons() {
    local src_root="$1"
    local bin_path="$BIN_DIR/lumagrade"

    cp "$src_root/assets/icons/lumagrade_128.png" "$ICON_BASE/128x128/apps/lumagrade.png"
    cp "$src_root/assets/icons/lumagrade_256.png" "$ICON_BASE/256x256/apps/lumagrade.png"
    cp "$src_root/assets/icons/lumagrade.png" "$ICON_BASE/512x512/apps/lumagrade.png"

    # Use absolute binary path so desktop launchers work regardless of shell PATH
    sed "s|^Exec=lumagrade|Exec=\"$bin_path\"|" \
        "$src_root/packaging/linux/lumagrade.desktop" \
        > "$APP_DIR/lumagrade.desktop"
    chmod 644 "$APP_DIR/lumagrade.desktop"

    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -f -t "$ICON_BASE" >/dev/null 2>&1 || true
    fi
}

if [[ "$FROM_SOURCE" -eq 1 ]]; then
    if [[ ! -f "Cargo.toml" ]]; then
        echo "Error: --from-source must be run from the root of the Lumagrade repository." >&2
        exit 1
    fi
    echo "==> Building Lumagrade (release) from source..."
    cargo build --release
    install -m 755 "target/release/lumagrade" "$BIN_DIR/lumagrade"
    install_desktop_and_icons "."
else
    ARCH="$(uname -m)"
    case "$ARCH" in
        x86_64|amd64) ASSET="lumagrade-linux-x86_64.tar.gz" ;;
        *)
            echo "No prebuilt binary for architecture $ARCH yet. Run with --from-source." >&2
            exit 1
            ;;
    esac

    if [[ "$VERSION" == "latest" ]]; then
        URL="https://github.com/$REPO/releases/latest/download/$ASSET"
    else
        URL="https://github.com/$REPO/releases/download/$VERSION/$ASSET"
    fi

    TMP_DIR="$(mktemp -d)"
    trap 'rm -rf "$TMP_DIR"' EXIT

    echo "==> Downloading Lumagrade from $URL ..."
    curl -fsSL "$URL" -o "$TMP_DIR/$ASSET"
    tar -xzf "$TMP_DIR/$ASSET" -C "$TMP_DIR"

    install -m 755 "$TMP_DIR/lumagrade" "$BIN_DIR/lumagrade"
    install_desktop_and_icons "$TMP_DIR"
fi

echo ""
echo "Lumagrade installed successfully."
echo "  Binary  : $BIN_DIR/lumagrade"
echo "  Launcher: $APP_DIR/lumagrade.desktop"
echo ""
echo "Launch Lumagrade from your Application Menu or run 'lumagrade' in a terminal."

if [[ ":$PATH:" != *":$BIN_DIR:"* ]]; then
    echo ""
    echo "Note: Add this line to ~/.bashrc or ~/.zshrc to run 'lumagrade' from any terminal:"
    echo "  export PATH=\"\$HOME/.local/bin:\$PATH\""
fi
