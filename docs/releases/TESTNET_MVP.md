# Testnet MVP

Updated 18 December 2026. Swarm Publish, Swarm Review and Swarm Search use
moderation contracts on Chiado and content storage on Swarm testnet.

The current registry family was activated on 18 December. It records uninterrupted
staking periods and enforces stake eligibility before committee randomness becomes
known. This is a new family, not a migration of the previous family's balances,
cases or index. The TEST token and authorization Safe are unchanged.

[Release revision `b39dd20`](https://github.com/WILLFX/decentralized-moderation/tree/b39dd20ef7473ea1c8d9c5b5fd9e23fd618940cc)
contains the deployed profiles, published website bundles, asset hashes and links.
The contracts and application implementation come from
[`43c0d0a`](https://github.com/WILLFX/decentralized-moderation/tree/43c0d0abbe54fc25f356f015f344f1fb623f5ef2);
the website builds also include the updated deployment profiles in the release revision.
The [release manifest](../../deployments/chiado/manifest.json) records the collection
references and asset checksums.

## Open a website

Use the weeb-3 links below without installing Bee. The applications include
the official deployment configuration. Search needs no wallet or storage account.
Local Bee links are also provided for operators who run a node on Swarm testnet
(network ID 10).

| Website | Open through a local Bee | Swarm reference |
| --- | --- | --- |
| Swarm Publish | [Open Publisher](http://127.0.0.1:1633/bzz/ea69b9685cd4768087a5608bc5ea8b0e1c7c00eb1df10441ae841cb00fb06a47/) | `ea69b9685cd4768087a5608bc5ea8b0e1c7c00eb1df10441ae841cb00fb06a47` |
| Swarm Review | [Open Moderator](http://127.0.0.1:1633/bzz/05aa9220d88f70b5e4e05d4c501477f77f96ef5d05311a5f7000f1c2b6881ffc/) | `05aa9220d88f70b5e4e05d4c501477f77f96ef5d05311a5f7000f1c2b6881ffc` |
| Swarm Search | [Open Reader](http://127.0.0.1:1633/bzz/88da79b5d2825719cf38aa6b1878c11196db12e80cc06e11f413652ea7efb760/) | `88da79b5d2825719cf38aa6b1878c11196db12e80cc06e11f413652ea7efb760` |

The same released references can also be opened through weeb-3's browser client:

| Access route | Publisher | Moderator | Reader |
| --- | --- | --- | --- |
| weeb-3 - Swarm testnet | [Open Publisher](https://lat-murmeldjur.github.io/weeb-3/testnet/bzz/ea69b9685cd4768087a5608bc5ea8b0e1c7c00eb1df10441ae841cb00fb06a47/) | [Open Moderator](https://lat-murmeldjur.github.io/weeb-3/testnet/bzz/05aa9220d88f70b5e4e05d4c501477f77f96ef5d05311a5f7000f1c2b6881ffc/) | [Open Reader](https://lat-murmeldjur.github.io/weeb-3/testnet/bzz/88da79b5d2825719cf38aa6b1878c11196db12e80cc06e11f413652ea7efb760/) |

The `/testnet/` path selects Swarm network 10. Publishing and moderation wallet
transactions still use Chiado, as described below.

The contracts and Swarm content references are public. The local links are not a
shared hosting service. You may use your own Bee, an operator's service or a
compatible gateway. [Participant guidance](../PARTICIPANTS.md) explains the three
journeys; [operator guidance](../OPERATORS.md) explains service configuration.

## Deployment configuration

The JSON files in [profiles/](../../deployments/chiado/profiles/) are build and
operator inputs. Participants do not import them into the released applications.
The apps authenticate the bundled deployment pins before consequential actions.
Publisher also supports an optional user-supplied Bee connection; it does not
replace the official contract identities.

## Chiado deployment

Select **Chiado, chain ID 10200**, in the publishing or moderation wallet. The
native transaction-fee token is Chiado test xDAI. TEST is the separate moderation
and staking token, with 16 decimal places.

| Contract | Address |
| --- | --- |
| Moderation | [`0xfc4033d802c21123b7227d65ff479fddd8605c09`](https://gnosis-chiado.blockscout.com/address/0xfc4033d802c21123b7227d65ff479fddd8605c09) |
| Stake registry | [`0x846069a23ed1d36703ddffbea210a930548bd36c`](https://gnosis-chiado.blockscout.com/address/0x846069a23ed1d36703ddffbea210a930548bd36c) |
| Topic index | [`0x3146eeea538bd13912b4b72afc4dd270952c5715`](https://gnosis-chiado.blockscout.com/address/0x3146eeea538bd13912b4b72afc4dd270952c5715) |
| TEST token | [`0xf6edbdb55c58f3fb2a4346bea561af3526119dca`](https://gnosis-chiado.blockscout.com/address/0xf6edbdb55c58f3fb2a4346bea561af3526119dca) |
| Replacement authority | [`0x14885cd0e1fc2f403e8dc4d867fa6c1e5567c1e0`](https://gnosis-chiado.blockscout.com/address/0x14885cd0e1fc2f403e8dc4d867fa6c1e5567c1e0) |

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

Earlier families retain their own stakes, cases, refunds and indexes. They were
not retired by this release. Use the application and contract associated with
that work; an old case number does not identify a case in the new family.
The new family's index does not aggregate those older listings.

Commitments are bound to the expected round. Eligibility widens independently
for each committee. The current stake period must begin before that committee's
seed block, even when selection reaches zero required bits. Withdrawal clears
the period; restaking starts a new one.

Committee A-to-B progression and reveal opening follow scheduled chain time
without a separate closing transaction. If initial A closes with no commitments,
it becomes unresolved with a publisher refund. With fewer than three commitments,
B is skipped and A's voters retain a full scheduled reveal window. Outcome drawing,
finalization, claims and refunds still require transactions. Full rules are in the
[protocol reference](../../specs/protocol.md).

Anyone can settle up to 32 supplied unrewarded votes from one terminal case using
`settleUnrewarded`. Winning rewards remain available through `claim`. This reduces
settlement work but does not guarantee that someone will pay its gas.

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
