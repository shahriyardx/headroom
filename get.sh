#!/bin/sh
# Installs or updates Sift for this user on Linux. No password needed.
#   curl -fsSL https://raw.githubusercontent.com/shahriyardx/sift-cleaner/main/get.sh | sh
# Remove it again:
#   curl -fsSL https://raw.githubusercontent.com/shahriyardx/sift-cleaner/main/get.sh | sh -s -- --uninstall
set -eu

REPO=shahriyardx/sift-cleaner
APP="$HOME/.local/share/sift-app"
BIN="$HOME/.local/bin/sift"
DESKTOP="$HOME/.local/share/applications/sift.desktop"
ICON="$HOME/.local/share/icons/hicolor/256x256/apps/sift.png"

if [ "${1:-}" = "--uninstall" ]; then
  rm -rf "$APP" "$BIN" "$DESKTOP" "$ICON"
  echo "Sift is removed. Your settings stay in ~/.config/sift."
  exit 0
fi

fail() { echo "$1" >&2; exit 1; }
[ "$(uname -s)" = Linux ] || fail "This installer is for Linux. Get Sift for your system at https://github.com/$REPO/releases/latest"
[ "$(uname -m)" = x86_64 ] || fail "Sift is only built for 64-bit Intel/AMD Linux (x86_64) for now."
for tool in curl sha256sum; do
  command -v "$tool" >/dev/null || fail "Please install $tool first."
done

# The newest version: github.com/.../releases/latest redirects to .../tag/vX.Y.Z.
# (No API call, so there is no rate limit.)
tag=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/$REPO/releases/latest") || fail "Could not reach GitHub."
ver=${tag##*/v}
case "$ver" in *[!0-9.]*|"") fail "Could not find the latest Sift version." ;; esac
base="https://github.com/$REPO/releases/download/v$ver"
name="Sift_${ver}_amd64.AppImage"
url="$base/$name"
sums="$base/SHA256SUMS-linux.txt"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
echo "Downloading $name"
curl -fL --progress-bar "$url" -o "$tmp/$name"
curl -fsSL "$sums" -o "$tmp/sums"
(cd "$tmp" && grep " \./$name\$" sums | sha256sum -c --quiet -) || fail "The download does not match its checksum. Nothing was installed."

# Keep the AppImage itself: Sift's in-app updater replaces this file.
chmod +x "$tmp/$name"
mkdir -p "$APP" "$(dirname "$BIN")" "$(dirname "$DESKTOP")" "$(dirname "$ICON")"
rm -rf "$APP/usr" "$APP/AppRun" "$APP/squashfs-root" # layout of older installs
mv -f "$tmp/$name" "$APP/Sift.AppImage"
(cd "$tmp" && "$APP/Sift.AppImage" --appimage-extract Sift.png >/dev/null 2>&1 && cp "$tmp/squashfs-root/Sift.png" "$ICON") || true

# Without FUSE (missing on many distributions) the AppImage unpacks itself to run.
cat > "$BIN" <<'RUN'
#!/bin/sh
img="$HOME/.local/share/sift-app/Sift.AppImage"
for lib in /usr/lib/libfuse.so.2 /usr/lib64/libfuse.so.2 /usr/lib/x86_64-linux-gnu/libfuse.so.2 /lib/x86_64-linux-gnu/libfuse.so.2; do
  [ -e "$lib" ] && [ -e /dev/fuse ] && exec "$img" "$@"
done
exec "$img" --appimage-extract-and-run "$@"
RUN
chmod +x "$BIN"
cat > "$DESKTOP" <<DESKTOP
[Desktop Entry]
Name=Sift
Comment=Find and clean what fills your disk
Exec=$BIN
Icon=sift
Type=Application
Categories=System;Utility;
DESKTOP
command -v update-desktop-database >/dev/null && update-desktop-database -q "$(dirname "$DESKTOP")" || true

echo "Sift is installed. Open it from your app launcher, or run: sift"
case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) echo "(Add ~/.local/bin to your PATH to run 'sift' from a terminal.)" ;; esac
