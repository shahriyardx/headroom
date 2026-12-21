#!/usr/bin/env bash
# Run from Git Bash on Windows with MSVC, the Windows SDK and NSIS, or
# cross-compile on Linux using the matching Windows GPUI shader objects.
set -euo pipefail
cd "$(dirname "$0")"
source packaging/common.sh
target=x86_64-pc-windows-msvc
case "$(uname -s)" in
  MINGW*|MSYS*)
    cargo build --locked --release --target "$target"
    ;;
  *)
    : "${GPUI_SHADERS_DIR:?Set GPUI_SHADERS_DIR to the Windows gpui_renderer_d3d11 output directory. See CONTRIBUTING.md.}"
    export GPUI_SHADERS_DIR="$(cd "$GPUI_SHADERS_DIR" && pwd)"
    cargo xwin build --locked --release --target "$target"
    ;;
esac
exe="Headroom_${ver}_x64-setup.exe"
makensis -DVERSION="$ver" -DOUT="$out/$exe" -DBINARY="target/$target/release/headroom.exe" packaging/windows.nsi
sign_updates "$out/$exe"
(cd "$out" && sha256sum "./$exe" > SHA256SUMS-windows.txt)
