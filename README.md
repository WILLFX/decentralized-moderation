# Decentralized Moderation

A Swarm reference lets you retrieve a file. What if you know the subject but have never seen the reference?

This project gives Swarm a searchable index of publications reviewed by people. Publishers describe their work. Moderators check whether the content is suitable for a general audience and whether the description and topics fit. Readers can find approved listings by subject, including related terms.

## Try it on testnet

| | What you can do |
| --- | --- |
| [Search](https://weeb-3-model-a.github.io/weeb-3/#/testnet/bzz/a9cf332a706846fc1ba31eb7b288be5384a35c0a441e056c9f8d4174c4012e4a/isolated-search) | Find and open content without a wallet. |
| [Publish](https://weeb-3-model-a.github.io/weeb-3/#/testnet/bzz/f78e6cc3c76c506ecef10754410a24281740165513a8eae62b12da0ca63a7f9f/isolated-publisher) | Share a file or an existing reference and pay for a review. |
| [Review](https://weeb-3-model-a.github.io/weeb-3/#/testnet/bzz/62cee85f1499b9e5f634afd8770f6c3ba6fc58da7fb0b3b57ff3f22efed3d8cb/isolated-moderator) | Browse cases freely. Stake to vote, then return to reveal your decision. |

Open any app in your browser. Weeb-3 retrieves it from Swarm. You don't need a local Bee node or a configuration file.

## What approval means

Moderators apply [shared guidelines](MODERATION_GUIDELINES.md). They record their decisions privately, then return to reveal them. If enough people reveal, the contract draws a result using the share of votes for each outcome. Participants can challenge a preliminary decision.

Approval makes a listing discoverable. It doesn't certify safety or guarantee storage. Removing a listing changes the index and leaves the file on Swarm.

**Before spending or voting**, check the [participant guide](docs/PARTICIPANTS.md) for costs, backups and deadlines.

[Protocol](specs/protocol.md) · [Current release](docs/releases/TESTNET_MVP.md) · [Operations](docs/OPERATORS.md) · [Contribute](CONTRIBUTING.md)
