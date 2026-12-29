#!/usr/bin/env bash
# Rebuild the data runtime from the pinned upstream revision plus our admission fix.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
# Refresh only the shared postage source from the reviewed Model A checkout.
# A normal standalone build uses the vendored file and needs no other checkout.
if [[ ${1:-} == --postage-only ]]; then
  src=${2:?Expected a Weeb-3 checkout}/src/postage.rs
  cp "$src" "$repo/src/publisher/postage.rs"
  exit 0
fi
upstream=${1:?Usage: build.sh /path/to/weeb-3-checkout (requires WASM_BINDGEN pointing to version 0.2.108)}
revision=728ff33e79ea85b7354791b81c2c13b10a0201da
bindgen=${WASM_BINDGEN:?Set WASM_BINDGEN to the 0.2.108 executable}
[[ $("$bindgen" --version) == 'wasm-bindgen 0.2.108' ]] || { echo 'wasm-bindgen 0.2.108 required' >&2; exit 1; }
scratch=$(mktemp -d)
git -C "$upstream" archive "$revision" Cargo.toml build.rs LICENSE src static | tar -xf - -C "$scratch"
cp "$here/Cargo.lock" "$scratch/Cargo.lock"
cd "$scratch"
git apply "$here/runtime.patch"
export RUSTFLAGS='--cfg getrandom_backend="wasm_js"'
export CARGO_PROFILE_RELEASE_LTO=thin
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-3}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-"$repo/target/weeb3"}
cargo +1.96.0 build --locked --offline --release --target wasm32-unknown-unknown --lib
"$bindgen" "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/weeb_3.wasm" --target web --no-typescript --out-dir "$scratch/bindings" --out-name weeb_3
node "$here/install.mjs" "$scratch/bindings"
printf 'Updated the vendored runtime. Build source retained at %s\n' "$scratch"
