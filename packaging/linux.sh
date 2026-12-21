#!/usr/bin/env bash
# Runs inside the build container.
set -euo pipefail
cargo build --release --locked --bin headroom
install -Dm755 /target/release/headroom /pkg/usr/bin/headroom
install -Dm644 packaging/icons/128x128@2x.png /pkg/usr/share/icons/hicolor/256x256/apps/headroom.png
install -Dm644 packaging/headroom.desktop /pkg/usr/share/applications/headroom.desktop
ldd /pkg/usr/bin/headroom
cd /tmp
deb="Headroom_${VER}_amd64.deb"
rpm="Headroom-$VER-1.x86_64.rpm"
image="Headroom_${VER}_amd64.AppImage"

cat > /tmp/headroom.spec <<SPEC
Name: headroom
Version: $VER
Release: 1
Summary: Find and clean what fills your disk
License: MIT
Requires: libxkbcommon-x11, vulkan-loader, fontconfig
%description
Headroom disk cleaner for developers
%install
cp -a /pkg/usr %{buildroot}/
%files
/usr/bin/headroom
/usr/share/applications/headroom.desktop
/usr/share/icons/hicolor/256x256/apps/headroom.png
SPEC
rpmbuild -bb --define '_build_id_links none' /tmp/headroom.spec
cp "/root/rpmbuild/RPMS/x86_64/headroom-$VER-1.x86_64.rpm" "$rpm"

mkdir /pkg/DEBIAN
cat > /pkg/DEBIAN/control <<DEB
Package: headroom
Version: $VER
Section: utils
Priority: optional
Architecture: amd64
Maintainer: shahriyardx <shahriyardx@users.noreply.github.com>
Depends: libc6 (>= 2.35), libgcc-s1, libfontconfig1, libxkbcommon-x11-0, libvulkan1, libwayland-client0, libxcb1, libstdc++6, libz1
Description: Headroom disk cleaner for developers
DEB
dpkg-deb --build /pkg "$deb"

mkdir /app
cp -a /pkg/usr /app/
cp /pkg/usr/share/icons/hicolor/256x256/apps/headroom.png /app/Headroom.png
sed 's/^Icon=.*/Icon=Headroom/' /pkg/usr/share/applications/headroom.desktop > /app/Headroom.desktop
ln -s Headroom.png /app/.DirIcon
ln -s usr/bin/headroom /app/AppRun
mksquashfs /app /tmp/app.squashfs -comp zstd -noappend -no-progress -all-root
cat /runtime /tmp/app.squashfs > "$image"
chmod +x "$image"
./"$image" --appimage-extract Headroom.png >/dev/null
cmp squashfs-root/Headroom.png /app/Headroom.png
rm squashfs-root/Headroom.png
rmdir squashfs-root
sha256sum "./$image" "./$deb" "./$rpm" > SHA256SUMS-linux.txt
for f in "$image" "$deb" "$rpm" SHA256SUMS-linux.txt; do
  cp "$f" /out/
  chown "$HOST_UID:$HOST_GID" "/out/$f"
done
