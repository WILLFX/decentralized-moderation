# Decentralized Moderation

A Swarm reference lets you retrieve a file. What if you know the subject but have never seen the reference?

This project gives Swarm a searchable index of publications reviewed by people. Publishers describe their work. Moderators check whether the content is suitable for a general audience and whether the description and topics fit. Readers can find approved listings by subject, including related terms.

## Try it on testnet

| | What you can do |
| --- | --- |
| [Search](https://weeb-3-model-a.github.io/weeb-3/#/testnet/bzz/ea77dda767ee87b069689a65002d60d8720464f5f972e60eef0dceccb275e18e/isolated-search) | Find and open content without a wallet. |
| [Publish](https://weeb-3-model-a.github.io/weeb-3/#/testnet/bzz/2095c4c3ea097fe9522e775d19d4600f00d6e589b6d7ab37cd3b2f7b643be3f8/isolated-publisher) | Share a file or an existing reference and pay for a review. |
| [Review](https://weeb-3-model-a.github.io/weeb-3/#/testnet/bzz/19122d16e7f10d33b32166358e4bf9059de5a4fc9c9c78f3c41b9f8b289ad7d0/isolated-moderator) | Browse cases freely. Stake to vote, then return to reveal your decision. |

Open any app in your browser. Weeb-3 retrieves it from Swarm. You don't need a local Bee node or a configuration file.

## What approval means

Moderators apply [shared guidelines](MODERATION_GUIDELINES.md). They record their decisions privately, then return to reveal them. If enough people reveal, the contract draws a result using the share of votes for each outcome. Participants can challenge a preliminary decision.

Approval makes a listing discoverable. It doesn't certify safety or guarantee storage. Removing a listing changes the index and leaves the file on Swarm.

**Before spending or voting**, check the [participant guide](docs/PARTICIPANTS.md) for costs, backups and deadlines.

[Protocol](specs/protocol.md) · [Current release](docs/releases/TESTNET_MVP.md) · [Operations](docs/OPERATORS.md) · [Contribute](CONTRIBUTING.md)
