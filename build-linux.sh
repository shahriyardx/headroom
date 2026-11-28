#!/usr/bin/env bash
# Builds the Linux release files of Sift on this machine (no CI):
#   an AppImage (runs on most distributions) and a .deb, plus SHA-256 sums.
set -euo pipefail
cd "$(dirname "$0")"
ver=$(sed -n 's/.*"version": "\(.*\)".*/\1/p' src-tauri/tauri.conf.json | head -1)

bun install
# linuxdeploy's bundled strip cannot read newer ELF sections (Arch): skip stripping.
NO_STRIP=true bun run tauri build --bundles appimage,deb

out=dist/release
mkdir -p "$out"
# Only this version: older builds stay in the bundle folders.
cp src-tauri/target/release/bundle/appimage/*_"$ver"_*.AppImage "$out/"
cp src-tauri/target/release/bundle/deb/*_"$ver"_*.deb "$out/"
(cd "$out" && sha256sum ./*_"$ver"_*.AppImage ./*_"$ver"_*.deb > SHA256SUMS-linux.txt)
ls -lh "$out"
