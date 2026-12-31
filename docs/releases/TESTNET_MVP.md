# Chiado testnet release

**Interim update · 1 January 2027 (EAT)**

This update changes the apps and viewer. The Chiado contracts, fees, voting rules and [guidelines](../../MODERATION_GUIDELINES.md) stay the same. Replace older bookmarks with the links below. The viewer accepts only the collections pinned for this update.

| App | What changed |
| --- | --- |
| [Search](https://weeb-3-model-a.github.io/weeb-3/#/testnet/bzz/a9cf332a706846fc1ba31eb7b288be5384a35c0a441e056c9f8d4174c4012e4a/isolated-search) | Search checks the current listing after reading the description. A deployment mismatch blocks the old results and calls for a fresh search. |
| [Publish](https://weeb-3-model-a.github.io/weeb-3/#/testnet/bzz/f78e6cc3c76c506ecef10754410a24281740165513a8eae62b12da0ca63a7f9f/isolated-publisher) | Publisher distinguishes the deciding vote count from the settlement pool and gives clearer next steps for expired cases and interrupted storage payments. |
| [Review](https://weeb-3-model-a.github.io/weeb-3/#/testnet/bzz/62cee85f1499b9e5f634afd8770f6c3ba6fc58da7fb0b3b57ff3f22efed3d8cb/isolated-moderator) | Review can check files without an image preview and recover corrected vote backups. It recognizes work from an earlier December contract. |

## Application sources

All three [applications](https://github.com/WILLFX/decentralized-moderation/tree/5bef5015a580016417a377d965646ae60352a62c) use the [pinned viewer](https://github.com/weeb-3-model-A/weeb-3/tree/78ce8e47ca661d60f042b86fce60910676fd70c0). The Swarm collection references are in the links above. Check the exact references and file hashes in the [live manifest](https://weeb-3-model-a.github.io/weeb-3/runtime-manifest.json) or the [published distribution](https://github.com/weeb-3-model-A/weeb-3/blob/7e82d32def19de15901f2dfabba2eff666de8e25/runtime-manifest.json).

[Previous viewer manifest](https://github.com/weeb-3-model-A/weeb-3/blob/eafe6d0a540445d9082f2e751fcea89aac31361e/runtime-manifest.json) · [Earlier standalone packages](../../deployments/chiado/manifest.json) · [Participant guide](../PARTICIPANTS.md)

## Chiado deployment

The [contract source](https://github.com/WILLFX/decentralized-moderation/tree/43c0d0abbe54fc25f356f015f344f1fb623f5ef2/contracts) and [deployment record](../../deployments/chiado/deployment.json) identify the family activated on 18 December 2026. Chain ID **10200**. Swarm testnet network **10**. Postage uses Sepolia **11155111**.

| Contract | Address |
| --- | --- |
| Moderation | [`0xfc4033d802c21123b7227d65ff479fddd8605c09`](https://gnosis-chiado.blockscout.com/address/0xfc4033d802c21123b7227d65ff479fddd8605c09) |
| Stake registry | [`0x846069a23ed1d36703ddffbea210a930548bd36c`](https://gnosis-chiado.blockscout.com/address/0x846069a23ed1d36703ddffbea210a930548bd36c) |
| Topic index | [`0x3146eeea538bd13912b4b72afc4dd270952c5715`](https://gnosis-chiado.blockscout.com/address/0x3146eeea538bd13912b4b72afc4dd270952c5715) |
| TEST token | [`0xf6edbdb55c58f3fb2a4346bea561af3526119dca`](https://gnosis-chiado.blockscout.com/address/0xf6edbdb55c58f3fb2a4346bea561af3526119dca) |
| Replacement authority | [`0x14885cd0e1fc2f403e8dc4d867fa6c1e5567c1e0`](https://gnosis-chiado.blockscout.com/address/0x14885cd0e1fc2f403e8dc4d867fa6c1e5567c1e0) |

| Setting | Released value |
| --- | --- |
| Fixed moderator stake | 10 TEST |
| Minimum review fee | 0.01 TEST |
| Commit window after a group's third commitment | 15 minutes |
| Eligibility widening interval | 30 minutes per required bit, followed by a full 30-minute zero-bit interval |
| Shared reveal period | 30 minutes |
| Challenge period | 1 hour |
| Maximum challenges per case | 2 |
| Required reveals | At least 3 from each group in the round |
| Freeze added per contrary vote or missing reveal | 8 days |
| Guidelines | Version 1, hash `0x780247619462ac3dcc846780bffd6e527329ff20673bafe0e33ffc6ecd23b00f` |

The [authorization Safe](https://gnosis-chiado.blockscout.com/address/0x32d21b0ccc5e7d64ab47cc17359cfb05fe977c30) uses two of three founder-controlled accounts and a 10-minute replacement notice. This release did not retire earlier families. They keep separate stakes, cases, refunds and listings. See [replacement rules](../../specs/persistent-registries.md).
