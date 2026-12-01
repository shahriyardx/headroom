#!/usr/bin/env bash
# Builds the Windows setup .exe of Headroom on Linux (no CI, no Windows machine):
# cross-compiles with cargo-xwin and packs it with NSIS.
#
# Needs: rustup with the x86_64-pc-windows-msvc target, cargo-xwin, clang/lld/llvm,
#        and makensis (Arch: nsis from the AUR). cargo-xwin downloads the
#        Microsoft C runtime and Windows SDK headers on first use.
set -euo pipefail
cd "$(dirname "$0")"
ver=$(sed -n 's/.*"version": "\(.*\)".*/\1/p' src-tauri/tauri.conf.json | head -1)
# Update files are signed with Headroom's updater key (not code signing). Keep it
# private and backed up: without it, installed copies can never update again.
key="${HEADROOM_UPDATER_KEY:-$HOME/.config/headroom-release/updater.key}"
[ -f "$key" ] || key="updater.key" # or a copy in the project folder (git ignores it)
[ -f "$key" ] || { echo "Missing the updater key at $key (see CONTRIBUTING.md)"; exit 1; }
export TAURI_SIGNING_PRIVATE_KEY="$(cat "$key")" TAURI_SIGNING_PRIVATE_KEY_PASSWORD=""

for tool in cargo-xwin makensis lld-link llvm-rc clang; do
  command -v "$tool" >/dev/null || { echo "Missing $tool (see the comment at the top of this script)"; exit 1; }
done
rustup target list --installed 2>/dev/null | grep -q x86_64-pc-windows-msvc \
  || { echo "Run: rustup target add x86_64-pc-windows-msvc"; exit 1; }

# Tauri's installer needs 32-bit NSIS parts, but Linux makensis builds are
# often 64-bit only. Fill Tauri's NSIS folder with the official Windows data of
# the same NSIS version, including the long-string stubs when this makensis
# was built with NSIS_MAX_STRLEN=8192 (stub and compiler must agree, or the
# installer silently skips its sections).
nsis="${XDG_CACHE_HOME:-$HOME/.cache}/tauri/NSIS"
info=$(makensis -HDRINFO 2>/dev/null)
nver=$(makensis -VERSION | sed 's/^v//')
strlen=$(grep -o 'NSIS_MAX_STRLEN=[0-9]*' <<<"$info" | cut -d= -f2)
stamp="$nsis/.headroom-$nver-$strlen"
# These files end up inside every installer: only known downloads are used.
# SHA-256 of the official zips (their MD5 matches SourceForge's published one).
declare -A NSIS_SHA256=(
  [nsis-3.13.zip]=ba63dffc4410ee89193e1cb5a41989991bd77c61068da17e3156d136b7b0b3d8
  [nsis-3.13-strlen_8192.zip]=8096bc89cb01b9e726cc09fefef86e977ce934005200468b649e39a1ce6c969f
)
fetch() { # fetch <zip name> <dest>
  local want=${NSIS_SHA256[$1]:-}
  [ -n "$want" ] || { echo "No pinned checksum for $1: add one to NSIS_SHA256 after checking it"; exit 1; }
  curl -sSfL -A "Wget/1.21" "https://downloads.sourceforge.net/project/nsis/NSIS%203/$nver/$1" -o "$2"
  echo "$want  $2" | sha256sum -c --quiet - || { echo "Checksum mismatch for $1"; exit 1; }
}
if [ ! -f "$stamp" ]; then
  tmp=$(mktemp -d)
  fetch "nsis-$nver.zip" "$tmp/nsis.zip"
  bsdtar -xf "$tmp/nsis.zip" -C "$tmp"
  if [ "$strlen" = "8192" ]; then
    fetch "nsis-$nver-strlen_8192.zip" "$tmp/big.zip"
    bsdtar -xf "$tmp/big.zip" -C "$tmp/nsis-$nver"
  fi
  mkdir -p "$nsis"
  find "$nsis" -mindepth 1 -maxdepth 1 ! -name Plugins -exec rm -rf {} +
  cp -r "$tmp/nsis-$nver/." "$nsis/"
  rm -rf "$tmp"
  # makensis checks for its default (64-bit) stub at start; the config then picks x86.
  (cd "$nsis/Stubs" && for f in *-x86-unicode; do ln -sf "$f" "${f%-x86-unicode}-amd64-unicode"; done)
  echo 'Target x86-unicode' > "$nsis/nsisconf.nsh"
  touch "$stamp"
fi
# Tauri does not pass NSISDIR on to makensis: wrap makensis so it uses that folder.
shim=$(mktemp -d)
trap 'rm -rf "$shim"' EXIT
printf '#!/bin/sh\nNSISDIR="%s" NSISCONFDIR="%s" exec "%s" "$@"\n' "$nsis" "$nsis" "$(command -v makensis)" > "$shim/makensis"
chmod +x "$shim/makensis"
export PATH="$shim:$PATH"

bun install
bun run tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis

out=dist/release
mkdir -p "$out"
cp src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis/Headroom_"$ver"_*-setup.exe* "$out/"
(cd "$out" && sha256sum ./Headroom_"$ver"_*-setup.exe > SHA256SUMS-windows.txt)
ls -lh "$out"/Headroom_"$ver"_*-setup.exe
