# Runnable website builds

Run `bash build.sh` from the repository root to create complete `publisher/`,
`moderator/` and `search/` folders here. Each contains its HTML, JavaScript wrapper,
gzip Wasm, guidelines and asset hashes. Serve or upload one complete folder.

These generated folders are ignored by Git. Complete checked-in builds are in
[`docs/sites/`](../docs/sites/README.md); editable application sources are in
[`src/`](../src/). See the [build guide](../docs/BUILD_AND_TEST.md).
