# Decentralized Moderation

Decentralized Moderation helps people publish Swarm content for review and discover
approved listings by topic. It combines three websites with a shared moderation
protocol and an on-chain index.

[Swarm](https://www.ethswarm.org/) stores the content. A content reference identifies
its bytes. The publisher adds metadata: a title, description, type and topics in a
common format. Moderators review the content and its description against shared
guidelines. Approved listings enter the index, which discovery clients can read
and present in their own way.

## Use the testnet MVP

Open the latest websites through the public weeb-3 links below. The existing
Chiado contracts and connection profiles remain unchanged; find their details in
the [testnet release entry](docs/releases/TESTNET_MVP.md).

| What you want to do | Website | Guide |
| --- | --- | --- |
| Find approved content and open it | [Swarm Search](https://lat-murmeldjur.github.io/weeb-3/testnet/bzz/88da79b5d2825719cf38aa6b1878c11196db12e80cc06e11f413652ea7efb760/) | [Discover content](docs/PARTICIPANTS.md#discover-content) |
| Describe content and submit it for review | [Swarm Publish](https://lat-murmeldjur.github.io/weeb-3/testnet/bzz/ea69b9685cd4768087a5608bc5ea8b0e1c7c00eb1df10441ae841cb00fb06a47/) | [Publish content](docs/PARTICIPANTS.md#publish-content) |
| Stake, review cases, vote and collect rewards | [Swarm Review](https://lat-murmeldjur.github.io/weeb-3/testnet/bzz/05aa9220d88f70b5e4e05d4c501477f77f96ef5d05311a5f7000f1c2b6881ffc/) | [Moderate content](docs/PARTICIPANTS.md#moderate-content) |

Reading needs no wallet. Publishing and moderation use a compatible browser wallet
on Chiado, the Gnosis testnet. Moderation fees and stakes use the release's **TEST**
token; transaction fees use Chiado test xDAI. Swarm upload services handle their own
storage funding.

You can use your own wallet and Bee connection, or services supplied by an operator.
You do not need to deploy contracts or operate a Bee node to participate when those
services are supplied. The applications include the official deployment configuration.
Participants do not supply deployment profiles. Earlier contracts retain their own
records; use the application associated with that work.

## How review works

A paid review request is a **case**. Two groups of eligible staked moderators commit
their choices privately, then reveal them in a shared period. The contract draws
an outcome from the combined votes. A challenge can start another round. Once the
outcome is final, matching votes share the review fee; contrary votes and missing
reveals can freeze a moderator's stake for a period. The stake itself is not taken.

The index records approval, topics and review facts. Search clients can choose their
own ranking and presentation. Approval is a judgment under the deployment's
guidelines, not a guarantee about every use of the content. Removing a listing
changes the index; it does not delete content from Swarm.

## Operate or contribute

Editable applications live in `src/publisher`, `src/moderator` and `src/search`.
Shared browser code is in `src/browser`; pure protocol code is in `src/protocol`.
Run `bash build.sh` from the repository root to build all three into `static/`.

- **Ready-to-deploy websites:** [Publisher](docs/sites/publisher/),
  [Moderator](docs/sites/moderator/), [Reader](docs/sites/search/).
  Each folder includes its HTML, JavaScript wrapper, gzip Wasm and supporting
  assets. No compiler is needed to serve or upload these builds.
  See [run or deploy a website](docs/sites/README.md).
- [Operator guide](docs/OPERATORS.md): deployments, services, profiles, Bee access,
  website hosting and storage renewal.
- [Contributor guide](CONTRIBUTING.md): repository layout and development workflow.
- [Architecture](docs/ARCHITECTURE.md): how the applications, contracts and metadata fit.
- [Protocol reference](specs/protocol.md): exact voting, timing and settlement rules.
- [Metadata format](docs/METADATA.md): the format shared by publishing and discovery.

## Feedback

Use [GitHub Issues](https://github.com/WILLFX/decentralized-moderation/issues) for
questions, bugs and proposals. Include the website, release or contract address,
what you tried, and what happened. Public transaction hashes can help diagnose a
transaction problem. Keep passwords, keys, private recovery files and service
credentials out of reports.
