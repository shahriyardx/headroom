#!/usr/bin/env bash
# Builds the Linux release files of Sift on this machine (no CI):
#   an AppImage (runs on most distributions) and a .deb, plus SHA-256 sums.
set -euo pipefail
cd "$(dirname "$0")"

bun install
# linuxdeploy's bundled strip cannot read newer ELF sections (Arch): skip stripping.
NO_STRIP=true bun run tauri build --bundles appimage,deb

out=dist/release
mkdir -p "$out"
cp src-tauri/target/release/bundle/appimage/*.AppImage "$out/"
cp src-tauri/target/release/bundle/deb/*.deb "$out/"
(cd "$out" && sha256sum ./*.AppImage ./*.deb > SHA256SUMS-linux.txt)
ls -lh "$out"
