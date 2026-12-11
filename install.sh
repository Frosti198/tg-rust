#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"

echo "==> Building tg-gui (release, LTO fat, stripped)..."
cargo build --release

BIN_DIR="$HOME/.local/bin"
APP_DIR="$HOME/.local/share/applications"
ICON_DIR="$HOME/.local/share/icons/hicolor/scalable/apps"

mkdir -p "$BIN_DIR" "$APP_DIR" "$ICON_DIR"

cp -f target/release/tg-gui "$BIN_DIR/tg-gui"
chmod 0755 "$BIN_DIR/tg-gui"

cp -f assets/tg-gui.svg "$ICON_DIR/tg-gui.svg"

sed "s|^Exec=tg-gui|Exec=$BIN_DIR/tg-gui|g" assets/tg-gui.desktop \
    > "$APP_DIR/tg-gui.desktop"

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$APP_DIR" 2>/dev/null || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
fi

echo "==> Installed:"
echo "  Binary:  $BIN_DIR/tg-gui ($(du -h "$BIN_DIR/tg-gui" | cut -f1))"
echo "  Icon:    $ICON_DIR/tg-gui.svg"
echo "  Desktop: $APP_DIR/tg-gui.desktop"
echo ""
echo "Run 'tg-gui --demo' to preview without logging in, or launch 'Telegram (Rust)' from your app launcher."
