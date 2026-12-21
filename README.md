# Headroom

A native disk cleaner for developers, built with Rust and GPUI.

![Headroom](docs/screenshot.png)

Headroom finds what fills your disk: old `node_modules`, Python environments, build folders, Docker images, tool caches, logs and big files. It tells you why each item is safe to remove, and it deletes only what you confirm.

It also uninstalls apps together with the cache and settings they leave behind.

## Features

- Cleans build folders in projects you have not touched for two weeks
- Frees space from Docker, developer caches, app caches, logs, old packages and the Trash
- Finds large files in your home folder
- Uninstalls apps and their leftovers
- Never deletes anything without your confirmation

## Run the GPUI app from source

With Rust and the [platform build tools](CONTRIBUTING.md#development) installed, run `cargo run --locked` from the repository root. On Linux, `./install.sh` builds and installs the native app for the current user.

## Install a published release

Download Headroom from the [releases page](../../releases/latest).

### Windows

1. Download `Headroom_x.x.x_x64-setup.exe` and open it.
2. If Windows says "Windows protected your PC", click **More info**, then **Run anyway**.

### macOS

1. Download `Headroom_x.x.x_universal.dmg`, open it and drag Headroom to Applications.
2. Open Headroom. If macOS blocks it, go to **System Settings → Privacy & Security** and click **Open Anyway**.
3. If macOS says Headroom "is damaged", run this once in Terminal, then open Headroom again:
   ```bash
   xattr -cr /Applications/Headroom.app
   ```

### Linux

Run this in a terminal. It installs Headroom for your user and adds it to your app launcher; run it again to update:

```bash
curl -fsSL https://raw.githubusercontent.com/shahriyardx/headroom/main/get.sh | sh
```

Or install a package from the releases page:

- Debian and Ubuntu: `sudo apt install ./Headroom_*.deb`
- Fedora: `sudo dnf install ./Headroom-*.rpm`
- Any distribution: the `.AppImage` (`chmod +x`, then run it)

Works on Ubuntu 22.04, Debian 12, Fedora 36 and newer.

Headroom is not code-signed yet, so Windows and macOS warn the first time you open it.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

MIT
