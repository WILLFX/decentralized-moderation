# Testnet MVP

Released 4 November 2026. The release includes Swarm Publish, Swarm Review and
Swarm Search, with moderation contracts on Chiado and websites on Swarm testnet.
The website release information was updated on 7 December 2026.

Website source revision: [`4d23e3fa86a1eb6fa8fc9ae899391df755ef7e43`](https://github.com/WILLFX/decentralized-moderation/tree/4d23e3fa86a1eb6fa8fc9ae899391df755ef7e43).
Contract source revision: [`4d23e3fa86a1eb6fa8fc9ae899391df755ef7e43`](https://github.com/WILLFX/decentralized-moderation/tree/4d23e3fa86a1eb6fa8fc9ae899391df755ef7e43).
The registry family was activated on 2 December 2026. Its current moderation
version was activated on 7 December 2026, retaining the same stakes and index.
The [release manifest](../../deployments/chiado/manifest.json) contains the website
references and public asset checksums. Documentation and connection profiles can
be updated independently of these published application bytes.

## Open a website

A Bee or gateway connects your browser to Swarm. Choose one connected to **Swarm
testnet, network ID 10**. The links below use a Bee running on your own device at
its standard local address. If you use an operator's gateway, open
`<gateway>/bzz/<website-reference>/` with the same reference.

| Website | Open through a local Bee | Swarm reference |
| --- | --- | --- |
| Swarm Publish | [Open Publisher](http://127.0.0.1:1633/bzz/9731817cb4db26f163b38fd0641a517d4c1744872ae9c1189239d35b3d5ec954/) | `9731817cb4db26f163b38fd0641a517d4c1744872ae9c1189239d35b3d5ec954` |
| Swarm Review | [Open Moderator](http://127.0.0.1:1633/bzz/9cdce3a4723fb150c0696b1dd5108d37403271d38f20ff9f8461d65228c76105/) | `9cdce3a4723fb150c0696b1dd5108d37403271d38f20ff9f8461d65228c76105` |
| Swarm Search | [Open Reader](http://127.0.0.1:1633/bzz/fd207db084d18e4034da4f90f478d0cd668ad3d6e136192ffa2f187e061e3c0e/) | `fd207db084d18e4034da4f90f478d0cd668ad3d6e136192ffa2f187e061e3c0e` |

The same released references can also be opened through weeb-3's browser client:

| Access route | Publisher | Moderator | Reader |
| --- | --- | --- | --- |
| weeb-3 - Swarm testnet | [Open Publisher](https://lat-murmeldjur.github.io/weeb-3/testnet/bzz/9731817cb4db26f163b38fd0641a517d4c1744872ae9c1189239d35b3d5ec954/) | [Open Moderator](https://lat-murmeldjur.github.io/weeb-3/testnet/bzz/9cdce3a4723fb150c0696b1dd5108d37403271d38f20ff9f8461d65228c76105/) | [Open Reader](https://lat-murmeldjur.github.io/weeb-3/testnet/bzz/fd207db084d18e4034da4f90f478d0cd668ad3d6e136192ffa2f187e061e3c0e/) |

The `/testnet/` path selects Swarm network 10. Publishing and moderation wallet
transactions still use Chiado, as described below.

The contracts and Swarm content references are public. The local links are not a
shared hosting service. You may use your own Bee, an operator's service or a
compatible gateway. [Participant guidance](../PARTICIPANTS.md) explains the three
journeys; [operator guidance](../OPERATORS.md) explains service configuration.

## Public connection profiles

Download the JSON file for the website and accept it through its existing Source
controls. These are **local-Bee presets**, not personal node records. They contain
the released contract identities and standard loopback read addresses. A publisher
supplies their own upload connection and usable batch, or uses an operator's
profile with those settings. No private access credentials or project-owned stamp
is distributed in these files.

| Content access | Publisher | Moderator | Reader |
| --- | --- | --- | --- |
| Raw files, including the in-page file uploader | [Publisher profile](../../deployments/chiado/profiles/raw/publisher.json) | [Moderator profile](../../deployments/chiado/profiles/raw/moderator.json) | [Reader profile](../../deployments/chiado/profiles/raw/reader.json) |
| Bee files and collections opened through `/bzz` | [Publisher profile](../../deployments/chiado/profiles/collections/publisher.json) | [Moderator profile](../../deployments/chiado/profiles/collections/moderator.json) | [Reader profile](../../deployments/chiado/profiles/collections/reader.json) |

Keep the content access mode consistent across a submission's publisher, moderator
and reader connections. Operators using hosted or different Bee services can adapt
these public profiles without changing the deployment pins. See
[matching content access](../OPERATORS.md#match-content-access).

## Chiado deployment

Select **Chiado, chain ID 10200**, in the publishing or moderation wallet. The
native transaction-fee token is Chiado test xDAI. TEST is the separate moderation
and staking token, with 16 decimal places.

| Contract | Address |
| --- | --- |
| Moderation | [`0xec77124452fd228ee5672e7557e0e086cfdf2b5d`](https://gnosis-chiado.blockscout.com/address/0xec77124452fd228ee5672e7557e0e086cfdf2b5d) |
| Stake registry | [`0xf6da05e8ed7340164a2e4ea78089df0c17478be8`](https://gnosis-chiado.blockscout.com/address/0xf6da05e8ed7340164a2e4ea78089df0c17478be8) |
| Topic index | [`0x68eb54068ed1d6e980b2f69eb1dd0636adafc41c`](https://gnosis-chiado.blockscout.com/address/0x68eb54068ed1d6e980b2f69eb1dd0636adafc41c) |
| TEST token | [`0xf6edbdb55c58f3fb2a4346bea561af3526119dca`](https://gnosis-chiado.blockscout.com/address/0xf6edbdb55c58f3fb2a4346bea561af3526119dca) |
| Replacement authority | [`0xe0ef92c380a52680c877fc6ce2cad5d2d9272b26`](https://gnosis-chiado.blockscout.com/address/0xe0ef92c380a52680c877fc6ce2cad5d2d9272b26) |

The [deployment configuration](../../deployments/chiado/deployment.json) includes
the contract code hashes, guidelines identity and known moderation versions used
by the public profiles.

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

The stake registry and topic index persist when an authorized moderation version
is replaced. The [authorization Safe](https://gnosis-chiado.blockscout.com/address/0x32d21b0ccc5e7d64ab47cc17359cfb05fe977c30)
currently has three founder-controlled owner accounts and requires two signatures.
It authorizes exact moderation code and settings with a fixed **10-minute notice**.
Earlier registered versions retain the ability to finish their existing cases.
See the [persistent-registry interface](../../specs/persistent-registries.md).

For a stake, case or listing at an earlier deployment, select its
[existing-work profile](../../deployments/chiado/existing-work/README.md).
Those profiles preserve the original source for completion, refunds, eligible
withdrawals and discovery while blocking new payments and fresh staking in the
matching clients. Approvals from the previous version of this family remain in its shared index.
Approvals at separate earlier deployments remain at their original indexes.

Use the case's actual deadlines. Scheduling, block availability and the calls that
advance a phase affect when actions become available. Full rules are in the
[protocol reference](../../specs/protocol.md).

The TEST contract has a public `faucet()` that mints 1,000 TEST to its caller.
Operators can use it to fund test accounts or distribute TEST to participants.
[Chiado's network guide](https://docs.gnosischain.com/about/networks/chiado) lists
network settings and a faucet for native test xDAI. Neither TEST nor Chiado gas
pays for Swarm storage: a testnet Bee's storage funding is on Sepolia.

## Feedback and continued access

Report issues through the [repository issue tracker](https://github.com/WILLFX/decentralized-moderation/issues).
Name the website and deployment, describe the action and result, and include a
public case or transaction hash where useful. Do not attach private recovery or
service credentials.

The website collections and submitted content need paid storage to remain
available. Bee operators monitor postage and renew it before expiry. A contract
record or content reference does not renew storage by itself.
