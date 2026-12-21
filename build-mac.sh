#!/usr/bin/env bash
# Build the universal GPUI app and drag-to-Applications image on macOS.
set -euo pipefail
cd "$(dirname "$0")"
source packaging/common.sh
xcode-select -p >/dev/null
export MACOSX_DEPLOYMENT_TARGET=12.0
rustup target add aarch64-apple-darwin x86_64-apple-darwin
for arch in aarch64 x86_64; do
  cargo build --locked --release --target "$arch-apple-darwin"
done
bundle=target/universal-apple-darwin/release
app="$bundle/Headroom.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create target/{aarch64,x86_64}-apple-darwin/release/headroom -output "$app/Contents/MacOS/headroom"
cp packaging/icons/icon.icns "$app/Contents/Resources/"
sed "s/@VERSION@/$ver/g" packaging/Info.plist > "$app/Contents/Info.plist"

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
  codesign --force --deep -s - "$app"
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
tar -czf "$tgz" -C "$bundle" Headroom.app
sign_updates "$tgz"
(cd "$out" && shasum -a 256 ./*_"$ver"_*.dmg > SHA256SUMS-macos.txt)
echo "Built: $out/$(basename "$dmg")"

if [ "${1:-}" = "--upload" ]; then
  ./publish.sh
fi
