# Deployable websites

These folders contain complete, checked-in browser builds:

| Site | Complete build | Editable source entry |
| --- | --- | --- |
| Publisher | [publisher/](publisher/) | [apps/publisher](../../websites/apps/publisher/) |
| Moderator | [moderator/](moderator/) | [apps/moderator](../../websites/apps/moderator/) |
| Reader | [search/](search/) | [apps/search](../../websites/apps/search/) |

Each build contains `index.html`, its JavaScript wrapper, `.wasm.gz`,
`MODERATION_GUIDELINES.md` and `asset-hashes.json`. Styles and startup code are
already included in the HTML. Keep all five files together. The loader decompresses
the Wasm; serve `.wasm.gz` as a file without adding a `Content-Encoding: gzip` header.

## Run or upload

Clone or download this repository. To try Publisher locally, run from the
repository root:

```sh
python3 -m http.server 8080 --directory docs/sites/publisher
```

Open `http://localhost:8080/`. Substitute `moderator` or `search` for the other sites.
Use HTTP locally or HTTPS when hosting publicly, rather than opening the HTML as
a `file://` URL.

To deploy on Swarm, upload the contents of one site folder as a collection with
`index.html` as its default document, using your Bee connection and postage batch.
Do not upload the parent `sites/` folder as a single application. The same site
folder can be served by a static HTTPS host.

Use the websites' existing connection controls to select your deployment and
services. Public testnet profiles and published Swarm links are in the
[release entry](../releases/TESTNET_MVP.md). Personal credentials, wallets and
recovery files are not part of these builds.

## Rebuild

Follow the [tool setup](../BUILD_AND_TEST.md), then run:

```sh
bash websites/scripts/build.sh publisher
```

Use `moderator`, `search`, or omit the argument for all three. After packaging succeeds, the build updates both `websites/apps/<role>/static/` and `docs/sites/<role>/`.
The former is ignored build output; the latter is the Git-visible snapshot to
include when committing an updated website build. Do not edit generated files.
Rebuilding does not upload to Swarm or change the published release references.
