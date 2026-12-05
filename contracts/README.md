# Moderation contracts

These Solidity contracts implement the [protocol reference](../specs/protocol.md).
The [testnet release entry](../docs/releases/TESTNET_MVP.md) identifies the deployed
stack; [operator guidance](../docs/OPERATORS.md) explains another deployment.

| Contract | Responsibility |
| --- | --- |
| `src/Moderation.sol` | Submission, paired-group voting, outcome draws, challenges, fee custody and settlement |
| `src/StakeRegistry.sol` | Fixed stakes, outstanding votes and additive frozen time |
| `src/IndexRegistry.sol` | Entry facts and paged topic membership |
| `src/ModerationAuthority.sol` | Delayed version authorization, registered cases and removal ownership |
| `src/testnet/ChiadoTestToken.sol` | Chiado-only TEST token with a public faucet |

## Build and commands

The Foundry configuration selects Solidity 0.8.28, Cancun, optimizer runs 200 and
via-IR compilation. Provision the compiler locally before using offline mode.
Compiler settings affect deployed runtime hashes; keep them aligned with the
artifacts used for deployment and profiles.

From this directory:

```sh
forge build --use 0.8.28
```


## Progressive committee selection

The current source uses 30-minute eligibility tiers and a 15-minute window after
the third valid commitment. The constructor requires `maxWaitForThird = 1800` and
`commitWindow = 900`. The starting threshold is pinned at case opening; each round
has fresh A/B clocks and original seed caches. See [scheduling](../specs/protocol.md#41-scheduling-commitment-and-revelation)
for exact boundaries and the supported Chiado population range. Positive-bit
commitments retain the original seed; zero-bit admission needs no seed lookup.

These rules require a new moderation deployment. Existing on-chain versions and
public profiles retain their current behavior. No deployed state is migrated by
compiling this source.

## Deploy and link

`script/Deploy.s.sol` takes a `Moderation.Config`, stake amount, authorizer and
notice period. It creates the authority, both registries and `Moderation`, leaving
the family inactive. The authorizer binds the registries and proposes the reviewed
version; anyone can activate it after the notice period. `verify` checks the bound
connections. `script/DeployChiado.s.sol` adds the TEST faucet token and enforces
chain ID 10200. Its `runChiado(deployer, authorizer, noticePeriod)` takes public
addresses; it does not assume the deployer controls governance.
For an existing family, `runVersion(config, authority)` creates only the new
moderation version. It requires the configured token and registries to match the
already-bound authority, validates the guideline bytes, and leaves proposal and
activation to the existing authorizer and notice period. `DeployChiado` also
enforces chain ID 10200 on this path.

A dry script run simulates; broadcasting/signing is a separate operator action.

The root `MODERATION_GUIDELINES.md` supplies the immutable guideline hash. Do not
rewrite its bytes while reusing a deployment identity. New guidelines or contract
logic require new contract addresses and profiles; a website update cannot upgrade
an existing immutable stack.

## Interfaces to retain when changing code

- `challenge(caseId, expectedRound, expectedPreliminary)` binds the reviewed
  decision at execution. The one-argument overload always refuses.
- `outcomeRecoveryOf`, `cacheOutcome` and `expireOutcome` describe the original
  target and precise recovery boundary. A cached original remains drawable.
- `pairScheduleOf` supplies effective deadlines even when stored phase lags the
  first admissible second-group commitment.
- `claim(caseId, moderator)` settles once and pays that moderator. Refunds pay the
  original submitter. Phase advancement and per-vote settlement are permissionless.
- The index records listing origins and current membership separately. A removal
  targets the listing's case and cannot choose a different set of topics.

Read the protocol before changing settlement, seed recovery or phase events.
Arithmetic, exact-call binding and client ABI behavior must agree across components.

## Persistent-registry contracts

The canonical contracts in `src/` include delayed replacement authorization and
case-scoped completion rights. See the
[persistent-registry interface](../specs/persistent-registries.md) for permissions,
configuration and the client boundary. The current Chiado release uses this family.
Earlier fixed-link deployments remain separate sources, with their own case and
custody records.
