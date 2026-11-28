# Sift

A small, fast disk cleaner for developers.

Sift finds what fills your disk: old `node_modules`, Python environments, build folders, Docker images, tool caches, logs and big files. It tells you why each item is safe to remove, and it deletes only what you confirm.

It also uninstalls apps together with the cache and settings they leave behind.

## Features

- Cleans build folders in projects you have not touched for two weeks
- Frees space from Docker, developer caches, app caches, logs, old packages and the Trash
- Finds large files in your home folder
- Uninstalls apps and their leftovers
- Never deletes anything without your confirmation

## Install

Download the latest version from the [releases page](../../releases/latest).

On Linux, use the AppImage on most distributions, or the `.deb` on Debian and Ubuntu.

On macOS, build it on a Mac with `./build-mac.sh`. Then open the `.dmg` and drag Sift to Applications.

## Build from source

You need Rust, [Bun](https://bun.sh) and the [Tauri prerequisites](https://tauri.app/start/prerequisites/).

```bash
bun install
bun run tauri dev
```

## License

MIT
