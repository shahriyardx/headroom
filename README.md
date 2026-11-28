# Sift

A small, fast disk cleaner for developers. Sift scans your machine, finds what is filling the disk, tells you **why** each item is safe to remove, and only deletes what you confirm.

Linux today (built and tested on Arch). macOS code is included and builds on a Mac. Windows is planned.

## What it finds

| Area | What | Default |
|---|---|---|
| Projects | `node_modules`, `.venv`, `venv`, `.next`, `.turbo`, `target` in your projects | Ticked when the project has no commits for 14+ days, no unsaved git changes and nothing running in it. `.turbo` caches are always safe. |
| Docker | Build cache, unused images | Ticked |
| Docker volumes | Volumes no container uses | Never ticked (may hold databases) |
| Developer caches | go, uv, mise, pnpm, npm, bun, pip, cargo, yarn, gradle; on macOS also Xcode DerivedData, CocoaPods, simulator caches | Ticked |
| App caches | `~/.cache` (Linux) or `~/Library/Caches` (macOS) | Shown, not ticked |
| Logs | systemd journal over 200 MB (Linux), `~/Library/Logs` (macOS) | Ticked |
| Trash | Your Trash | Ticked |
| Packages | Old pacman package versions (keeps 2) or Homebrew downloads | Ticked |
| Large files | Files over 1 GB in your home folder | Never ticked; moved to the Trash |

## Uninstaller

Removes apps from your launcher together with what they leave behind (cache, settings and data).

- Linux: pacman and AUR packages, Flatpak, Snap, AppImages, Omarchy web apps, Steam games, apps installed by hand.
- macOS: `.app` bundles in `/Applications` and `~/Applications`, with their files in `~/Library` (found by bundle id). Apps go to the Trash.
- Apps that other packages need, and macOS system apps, are locked.
- A running app cannot be removed until you close it.
- If removing the app fails (for example, you cancel the password prompt), its leftovers are kept.

## Safety

- Nothing is deleted without a confirmation dialog.
- Every path is checked right before deletion: inside your home folder, not a link, still there.
- Symlinks are never followed; other disks mounted inside your home folder are not scanned.
- Git information is read with libgit2, so a repository's hooks, filters or other configured programs never run during a scan.
- Programs are always started with argument lists, never through a shell. Admin work runs in one `pkexec` call with fixed commands; package names are checked and passed as separate arguments.

## Install

### Linux

Download from the [latest release](../../releases/latest):

- **AppImage** (most distributions):
  ```bash
  chmod +x Sift_0.0.2_amd64.AppImage
  ./Sift_0.0.2_amd64.AppImage
  ```
- **Debian / Ubuntu**: `sudo apt install ./Sift_0.0.2_amd64.deb`

Needs glibc 2.39 or newer (Ubuntu 24.04+, Debian 13+, Fedora 40+, Arch, and other current distributions). On older systems, build from source.

Package cleanup and the package part of the uninstaller use pacman (Arch-based systems). On other distributions those parts are hidden; everything else works.

### macOS

Build it on a Mac (Apple only allows building Mac apps on macOS):

```bash
./build-mac.sh
```

This makes one universal app (Apple Silicon and Intel) and a `.dmg`: open it and drag **Sift** onto **Applications**. The app is not signed with an Apple Developer ID yet, so the first time, right-click Sift in Applications and choose **Open**. To clean the Trash, give Sift Full Disk Access in System Settings → Privacy & Security.

## Build from source

Needs Rust, [Bun](https://bun.sh) and the [Tauri prerequisites](https://tauri.app/start/prerequisites/).

```bash
bun install
bun run tauri dev        # run in development
./build-linux.sh         # AppImage + .deb in dist/release
./build-mac.sh           # on a Mac: .app + .dmg in dist/release
```

Tests: `cd src-tauri && cargo test` (Rust) and `bun run check` (frontend types).

Keyboard: `1`–`9` jump between pages, `↑`/`↓` move through the sidebar.

## License

MIT — see [LICENSE](LICENSE).
