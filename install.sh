#!/usr/bin/env bash
# Builds Headroom and adds it to the app launcher for this user.
set -euo pipefail
cd "$(dirname "$0")"

bun install
bun run tauri build --no-bundle

install -Dm755 src-tauri/target/release/headroom "$HOME/.local/bin/headroom"
install -Dm644 src-tauri/icons/32x32.png "$HOME/.local/share/icons/hicolor/32x32/apps/headroom.png"
install -Dm644 src-tauri/icons/128x128.png "$HOME/.local/share/icons/hicolor/128x128/apps/headroom.png"
install -Dm644 src-tauri/icons/128x128@2x.png "$HOME/.local/share/icons/hicolor/256x256/apps/headroom.png"
install -Dm644 src-tauri/icons/icon.png "$HOME/.local/share/icons/hicolor/512x512/apps/headroom.png"
install -Dm644 design/icon.svg "$HOME/.local/share/icons/hicolor/scalable/apps/headroom.svg"
gtk-update-icon-cache -q -t "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
mkdir -p "$HOME/.local/share/applications"
cat > "$HOME/.local/share/applications/headroom.desktop" <<DESKTOP
[Desktop Entry]
Name=Headroom
Comment=Find and clean what fills your disk
Exec=$HOME/.local/bin/headroom
Icon=headroom
Type=Application
Categories=System;Utility;
DESKTOP

echo "Installed. Open Headroom from your app launcher."
