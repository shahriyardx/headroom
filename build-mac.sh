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
bun run tauri build --target universal-apple-darwin --bundles app

bundle=src-tauri/target/universal-apple-darwin/release/bundle
app="$bundle/macos/Headroom.app"
out=dist/release
mkdir -p "$out"

# Free app signing: a self-signed certificate keeps the app's identity the same from
# build to build, so macOS remembers Full Disk Access across updates. (An ad-hoc
# signature changes every build and macOS forgets the permission each time.)
# The app is signed here, then the .dmg and the update file are made from it.
cert="${HEADROOM_SIGN_CERT:-$HOME/.config/headroom-release/signing.p12}"
if [ -f "$cert" ]; then
  kc="$(mktemp -d)/sign.keychain-db"
  trap 'security delete-keychain "$kc" >/dev/null 2>&1 || true' EXIT
  security create-keychain -p pw "$kc"
  security unlock-keychain -p pw "$kc"
  security import "$cert" -k "$kc" -P headroom -T /usr/bin/codesign >/dev/null
  security set-key-partition-list -S apple-tool:,apple: -s -k pw "$kc" >/dev/null
  codesign --force --deep --keychain "$kc" -s "Headroom Self-Signed" "$app"
else
  echo "No signing certificate at $cert: the app stays ad-hoc signed and macOS will ask for permissions again after each update."
fi

# Drag-to-Applications disk image.
stage="$(mktemp -d)"
cp -R "$app" "$stage/"
ln -s /Applications "$stage/Applications"
dmg="$out/Headroom_${ver}_universal.dmg"
rm -f "$dmg"
hdiutil create -quiet -volname Headroom -srcfolder "$stage" -format UDZO "$dmg"
rm -rf "$stage"

# The updater downloads the app as a signed .tar.gz (one universal file for both Mac kinds).
tgz="$out/Headroom_${ver}_universal.app.tar.gz"
tar -czf "$tgz" -C "$bundle/macos" Headroom.app
bun run tauri signer sign "$tgz" >/dev/null
(cd "$out" && shasum -a 256 ./*_"$ver"_*.dmg > SHA256SUMS-macos.txt)
echo "Built: $out/$(basename "$dmg")"

if [ "${1:-}" = "--upload" ]; then
  ./publish.sh
fi
