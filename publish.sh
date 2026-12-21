#!/usr/bin/env bash
# Uploads this version's files from dist/release to the GitHub release
# v<version> (made if missing) and adds them to the release's latest.json,
# which installed copies of Headroom read to find updates. Each machine runs it
# after its own build: Linux and Windows here, macOS on a Mac. Needs gh.
set -euo pipefail
cd "$(dirname "$0")"
ver=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -1)
: "${ver:?Missing package version}"
repo=shahriyardx/headroom
out=dist/release

files=()
for os in linux windows macos; do
  sums="SHA256SUMS-$os.txt"
  [ -f "$out/$sums" ] || continue
  grep -Fq "_${ver}_" "$out/$sums" || continue
  case "$os" in
    linux) packages=("Headroom_${ver}_amd64.AppImage" "Headroom_${ver}_amd64.deb" "Headroom-$ver-1.x86_64.rpm") ;;
    windows) packages=("Headroom_${ver}_x64-setup.exe") ;;
    macos) packages=("Headroom_${ver}_universal.app.tar.gz")
           files+=("Headroom_${ver}_universal.dmg") ;;
  esac
  for package in "${packages[@]}"; do
    [ -s "$out/$package" ] && [ -s "$out/$package.sig" ] || {
      echo "Missing package or signature for $package. Rebuild before publishing." >&2
      exit 1
    }
    files+=("$package")
  done
  files+=("$sums")
done
[ "${#files[@]}" -gt 0 ] || { echo "No signed files for $ver in $out. Build first."; exit 1; }

gh release view "v$ver" -R "$repo" >/dev/null 2>&1 || gh release create "v$ver" -R "$repo" --title "Headroom $ver" --notes "Headroom $ver"
(cd "$out" && gh release upload "v$ver" -R "$repo" --clobber "${files[@]}")

# latest.json: keep what other machines added, add or replace this machine's platforms.
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
gh release download "v$ver" -R "$repo" -p latest.json -D "$tmp" 2>/dev/null || true
python3 - "$ver" "$repo" "$out" "$tmp/latest.json" <<'PY'
import json, os, sys, datetime
ver, repo, out, path = sys.argv[1:5]
m = json.load(open(path)) if os.path.exists(path) else {}
m.setdefault("platforms", {})
m["version"] = ver
m.setdefault("notes", f"Headroom {ver}")
m["pub_date"] = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
url = lambda f: f"https://github.com/{repo}/releases/download/v{ver}/{f}"
targets = {
    # The updater looks for "<os>-<arch>-<package type>" first, then "<os>-<arch>".
    f"Headroom_{ver}_amd64.AppImage": ["linux-x86_64", "linux-x86_64-appimage"],
    f"Headroom_{ver}_amd64.deb": ["linux-x86_64-deb"],
    f"Headroom-{ver}-1.x86_64.rpm": ["linux-x86_64-rpm"],
    f"Headroom_{ver}_x64-setup.exe": ["windows-x86_64"],
    f"Headroom_{ver}_universal.app.tar.gz": ["darwin-aarch64", "darwin-x86_64"],
}
for f, platforms in targets.items():
    sig = os.path.join(out, f + ".sig")
    if os.path.exists(os.path.join(out, f)) and os.path.exists(sig):
        for p in platforms:
            m["platforms"][p] = {"signature": open(sig).read().strip(), "url": url(f)}
json.dump(m, open(path, "w"), indent=2)
print("latest.json platforms:", ", ".join(sorted(m["platforms"])))
PY
gh release upload "v$ver" -R "$repo" --clobber "$tmp/latest.json"
echo "Published $ver"
