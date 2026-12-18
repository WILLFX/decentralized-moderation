# Deployable websites

These folders contain complete, checked-in browser builds:

| Site | Complete build | Editable source entry |
| --- | --- | --- |
| Publisher | [publisher/](publisher/) | [src/publisher](../../src/publisher/) |
| Moderator | [moderator/](moderator/) | [src/moderator](../../src/moderator/) |
| Reader | [search/](search/) | [src/search](../../src/search/) |

Each build contains `index.html`, its JavaScript wrapper, `.wasm.gz`,
`MODERATION_GUIDELINES.md` and `asset-hashes.json`. Styles and startup code are
already included in the HTML. Keep the full directory together, including `swarm/`
and Publisher's storage modules; verify all entries in `asset-hashes.json`. The loader decompresses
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
Do not upload the parent `sites/` folder as a single application. A static HTTPS
host can also serve each complete directory. Secure, non-opaque browser contexts
are required. Framed startup is allowed, but an unsandboxed same-origin parent
can access application state; see the [content boundary](../OPERATORS.md#match-content-access).

The official deployment is bundled. Publisher's optional Bee settings do not
replace contract pins. Published links and operator profile inputs are in the
[release entry](../releases/TESTNET_MVP.md). Personal credentials, wallets and
recovery files are not part of these builds.

## Rebuild

Follow the [tool setup](../BUILD.md), then run:

```sh
bash build.sh publisher
```

Use `moderator`, `search`, or omit the argument for all three. After packaging succeeds, the build updates both `static/<role>/` and `docs/sites/<role>/`.
The former is ignored build output; the latter is the Git-visible snapshot to
include when committing an updated website build. Do not edit generated files.
Rebuilding does not upload to Swarm or change the published release references.
