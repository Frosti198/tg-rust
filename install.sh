#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"

echo "==> Building tg-gui (release, LTO fat, stripped)..."
cargo build --release

mkdir -p "$HOME/.local/bin" "$HOME/.local/share/applications"
cp -f target/release/tg-gui "$HOME/.local/bin/tg-gui"
chmod 0755 "$HOME/.local/bin/tg-gui"

sed "s|^Exec=tg-gui$|Exec=$HOME/.local/bin/tg-gui|" assets/tg-gui.desktop \
    > "$HOME/.local/share/applications/tg-gui.desktop"

echo "==> Installed:"
echo "  Binary:  $HOME/.local/bin/tg-gui ($(du -h "$HOME/.local/bin/tg-gui" | cut -f1))"
echo "  Desktop: $HOME/.local/share/applications/tg-gui.desktop"
echo ""
echo "Run 'tg-gui --demo' to preview without logging in, or 'tg-gui' to sign in."
