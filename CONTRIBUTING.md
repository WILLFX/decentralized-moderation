# Contributing

For a bug, [open an issue](https://github.com/WILLFX/decentralized-moderation/issues) with the app, action, expected result and actual result. Include a public case number **and contract** or a transaction hash if useful. For sensitive issues, arrange a private exchange before sharing details.

## Where to work

| Change | Start here |
| --- | --- |
| Publishing, moderation or discovery | [Publisher](src/publisher/), [Moderator](src/moderator/) or [Search](src/search/) |
| Wallet, transport or shared presentation | [Browser code](src/browser/) |
| Metadata, case reads or transaction encoding | [Protocol library](src/protocol/) and [metadata format](docs/METADATA.md) |
| Contract behavior | [Contracts](contracts/) and [protocol](specs/protocol.md) |
| Viewer permissions or distribution | [Weeb-3](https://github.com/weeb-3-model-A/weeb-3) |

## Before opening a pull request

- Keep the branch focused. [Build the affected components](docs/BUILD.md) and describe what you checked and what remains unverified.
- Explain compatibility with existing cases, profiles and recovery files. For changes to voting or payment, check [trust boundaries](docs/SECURITY_AND_OPERATING_BASIS.md), receipts, settlement, refunds and index membership.
- Keep the protocol, clients and specifications consistent. The deployed [guidelines](MODERATION_GUIDELINES.md) are identified by their exact bytes. Editing those bytes requires a new deployment identity.
- Exclude keys, passwords, private RPC settings, node data, drafts, postage state and recovery files.
