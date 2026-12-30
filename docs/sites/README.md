# Standalone snapshots

[Publisher](publisher/) · [Moderator](moderator/) · [Search](search/)

These are standalone builds. For the current public apps, use the [Weeb-3 links](../../README.md#try-it-on-testnet).

Serve one complete folder, including its Swarm runtime and any storage modules. Verify every entry in `asset-hashes.json`. The loader decompresses `.wasm.gz` itself. Do not add a gzip content-encoding header.

```sh
python3 -m http.server 8080 --bind 127.0.0.1 --directory docs/sites/publisher
```

Open [localhost](http://localhost:8080/). Use a dedicated HTTPS origin for public hosting. Keep untrusted active content on a separate origin.

[Rebuild from source](../BUILD.md#standalone-development) instead of editing generated files.
