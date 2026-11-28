#!/usr/bin/env bash
# Builds Sift for macOS on a Mac (Apple only allows Mac builds on a Mac):
# one universal app (Apple Silicon + Intel) and a drag-to-Applications .dmg.
#
# Needs: Xcode Command Line Tools, Rust (rustup) and Bun.
# Usage:  ./build-mac.sh            build only
#         ./build-mac.sh --upload   build, then attach the .dmg to the GitHub release of this version (needs gh)
set -euo pipefail
cd "$(dirname "$0")"
ver=$(sed -n 's/.*"version": "\(.*\)".*/\1/p' src-tauri/tauri.conf.json | head -1)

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
(cd "$out" && shasum -a 256 ./*_"$ver"_*.dmg > SHA256SUMS-macos.txt)
echo "Built: $out/$(basename "$dmg")"

if [ "${1:-}" = "--upload" ]; then
  gh release upload "v$ver" "$out/$(basename "$dmg")" "$out/SHA256SUMS-macos.txt" --clobber
  echo "Uploaded to release v$ver"
fi
