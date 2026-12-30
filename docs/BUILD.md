# Build the apps

Use a clean checkout with the committed lockfile and original line endings. The [public viewer](https://github.com/weeb-3-model-A/weeb-3) loads isolated bundles. Standalone builds have a different entry point and packaging.

## Tools

Use Linux or Ubuntu WSL with Git, rustup, Rust 1.96.0, the `wasm32-unknown-unknown` target, wasm-bindgen CLI 0.2.118 and Node 24.18.0 (zlib `1.3.1-e00f703`). Run `bash tools/bootstrap.sh` if the Rust tools are missing. No npm install is needed.

## Build for Weeb-3

From the repository root, choose `moderator`, `publisher` or `search`. Build one role at a time. Use a fresh directory so stale files cannot enter the release.

```bash
set -eu
role=moderator
out="$(mktemp -d)"
unset RUSTFLAGS
export CARGO_TARGET_DIR="$out/target"
export CARGO_ENCODED_RUSTFLAGS="$(printf '%s\037%s' \
  "--remap-path-prefix=$HOME=/build" "--remap-path-prefix=$PWD=/work")"
cargo +1.96.0 build --locked --release -p swarm-browser \
  --target wasm32-unknown-unknown --no-default-features \
  --features "isolated-$role,model-a-release"
"${WASM_BINDGEN:-.tools/wasm-bindgen/bin/wasm-bindgen}" \
  "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/swarm_browser.wasm" \
  --target web --no-typescript --out-name "swarm_$role" --out-dir "$out/pkg"
node tools/package-isolated-moderator.mjs "$out/pkg" "$out/site" "$role" release
echo "$out/site"
```

The packager handles all three roles. It writes a collection tar, asset hashes and build record. Compare hashes before [publishing](OPERATORS.md#publish-website-collections-and-maintain-storage). Toolchain, source bytes and build paths can affect reproduction. A successful build alone does not verify a hosted app.

## Standalone development

Run `unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS` before `bash build.sh publisher`. Substitute another role or omit it for all three. This writes runnable files to `static/<role>/` **and updates tracked snapshots** in `docs/sites/<role>/`. Keep those changes separate from an isolated release.

```sh
python3 -m http.server 8080 --bind 127.0.0.1 --directory static/publisher
```

Open [localhost](http://localhost:8080/). See [snapshot contents](sites/README.md) for serving requirements.

## Contracts and local tools

Use Foundry 1.7.1 with Solidity 0.8.28 installed locally. The project builds offline.

```sh
git submodule update --init --recursive
forge build --root contracts --use 0.8.28
```

Build the [native checkpoint processor](../tools/checkpoint/) separately with `bash tools/checkpoint/build.sh`. Keep native tools outside website bundles.

## Owned local-environment upload tool

`node tools/local-bee/publish-sites.mjs publisher` uploads one standalone site to a running local Bee-factory session. It checks ownership, session records, postage and collection bytes. `LOCAL_BEE_SESSION_ROOT` defaults to `tools/local-session`. This command does not configure a public Bee.
