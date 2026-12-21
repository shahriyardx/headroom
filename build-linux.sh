#!/usr/bin/env bash
# Build against Ubuntu 22.04, then sign on the host so the key stays outside Docker.
set -euo pipefail
cd "$(dirname "$0")"
source packaging/common.sh
image=headroom-gpui:jammy
docker build -q -t "$image" - < packaging/Dockerfile
docker run --rm \
  -v "$PWD:/src:ro" -w /src -v "$PWD/$out:/out" \
  -v headroom-gpui-cargo:/root/.cargo/registry \
  -v headroom-gpui-target:/target -e CARGO_TARGET_DIR=/target \
  -e HOST_UID="$(id -u)" -e HOST_GID="$(id -g)" -e VER="$ver" \
  "$image" bash packaging/linux.sh
sign_updates "$out/Headroom_${ver}_amd64.AppImage" "$out/Headroom_${ver}_amd64.deb" "$out/Headroom-$ver-1.x86_64.rpm"
