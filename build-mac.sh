#!/usr/bin/env bash
# Builds Headroom for macOS on a Mac (Apple only allows Mac builds on a Mac):
# one universal app (Apple Silicon + Intel) and a drag-to-Applications .dmg.
#
# Needs: Xcode Command Line Tools, Rust (rustup) and Bun.
# Usage:  ./build-mac.sh            build only
#         ./build-mac.sh --upload   build, then publish the Mac files with ./publish.sh (needs gh)
set -euo pipefail
cd "$(dirname "$0")"
ver=$(sed -n 's/.*"version": "\(.*\)".*/\1/p' src-tauri/tauri.conf.json | head -1)
# Update files are signed with Headroom's updater key (not code signing). Keep it
# private and backed up: without it, installed copies can never update again.
key="${HEADROOM_UPDATER_KEY:-$HOME/.config/headroom-release/updater.key}"
[ -f "$key" ] || key="updater.key" # or a copy in the project folder (git ignores it)
[ -f "$key" ] || { echo "Missing the updater key at $key (see CONTRIBUTING.md)"; exit 1; }
export TAURI_SIGNING_PRIVATE_KEY="$(cat "$key")" TAURI_SIGNING_PRIVATE_KEY_PASSWORD=""

xcode-select -p >/dev/null 2>&1 || { echo "Install the Xcode Command Line Tools first: xcode-select --install"; exit 1; }
command -v rustup >/dev/null || { echo "Install Rust first: https://rustup.rs"; exit 1; }
command -v bun >/dev/null || { echo "Install Bun first: https://bun.sh"; exit 1; }

rustup target add aarch64-apple-darwin x86_64-apple-darwin
bun install
bun run tauri build --target universal-apple-darwin --bundles app,dmg

dmg=$(ls src-tauri/target/universal-apple-darwin/release/bundle/dmg/*_"$ver"_*.dmg | head -1)
out=dist/release
mkdir -p "$out"
cp "$dmg" "$out/"
# The updater downloads the app as a .tar.gz (one universal file for both Mac kinds).
app=src-tauri/target/universal-apple-darwin/release/bundle/macos/Headroom.app.tar.gz
cp "$app" "$out/Headroom_${ver}_universal.app.tar.gz"
cp "$app.sig" "$out/Headroom_${ver}_universal.app.tar.gz.sig"
(cd "$out" && shasum -a 256 ./*_"$ver"_*.dmg > SHA256SUMS-macos.txt)
echo "Built: $out/$(basename "$dmg")"

if [ "${1:-}" = "--upload" ]; then
  ./publish.sh
fi
