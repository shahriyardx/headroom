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

## Safety rules

Sift deletes files, so every change must keep these rules:

- Nothing is deleted without a confirmation dialog.
- Every path goes through `guard()` in `src-tauri/src/clean.rs` right before it is deleted.
- Symlinks are never followed.
- Programs are started with argument lists, never through a shell.
- Git data is read with libgit2, so a repository's hooks and filters never run.

Add a test for every new delete path.
