# Contributing

Headroom is a Rust application. GPUI renders the desktop window, and the scanner and cleanup engine live in the same Cargo package.

## Development

Install stable Rust with rustup. The Linux package build uses Rust 1.100.1. For native development, install the platform build tools.

- Linux needs a C/C++ toolchain, CMake, pkg-config, the XCB, xkbcommon-x11, Wayland and fontconfig development files, and graphics drivers. See [the build image](packaging/Dockerfile) for the Ubuntu packages.
- macOS needs Xcode Command Line Tools. GPUI compiles Metal shaders at runtime.
- Windows needs the MSVC toolchain and Windows SDK with `fxc.exe`.

Run these commands at the repository root.

```bash
cargo run --locked
cargo test --locked --all-targets
cargo clippy --locked --all-targets
```

The app scans your home directory on launch. The read-only `cargo run --locked --example scan` command prints local paths and installed apps. Keep its output private.

## Packaging

The version comes from `Cargo.toml`. Build with `--unsigned` for a local test package in `dist/unsigned`. The release scripts write signed updater artifacts to `dist/release` when run without this flag.

- Run `./build-linux.sh` on x86-64 Linux with Docker and Rust. It builds the AppImage, Debian and RPM packages inside Ubuntu 22.04. The image verifies its AppImage runtime download against a pinned digest. If the upstream continuous release changes, review the new runtime and update the digest.
- Run `./build-mac.sh` on a Mac for a universal disk image and an app archive. The bundle targets macOS 12 or later. Set `HEADROOM_SIGN_CERT` to a local signing certificate or use the existing default in `~/.config/headroom-release/signing.p12`. Builds without that certificate use ad hoc signing.
- Run `./build-windows.sh` in Git Bash on Windows with NSIS on PATH. Linux cross-builds need cargo-xwin, the x86_64-pc-windows-msvc Rust target, clang, LLVM, lld and makensis. Set `GPUI_SHADERS_DIR` to a copy of the matching Windows build's `target/x86_64-pc-windows-msvc/release/build/gpui_renderer_d3d11-*/out` directory containing the compiled .cso files. GPUI requires the shaders for a release build.

For a local Linux install, `./install.sh` builds the executable and adds it to the current user's launcher.

## Releases and updates

Bump the package version before publishing a new release. Use the existing base64-encoded Minisign updater key at `~/.config/headroom-release/updater.key` or set `HEADROOM_UPDATER_KEY` to its path. The signer expects the existing empty password. Protect the private key and keep a backup. The matching public key is in [packaging/updater.pub](packaging/updater.pub).

Run `./publish.sh` with GitHub CLI and Python 3 on each machine after its signed builds. It uploads the artifacts and merges the platform entries in `latest.json`. On macOS, `./build-mac.sh --upload` combines these steps.

Release builds check for updates shortly after launch and every six hours. The user starts installation. Headroom verifies the signature and signed filename before installing. Local Linux builds without a package open the release page. Debug builds skip the network check.

## Safety rules

- Nothing is deleted without a confirmation dialog.
- Check paths with `guard()` in [src/clean.rs](src/clean.rs) immediately before deletion.
- Never follow symlinks during cleanup.
- Start programs with argument lists. Keep user input out of shell commands.
- Read Git data with libgit2 so repository hooks and filters never run.
- Add a test for every new delete path.
