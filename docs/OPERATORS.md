# Operations

[Current deployment](releases/TESTNET_MVP.md) · [Build an app](BUILD.md) · [Publish an update](#publish-website-collections-and-maintain-storage) · [Contract changes](#deploy-or-replace-contracts)

An app update needs a new Swarm collection and viewer pin. Reuse the deployed contracts and their verified profiles unless the protocol itself changes.

## Publish website collections and maintain storage

1. Build the isolated role from the intended source revision. Check the tar hash and its two entries, `index.html` and the exact `MODERATION_GUIDELINES.md`. Check the release origin and scan for secrets or local paths.
2. Use a synchronized Bee on Swarm testnet (network 10) with connected peers. Check the existing batch's owner, usability, remaining lifetime and capacity **in every affected bucket**, including the collection manifest. A batch ID alone cannot sign stamps. Keep the issuing key with its owner.
3. Upload the tar as one collection with `index.html` as the default document. Record the returned reference and upload tag. Verify propagation, then retrieve both files through an independent peer connection and compare sizes and SHA-256 hashes. Stop on a mismatch or incomplete retrieval.
4. In [Weeb-3](https://github.com/weeb-3-model-A/weeb-3), change only the released app's reference and hashes in `tools/pins.json` and its README link. Build the pinned viewer. Verify its full file list, vendor hashes, licenses, sandbox permissions and unchanged app pins against the current distribution.
5. Keep source on `main` and only reviewed runtime files on `gh-pages`. Verify the served HTTPS bytes against the new runtime manifest. Open the app in a fresh browser. Update the [app links](../README.md#try-it-on-testnet), [participant links](PARTICIPANTS.md) and release entry together.

Protect the **entire** viewer origin. A different path cannot isolate untrusted scripts. Keep a known-good viewer revision and its matching app pins for rollback. A new pin can make an older app link unusable.

Monitor postage expiry, price, capacity, peer connectivity and pending uploads. Renew storage before expiry. Preserve Bee's data, configuration and keys. Use a Sepolia RPC that serves historical postage logs. Postage and peer payments are separate. Secure any upload API with authorization, even when CORS is configured.

## Fund test accounts

Chiado's TEST token has 16 decimals. Its public `faucet()` mints 1,000 TEST to the caller. [Chiado network settings](https://docs.gnosischain.com/about/networks/chiado) cover test xDAI for gas. Sepolia postage uses sBZZ and test ETH.

## Match content access

Metadata uses raw bytes. For standalone access, match `/bytes` for raw content or `/bzz` for a Bee file or collection. Keep the same mode across apps. Website packaging does not determine the submitted file's format. See [content isolation](SECURITY_AND_OPERATING_BASIS.md#content-and-storage).

## Deploy or replace contracts

| Intent | Entry point | What stays |
| --- | --- | --- |
| New family | `contracts/script/Deploy.s.sol` with an existing token | Earlier families retain their own cases, funds, refunds and indexes. |
| New moderation version | `Deploy.runVersion(config, authority)` | Reuse the bound authority, token and registries. Current logic requires `stakePeriodVersion() == 1`. |
| New Chiado setup including a faucet token | `DeployChiado.runChiado` | This creates another TEST token. Avoid it when retaining the existing one. |

1. Verify creation receipts, chain, runtime hashes, constructor parameters, guideline bytes and contract links. New families start inactive. Have the Safe bind their registries once.
2. Propose the exact runtime hash and `rulesHash()`. The 600-second notice starts at proposal execution. Check finalized evidence of the proposal and elapsed notice before calling permissionless `activate()`.
3. Verify the activation receipt and authority's `active()` address. Update the [deployment record](../deployments/chiado/deployment.json) and [profiles](../deployments/chiado/profiles/) from deployed evidence. Keep previous registered versions and their guideline pins in the same family's `persistent.versions`.
4. Check the supported sources in [official.rs](../src/browser/official.rs) before rebuilding. Preserve access to older work. A profile cannot migrate a stake or listing, bridge removals or retire a contract.

Retirement requires a separate decision. `Deploy.runRetirement` creates a candidate for the old authority's own notice and activation process. It stops new admission while preserving case completion and custody. See [registry permissions](../specs/persistent-registries.md#clean-replacement-and-retirement).

## Case completion and settlement

Voting transitions and reveal opening follow the [schedule](../specs/protocol.md#41-scheduling-commitment-and-revelation). Drawing, expiry, finalization, settlement and refunds need a caller and gas.

For a terminal case, use its canonical `Committed` and `Challenged` events across all rounds. Pass 1–32 addresses to `settleUnrewarded`. It skips winners, missing entries, duplicates and settled votes. Unresolved votes can qualify. Read `Claimed` events for progress. A revert settles nothing. Omitted addresses can follow later.

Winners can use `claim` independently. Batch callers earn no bounty, so settlement can be delayed.
