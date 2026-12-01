#!/usr/bin/env bash
set -euo pipefail
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
cd -- "$root"
wasm_bindgen="${WASM_BINDGEN:-$root/.tools/wasm-bindgen/bin/wasm-bindgen}"
[[ $# -le 1 ]] || { echo 'Use build.sh [all|moderator|publisher|search].' >&2; exit 1; }
case "${1:-all}" in
  all) roles=(moderator publisher search) ;;
  moderator|publisher|search) roles=("$1") ;;
  *) echo 'Unknown website role.' >&2; exit 1 ;;
esac
[[ -f Cargo.lock && -x "$wasm_bindgen" ]] || { echo 'Run bash scripts/bootstrap.sh first.' >&2; exit 1; }
[[ "$("$wasm_bindgen" --version)" == 'wasm-bindgen 0.2.118' ]] || { echo 'Use wasm-bindgen 0.2.118.' >&2; exit 1; }
node -e 'if (process.versions.node !== "24.18.0" || process.versions.zlib !== "1.3.1-e00f703") throw new Error("Website packaging requires Node 24.18.0 with zlib 1.3.1-e00f703");'
[[ -z "${RUSTFLAGS:-}" && -z "${CARGO_ENCODED_RUSTFLAGS:-}" ]] || { echo 'Unset custom Rust flags for a release build.' >&2; exit 1; }
build_target_dir="${CARGO_TARGET_DIR:-$root/target}"
build_target_dir=$(realpath -m -- "$build_target_dir")
export CARGO_TARGET_DIR="$build_target_dir"
cargo_cache=$(realpath -m -- "${CARGO_HOME:-$HOME/.cargo}")
rust_tools=$(realpath -m -- "${RUSTUP_HOME:-$HOME/.rustup}")
repo_root=$(dirname -- "$root")
printf -v CARGO_ENCODED_RUSTFLAGS '%s\x1f%s\x1f%s\x1f%s' \
  "--remap-path-prefix=$repo_root=/source" "--remap-path-prefix=$cargo_cache=/cargo" \
  "--remap-path-prefix=$rust_tools=/rustup" "--remap-path-prefix=$build_target_dir=/target"
export CARGO_ENCODED_RUSTFLAGS
cargo +1.96.0 fmt --all -- --check
for role in "${roles[@]}"; do
  cargo +1.96.0 build --locked --release --target wasm32-unknown-unknown -p "swarm-$role"
  bindings="$build_target_dir/web-bindings"
  [[ "$role" == moderator ]] || bindings="$bindings/$role"
  mkdir -p "$bindings"
  "$wasm_bindgen" --target web --no-typescript --out-dir "$bindings" --out-name "swarm_$role" "$build_target_dir/wasm32-unknown-unknown/release/swarm_$role.wasm"
  node scripts/package.mjs "$role"
done
node --input-type=module -e 'import { snapshot } from "./scripts/package.mjs"; for (const role of process.argv.slice(1)) await snapshot(role);' "${roles[@]}"
echo "Rust websites built: ${roles[*]}. Publishing is a separate local step."
