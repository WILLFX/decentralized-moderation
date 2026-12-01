# Build

These commands are for contributors and operators building a website package.
To serve or upload an existing build without compiling, use the checked-in
[website folders](sites/README.md).
Participants can use the [published release](releases/TESTNET_MVP.md) without a
compiler or repository checkout.

## Tools

Use Linux or Ubuntu WSL with Git, Foundry/Anvil 1.7.1, Solidity 0.8.28, Python 3,
Node.js 24.18.0 (bundled zlib `1.3.1-e00f703`), and Rust installed through rustup. The website toolchain is
Rust 1.96.0 with wasm-bindgen 0.2.118. Dependencies are pinned in the repository's
lockfile and Git submodules.

Provision Solidity 0.8.28 locally before building: `contracts/foundry.toml` selects
that compiler and offline operation. The Rust bootstrap installs its specified
toolchain and bindings CLI. Node scripts use built-in modules; there is no npm
install step for this repository's packaging tools.

Release builds check the bindings CLI and compression-tool versions and remap
checkout, Cargo cache, Rust toolchain and build-output paths to fixed names in
compiled artifacts. Unset custom `RUSTFLAGS` and `CARGO_ENCODED_RUSTFLAGS` before
running the build. Use the committed lockfile and source revision when comparing
builds; remapping does not make different source revisions produce identical bytes.

## First build

From the repository root:

```sh
git submodule update --init --recursive
(cd websites && bash scripts/bootstrap.sh)
forge build --root contracts --use 0.8.28
bash websites/scripts/build.sh
```

Run bootstrap only when those tools are absent. These commands compile
the contracts and build the three websites.
They do not sign transactions, start a public deployment or upload collections.

For a focused website build:

```sh
bash websites/scripts/build.sh publisher
bash websites/scripts/build.sh moderator
bash websites/scripts/build.sh search
```

Omit the role to build all three. Each public output is a standalone folder at
`websites/apps/<role>/static/`, containing the page, generated JavaScript wrapper
and gzip Wasm file. Packaging inlines the CSS and bootstrap source. Git ignores
this intermediate output. After packaging succeeds, the build also updates the complete
Git-visible package at `docs/sites/<role>/`. After building Publisher, serve its output with:

```sh
python3 -m http.server 8080 --directory websites/apps/publisher/static
```

Open `http://localhost:8080/`. The generated file layout is described in the
[website guide](../websites/README.md).
`WASM_BINDGEN` can select an existing matching bindings CLI. `CARGO_HOME` and an
absolute `CARGO_TARGET_DIR` can reuse a local cache. Neither variable requires a
particular computer or drive.

## Native checkpoint tool

The native checkpoint processor is built separately:

```sh
bash websites/scripts/build-checkpoint.sh
```

It is installed under ignored `tools/local-session/.tools/` and never belongs in a
public website collection. [Checkpoint documentation](../websites/apps/checkpoint/README.md)
explains its file-processing role.

## Package and publish

The build creates a separate allowlisted collection for each website. Generated
JavaScript loads Wasm; test-only exports and configuration are excluded from these
public packages. Publishing is a separate operator action, described in the
[operator guide](OPERATORS.md#publish-website-collections-and-maintain-storage).
