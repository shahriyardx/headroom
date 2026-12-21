# Sourced by the build scripts from the repository root.
ver=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -1)
: "${ver:?Missing package version}"
out=dist/release
key="${HEADROOM_UPDATER_KEY:-$HOME/.config/headroom-release/updater.key}"
[ -f "$key" ] || key=updater.key
if [ "${1:-}" = --unsigned ]; then
  out=dist/unsigned
elif [ ! -f "$key" ]; then
  echo "Set HEADROOM_UPDATER_KEY or use --unsigned for a local test build." >&2
  exit 1
fi
mkdir -p "$out"

sign_updates() {
  if [ "$out" = dist/release ]; then
    cargo run --locked --example sign -- "$key" "$@"
  fi
}
