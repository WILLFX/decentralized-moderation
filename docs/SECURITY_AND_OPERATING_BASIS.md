# How the system works

Publisher stores the file and its [description](METADATA.md) separately on Swarm. The review fee opens a case that records their references and topic keys. Moderators judge whether the description fits. The contract never reads the file.

A final approval puts the listing in the topic index. Search checks the approval that owns each listing and checks membership again on selection. A removal affects only topics still owned by its target. Each client can rank the same approved entries differently.

## What the browser trusts

- **Viewer.** The public apps trust the entire `https://weeb-3-model-a.github.io` origin. Weeb-3 checks the collection reference and both file hashes before loading an isolated frame. Its restricted connection supplies reads, role-specific persistence and wallet requests. Search has no signing, postage or private storage authority. Isolation between frames cannot protect against a compromised trusted viewer.
- **App.** Each build pins the chain, contract addresses, runtime hashes, registry links, versions and guidelines identity. Publisher and Moderator also authenticate the guideline bytes before review. A replacement app can change what users see. It cannot change immutable contract rules.
- **RPC.** Clients check canonical block hashes and recheck evidence. The provider supplies chain and finality information. The browser does not independently run consensus.
- **Wallet.** Each request binds the account, network, destination and operation. The viewer validates allowed actions. Users still inspect and authorize each transaction.

## Private choices and disclosure

A commitment hides a vote with a random salt. The encrypted vault and backup preserve both. Public history cannot recover them. Once disclosed, a vote and salt cannot become private again, even after a chain reorganization.

Before disclosure, Moderator checks finalized and latest evidence, the wallet, head freshness and time for inclusion. It repeats the final safety check after wallet reads. A stale head, inaccurate clock or delayed finality may block disclosure. No client margin extends a deadline.

## Interrupted signing

A lost wallet response can follow a successful send. The journal retains the original intent. Reconciliation checks sender, destination, nonce, calldata and canonical receipt. Imported records are hints. Neither a missing receipt nor a reload authorizes a retry.

Changing a private choice requires evidence the original was unsent. Retained secrets let the client match the commitment that actually landed. Replacements and cancellations must satisfy the original request's checks.

## Timing and incentives

- Eligibility assumes the [supported block timing](../specs/protocol.md#41-scheduling-commitment-and-revelation). An expired, uncached seed can block positive-bit admission outside that range. Zero bits still require an eligible stake period. Earlier deployments retain their own rules.
- An outcome uses its original hash from block history or a round-specific cache. A cached original remains drawable. [Expiry](../specs/protocol.md#431-original-hash-recovery-and-expiry) refunds an initial case or preserves the last completed outcome on challenge.
- Staking does not prove one person controls only one address. Block producers can influence randomness. Rewards follow agreement with the final result. They cannot prove honesty.
- Scheduled windows advance with time. Drawing, recovery and settlement require someone to pay gas. There is no guaranteed caller.

## Content and storage

A reference authenticates bytes. It cannot prove safety, truth or continued availability. Storage requires postage. Index approval does not renew it.

Keep active content off the trusted origin. URL paths, CSP and `noopener` cannot isolate same-origin storage. Standalone clients require a secure, non-opaque origin and check the effective origin even in an inherited frame. Hosted apps instead use sandboxed frames with restricted viewer access. Only permitted verified raster images qualify for inline case previews.

Changing origin does not transfer local state. Keep original site data and encrypted backups until recovery succeeds.
