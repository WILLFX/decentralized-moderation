# Build

These commands are for contributors and operators building a website package.
To serve or upload an existing build without compiling, use the checked-in
[website folders](sites/README.md).
Participants can use the [published release](releases/TESTNET_MVP.md) without a
compiler or repository checkout.

## Tools

To build websites, use Linux or Ubuntu WSL with Git,
Node.js 24.18.0 (bundled zlib `1.3.1-e00f703`), and Rust installed through rustup. The website toolchain is
Rust 1.96.0 with wasm-bindgen 0.2.118. Dependencies are pinned in the repository's
lockfile and Git submodules.

Contract builds separately use Foundry 1.7.1 and Solidity 0.8.28. Provision that
compiler locally: `contracts/foundry.toml` selects offline operation.
The Rust bootstrap installs its specified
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
bash tools/bootstrap.sh
bash build.sh
```

Run bootstrap only when those tools are absent. These commands build the three websites.
They do not sign transactions, start a public deployment or upload collections.

For a focused website build:

```sh
bash build.sh publisher
bash build.sh moderator
bash build.sh search
```

Omit the role to build all three. Each public output is a standalone folder at
`static/<role>/`, containing the page, generated JavaScript wrapper
and gzip Wasm file. Packaging inlines the CSS and bootstrap source. Git ignores
this intermediate output. After packaging succeeds, the build also updates the complete
Git-visible package at `docs/sites/<role>/`. After building Publisher, serve its output with:

```sh
python3 -m http.server 8080 --directory static/publisher
```

Open `http://localhost:8080/`. Each folder contains `index.html`,
`swarm_<role>.js`, `swarm_<role>_bg.wasm.gz`, `MODERATION_GUIDELINES.md` and
`asset-hashes.json`. Do not edit generated files.
`WASM_BINDGEN` can select an existing matching bindings CLI. `CARGO_HOME` and an
absolute `CARGO_TARGET_DIR` can reuse a local cache. Neither variable requires a
particular computer or drive.

The root frontend package uses mutually exclusive `publisher`, `moderator` and
`search` build features. `build.sh all` builds them separately and gives each its
own output folder. A Wasm build without a role or with multiple roles is rejected.

For contracts:

```sh
git submodule update --init --recursive
forge build --root contracts --use 0.8.28
```

Python 3 can serve a static folder as above; Anvil is only needed for a local chain.

## Native checkpoint tool

The native checkpoint processor is built separately:

```sh
bash tools/checkpoint/build.sh
```

It is installed under ignored `tools/local-session/.tools/` and never belongs in a
public website collection. [Checkpoint documentation](../tools/checkpoint/README.md)
explains its file-processing role.

## Package and publish

The build creates a separate allowlisted collection for each website. Generated
JavaScript loads Wasm; test-only exports and configuration are excluded from these
public packages. Publishing is a separate operator action, described in the
[operator guide](OPERATORS.md#publish-website-collections-and-maintain-storage).

## Owned local-environment upload tool

`node tools/local-bee/publish-sites.mjs publisher` uploads one built website to
an already running owned local Bee-factory environment. Use `moderator` or `search`
for the other sites. It checks environment ownership, current session records,
postage usability and the exact collection before uploading and reading it back.
`LOCAL_BEE_SESSION_ROOT` selects the local record directory; its default is
`tools/local-session`. It does not create an environment or configure a public Bee.

For your own public-testnet Bee, use its collection uploader or API as described
in the operator guide. Keep all five files from `static/<role>/` together.
