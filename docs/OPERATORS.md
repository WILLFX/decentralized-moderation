# Operator guide

The released applications use the official Chiado deployment and direct Swarm
testnet access. Participants do not install Bee or import deployment profiles.
Operators maintain deployment records, website availability and any optional Bee service.

## Current deployment

The [release entry](releases/TESTNET_MVP.md) lists the four contracts activated on
18 December 2026. [deployment.json](../deployments/chiado/deployment.json) records
their runtime hashes and guidelines identity. The existing TEST token and 2-of-3
founder-controlled Safe were retained; the replacement notice is **600 seconds**.

This is a new registry family with native uninterrupted-stake tracking. It contains
no imported balances, cases or listings. Earlier families remain separate and were
not retired. Their existing completion, refund and withdrawal rights remain on-chain.
Do not treat a case number or approval from another family as a current-family record.

Moderation runs on **Chiado (10200)**. Swarm testnet uses **network 10**, with storage
contracts on **Sepolia (11155111)**. TEST pays moderation fees and stakes; Chiado test
xDAI pays moderation transaction gas. Storage postage uses sBZZ and Sepolia test ETH.

## Deploy or replace contracts

`contracts/script/Deploy.s.sol` accepts an existing token and creates an authority,
stake registry, index and moderation contract. The family starts inactive. Verify
the creation receipts, runtime code, constructor settings and links before the
Safe binds the registries and proposes the exact runtime hash and `rulesHash()`.
The notice begins when the proposal transaction executes, not when owners sign.
After the notice, `activate()` is permissionless but still requires a transaction.
Verify its receipt and the authority's `active()` address before updating profiles.

`DeployChiado.s.sol.runChiado` also creates a TEST faucet token. Do not use that
entry point when retaining the existing token. Keep signing keys outside the repository.

### Replace moderation logic in an existing family

Use `Deploy.runVersion(config, authority)` only with compatible registries. Current
Moderation requires `stakePeriodVersion() == 1`; an older registry without this
information cannot be made compatible by changing its profile.

A version replacement retains the same authority, token, stake registry and index.
Keep the existing registered versions and their original guideline pins in that
family's `persistent.versions`. Verify and propose the replacement, wait the notice,
then activate it. Old registered versions retain case-scoped completion rights.

Creating a new family is different: its versions list must not include contracts
registered by an unrelated authority. There is no automatic cross-family migration,
listing aggregation or removal bridge.

Retiring an earlier family is a separate governance action. `Deploy.runRetirement`
creates a candidate which the old authority must approve through its own notice
and activation process. Retirement stops new admission while preserving existing
case completion and custody rules. See [retirement semantics](../specs/persistent-registries.md#clean-replacement-and-retirement).

## Configure official builds

The six files in [profiles/](../deployments/chiado/profiles/) and the deployment
record are build/operator inputs. The application bundles its official identities;
participants cannot substitute a deployment URL or contract pins.

Use actual deployed addresses, runtime hashes, guidelines identity and rules hashes.
Do not use creation predictions or bytecode templates as deployed identities.
`src/browser/official.rs` defines the supported official sources and supplies
browser Swarm network 10 access. Only explicitly included older sources can be
resolved by the current clients. Keep original application links for other work.

An `existingWork` profile disables new publication payments and staking in clients
that use it. It does not retire a contract, disable older websites, or migrate state.
Publisher's optional Bee settings change its storage connection, not contract identity.

## Committee selection and timing

Each current stake period must begin strictly before the relevant committee's seed
block. Withdrawal clears it; restaking establishes a new start. This applies to both
committees, challenge rounds and zero-bit selection. It does not limit concurrent cases.

The current configuration uses a two-block seed lag, 30-minute widening tiers and
a 15-minute window after the third commitment. Original seeds come from native
history or EIP-2935; no extra moderator seed-caching transaction is required within
the [supported scheduling range](../specs/protocol.md#41-scheduling-commitment-and-revelation).
Under the stated five-second minimum block step, that range is fewer than
134,217,728 staked addresses at case opening. It is an operating bound, not a registry cap.

Scheduled voting transitions and reveal opening need no closing transaction.
Reveal windows start at their scheduled times and cannot be extended by a late call.
Outcome drawing, finalization, expiry/recovery, claims and refunds still require
transactions. There is no background caller or guaranteed keeper incentive.

## Fund test accounts

TEST has 16 decimals. Its public `faucet()` mints 1,000 TEST to the caller.
The current stake is 10 TEST and minimum review fee is 0.01 TEST. Participants also
need Chiado test xDAI for gas. See the [Chiado network guide](https://docs.gnosischain.com/about/networks/chiado).
TEST and Chiado gas do not pay for Swarm storage.

## Match content access

Raw content uses `/bytes`; files and website collections use `/bzz`. Metadata is
stored as raw bytes. A website collection's route does not determine the route of
the content submitted through it. Preserve the selected content mode when reviewing
or sharing externally uploaded references.

The applications use the effective security origin, including in inherited-origin
frames. Secure contexts and non-opaque HTTP(S) origins are required. Frame loading
is allowed; it is not proof of isolation from the parent. An unsandboxed same-origin
parent can access application state. Different Swarm paths are not different origins.

Keep untrusted active content separate from the application origin. The clients
reject same-origin external content links and preserve their CSP. Moderator can
display permitted verified raster images without executing them as documents.
See [content and storage](SECURITY_AND_OPERATING_BASIS.md#content-and-storage).

## Run Bee or use a service

Browser retrieval does not require a reader wallet. Peer credit and replenishment
can cause waits; free bandwidth is not unlimited. Browser publishing requires
user-controlled storage funding and key recovery. A personal Bee remains optional.

For a release operator's Bee, reuse its existing data, key store and configuration.
Choose Swarm network 10 and a Sepolia RPC that can supply historical postage logs.
Let synchronization complete before checking the batch. A batch ID alone does not
authorize another node to issue stamps. Protect upload services with authorization;
CORS only controls browser access and does not replace authorization.

## Publish website collections and maintain storage

Run `bash build.sh all` with the [pinned toolchain](BUILD.md). It updates
`static/{moderator,publisher,search}` and their checked-in `docs/sites/` snapshots.
Build from canonical source bytes: guideline identity and embedded configuration
depend on exact input bytes.

Keep each complete site directory, including its `swarm/` runtime assets and the
Publisher storage modules. Use `asset-hashes.json` to verify the entire collection.
The loader decompresses `.wasm.gz`; do not add an HTTP `Content-Encoding: gzip`
header to those already-packaged files.

Upload each site separately as a collection, with `index.html` as its default
document, an existing usable postage batch and local pinning where supported.
Check remaining lifetime and bucket capacity first. After upload, retrieve every
asset and compare its bytes or hash with the prepared build. Local verification
does not by itself prove availability from independent peers or successful browser workflows.

Record the returned Swarm references, archive checksums, asset hashes and deployment
pins in the release manifest. Keep local Bee links and public weeb-3 links matched
to those references. Rebuilding alone neither uploads a site nor changes its public link.

Postage duration depends on storage prices. Monitor it and top up before expiry.
Keep the Bee data directory and signing keys: replacing them is not a renewal.
Postage funding is separate from the retrieval-payment chequebook. Check peer
connectivity and any pending uploads as well as the stamp's usable status.
An approved listing does not renew or replicate its content automatically.

## Case-local penalty settlement

Anyone can call `settleUnrewarded(caseId, moderators)` with 1–32 addresses from one
terminal case. Discover participants from that contract's `Committed` and
`Challenged` events, including challenge rounds, and use canonical evidence.
The contract checks the supplied votes independently.

Winning rewards remain available through ordinary `claim`; the batch skips those
votes. Unresolved votes may be settled because they have no reward. Absent, duplicate
and already-settled entries are skipped. Read `Claimed` events for actual progress:
a successful batch does not mean all participants were included. Omitted addresses
can be supplied later. A reverting batch applies nothing.

The caller pays gas and receives no bounty. Permissionless batching makes enforcement
easier but does not make it inevitable. It adds no concurrency limit and does not
make a winner's claim depend on processing other participants.
