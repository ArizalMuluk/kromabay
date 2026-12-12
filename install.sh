#!/usr/bin/env bash
set -euo pipefail

# ==============================================================================
# Kromabay Linux Installer
# Installs the `kromabay` binary, application icons, and Desktop Menu entry.
#
# Install latest release from GitHub:
#   curl -fsSL https://raw.githubusercontent.com/ArizalMuluk/kromabay/main/install.sh | bash
#
# Or build and install from a local clone (requires Rust/Cargo):
#   ./install.sh --from-source
# ==============================================================================

REPO="${KROMABAY_REPO:-ArizalMuluk/kromabay}"
VERSION="${KROMABAY_VERSION:-latest}"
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
    local bin_path="$BIN_DIR/kromabay"

    cp "$src_root/assets/icons/kromabay_128.png" "$ICON_BASE/128x128/apps/kromabay.png"
    cp "$src_root/assets/icons/kromabay_256.png" "$ICON_BASE/256x256/apps/kromabay.png"
    cp "$src_root/assets/icons/kromabay.png" "$ICON_BASE/512x512/apps/kromabay.png"

    # Use absolute binary path so desktop launchers work regardless of shell PATH
    sed "s|^Exec=kromabay|Exec=\"$bin_path\"|" \
        "$src_root/packaging/linux/kromabay.desktop" \
        > "$APP_DIR/kromabay.desktop"
    chmod 644 "$APP_DIR/kromabay.desktop"

    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -f -t "$ICON_BASE" >/dev/null 2>&1 || true
    fi
}

if [[ "$FROM_SOURCE" -eq 1 ]]; then
    if [[ ! -f "Cargo.toml" ]]; then
        echo "Error: --from-source must be run from the root of the Kromabay repository." >&2
        exit 1
    fi
    echo "==> Building Kromabay (release) from source..."
    cargo build --release
    install -m 755 "target/release/kromabay" "$BIN_DIR/kromabay"
    install_desktop_and_icons "."
else
    ARCH="$(uname -m)"
    case "$ARCH" in
        x86_64|amd64) ASSET="kromabay-linux-x86_64.tar.gz" ;;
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

    echo "==> Downloading Kromabay from $URL ..."
    curl -fsSL "$URL" -o "$TMP_DIR/$ASSET"
    tar -xzf "$TMP_DIR/$ASSET" -C "$TMP_DIR"

    install -m 755 "$TMP_DIR/kromabay" "$BIN_DIR/kromabay"
    install_desktop_and_icons "$TMP_DIR"
fi

echo ""
echo "Kromabay installed successfully."
echo "  Binary  : $BIN_DIR/kromabay"
echo "  Launcher: $APP_DIR/kromabay.desktop"
echo ""
echo "Launch Kromabay from your Application Menu or run 'kromabay' in a terminal."

if [[ ":$PATH:" != *":$BIN_DIR:"* ]]; then
    echo ""
    echo "Note: Add this line to ~/.bashrc or ~/.zshrc to run 'kromabay' from any terminal:"
    echo "  export PATH=\"\$HOME/.local/bin:\$PATH\""
fi
