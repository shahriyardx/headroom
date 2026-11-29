#!/usr/bin/env bash
# Builds the Linux release files of Headroom on this machine (no CI): an AppImage
# (most distributions), a .deb (Debian, Ubuntu) and a .rpm (Fedora), plus SHA-256 sums.
#
# The build runs in an Ubuntu 22.04 container, so the files need glibc 2.35
# and run on Ubuntu 22.04+, Debian 12+, Fedora 36+ and current Arch.
# Needs: Docker.
set -euo pipefail
cd "$(dirname "$0")"
ver=$(sed -n 's/.*"version": "\(.*\)".*/\1/p' src-tauri/tauri.conf.json | head -1)
image=headroom-build:jammy
# Update files are signed with Headroom's updater key (not code signing). Keep it
# private and backed up: without it, installed copies can never update again.
key="${HEADROOM_UPDATER_KEY:-$HOME/.config/headroom-release/updater.key}"
[ -f "$key" ] || key="updater.key" # or a copy in the project folder (git ignores it)
[ -f "$key" ] || { echo "Missing the updater key at $key (see CONTRIBUTING.md)"; exit 1; }
export TAURI_SIGNING_PRIVATE_KEY="$(cat "$key")" TAURI_SIGNING_PRIVATE_KEY_PASSWORD=""

docker build -q -t "$image" - <<'DOCKERFILE' >/dev/null
FROM ubuntu:22.04
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential curl wget file ca-certificates git pkg-config unzip xdg-utils \
      libwebkit2gtk-4.1-dev libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev \
    && rm -rf /var/lib/apt/lists/*
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.99.1
RUN curl -fsSL https://bun.sh/install | bash -s bun-v1.4.0
ENV PATH=/root/.cargo/bin:/root/.bun/bin:$PATH
DOCKERFILE

# Caches live in Docker volumes; the build folder is separate from the host's.
docker run --rm \
  -v "$PWD":/src -w /src \
  -v headroom-cargo:/root/.cargo/registry \
  -v headroom-target:/target -e CARGO_TARGET_DIR=/target \
  -e APPIMAGE_EXTRACT_AND_RUN=1 -e NO_STRIP=true \
  -e TAURI_SIGNING_PRIVATE_KEY -e TAURI_SIGNING_PRIVATE_KEY_PASSWORD \
  -e HOST_UID="$(id -u)" -e HOST_GID="$(id -g)" -e VER="$ver" \
  "$image" bash -euc '
    bun install --frozen-lockfile
    bun run tauri build --bundles appimage,deb,rpm
    out=dist/release
    mkdir -p "$out"
    cp /target/release/bundle/appimage/*_"$VER"_*.AppImage /target/release/bundle/appimage/*_"$VER"_*.AppImage.sig \
       /target/release/bundle/deb/*_"$VER"_*.deb /target/release/bundle/deb/*_"$VER"_*.deb.sig \
       /target/release/bundle/rpm/*-"$VER"-*.rpm /target/release/bundle/rpm/*-"$VER"-*.rpm.sig "$out/"
    (cd "$out" && sha256sum ./*_"$VER"_*.AppImage ./*_"$VER"_*.deb ./*-"$VER"-*.rpm > SHA256SUMS-linux.txt)
    chown -R "$HOST_UID:$HOST_GID" "$out" node_modules build .svelte-kit 2>/dev/null || true
  '
ls -lh dist/release | grep -E "$ver|SHA256SUMS-linux"
