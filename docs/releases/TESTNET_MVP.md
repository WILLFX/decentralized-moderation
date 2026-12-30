# Chiado testnet release

[Open the apps](../../README.md#try-it-on-testnet) · [Viewer manifest](https://github.com/weeb-3-model-A/weeb-3/blob/eafe6d0a540445d9082f2e751fcea89aac31361e/runtime-manifest.json)

## Application sources

| App | Source commit | Main change |
| --- | --- | --- |
| Publisher | [1d567ac](https://github.com/WILLFX/decentralized-moderation/commit/1d567aca249a9a81f6a0fa12b912127f35a77337) | Separate storage, public upload, allowance and submission steps |
| Search | [4b7d7a7](https://github.com/WILLFX/decentralized-moderation/commit/4b7d7a7da12d287482ddb5b1f982ef890baca6f6) | Exact topics first, then related results |
| Moderator | [929928c](https://github.com/WILLFX/decentralized-moderation/commit/929928c756f520a2cce0b4d4d9b10540e97c97a1) | Case workspace, recovery, duty tracking and wallet review |

The [viewer source](https://github.com/weeb-3-model-A/weeb-3/tree/5e106b50f08c898aa9e6c5c6bd35b226b0098eec) pins the three Swarm collections and their file hashes. The [December standalone manifest](../../deployments/chiado/manifest.json) describes earlier packages in [docs/sites](../sites/), separate from the hosted apps.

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
