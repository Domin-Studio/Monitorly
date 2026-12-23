#!/usr/bin/env bash
# Builds every plugin in plugins/, packages it to target/packages/*.mplug and updates marketplace/index.json.
# Packages are signed when MONITORLY_PLUGIN_SIGNING_KEY holds a private key (see `pack keygen`).
# Usage: scripts/build-plugins.sh [plugin ...]
set -euo pipefail
cd "$(dirname "$0")/.."
root="$(pwd -W 2>/dev/null || pwd)" # Git Bash: rustc needs the Windows form of the path

base_url="${MONITORLY_PLUGIN_BASE_URL:-https://github.com/Domin-Studio/Monitorly/releases/download/plugins-v1}"
target="${CARGO_TARGET_DIR:-$root/target}"
out="$target/packages"

plugins=("$@")
if [ ${#plugins[@]} -eq 0 ]; then
  for manifest in plugins/*/manifest.json; do plugins+=("$(basename "$(dirname "$manifest")")"); done
  rm -rf "$out" # a full build must not index packages of plugins that no longer exist
fi

packages=()
for p in "${plugins[@]}"; do packages+=(-p "$p"); done
# Absolute build paths would end up in panic messages and make the output depend on the machine.
RUSTFLAGS="--remap-path-prefix=$root=/monitorly --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo" \
  CARGO_TARGET_DIR="$target/guests" \
  cargo build --locked --manifest-path plugins/Cargo.toml --release --target wasm32-unknown-unknown "${packages[@]}"

export CARGO_TARGET_DIR="$target"
cargo build -p monitorly-plugins --example pack
pack="$target/debug/examples/pack"
for p in "${plugins[@]}"; do
  "$pack" build --dir "plugins/$p" --wasm "$target/guests/wasm32-unknown-unknown/release/${p//-/_}.wasm" --out "$out"
done
"$pack" index --packages "$out" --out marketplace/index.json --base-url "$base_url"
