# Contributing

## Setup

You need Rust, [Bun](https://bun.sh) and the [Tauri prerequisites](https://tauri.app/start/prerequisites/).

```bash
bun install
bun run tauri dev
```

## Tests

```bash
cd src-tauri && cargo test
bun run check
```

## Builds

All builds are made locally. There is no CI.

- Linux: `./build-linux.sh` makes an AppImage, a `.deb` and a `.rpm` in `dist/release`. It builds inside an Ubuntu 22.04 Docker container, so the files also run on older distributions. It needs Docker.
- macOS: `./build-mac.sh` makes a universal `.dmg` in `dist/release`. It must run on a Mac. Add `--upload` to attach the `.dmg` to the GitHub release of the current version.
- Windows: `./build-windows.sh` makes a setup `.exe` in `dist/release`. It runs on Linux and cross-compiles with [cargo-xwin](https://github.com/rust-cross/cargo-xwin). It needs the `x86_64-pc-windows-msvc` Rust target, `cargo-xwin`, clang, lld, llvm and `makensis`.

The version is set in `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` and `package.json`.

## Releases and updates

Installed copies of Headroom update themselves from the latest GitHub release. Each release needs:

- **The updater key** at `~/.config/headroom-release/updater.key` on every machine that builds a release (copy it to the Mac too). The build scripts sign the update files with it. Keep a backup somewhere safe and never commit it: if it is lost, installed copies can never update again. The matching public key is in `tauri.conf.json`.
- **`./publish.sh`** after each build. It uploads that machine's files to the release `v<version>` (made if missing) and adds them to `latest.json`. Run it on Linux after `./build-linux.sh` and `./build-windows.sh`, and on the Mac with `./build-mac.sh --upload`.

The `.deb` and `.rpm` packages update themselves too: Headroom downloads the new package and installs it after a password prompt. A build without a package (`install.sh`) shows a link to the new version instead.

## Safety rules

Headroom deletes files, so every change must keep these rules:

- Nothing is deleted without a confirmation dialog.
- Every path goes through `guard()` in `src-tauri/src/clean.rs` right before it is deleted.
- Symlinks are never followed.
- Programs are started with argument lists, never through a shell.
- Git data is read with libgit2, so a repository's hooks and filters never run.

Add a test for every new delete path.
