# Moderation contracts

These Solidity contracts implement the [protocol reference](../specs/protocol.md).
See [deployment and replacement](../docs/OPERATORS.md#deploy-or-replace-contracts) for the activation sequence.

| Contract | Responsibility |
| --- | --- |
| `src/Moderation.sol` | Submission, paired-group voting, outcome draws, challenges, fee custody and settlement |
| `src/StakeRegistry.sol` | Fixed stakes, outstanding votes and additive frozen time |
| `src/IndexRegistry.sol` | Entry facts and paged topic membership |
| `src/ModerationAuthority.sol` | Delayed version authorization, registered cases and removal ownership |
| `src/testnet/ChiadoTestToken.sol` | Chiado-only TEST token with a public faucet |

## Build

The Foundry configuration selects Solidity 0.8.28, Cancun, optimizer runs 200 and
via-IR compilation. Provision the compiler locally before using offline mode.
Compiler settings affect deployed runtime hashes; keep them aligned with the
artifacts used for deployment and profiles.

Run from this directory.

```sh
forge build --use 0.8.28
```

## When changing an interface

- Bind commitments to the expected round and challenges to both round and preliminary outcome.
- Read effective deadlines from the schedule. The stored phase can lag a time-driven transition.
- Recover the original draw hash only. Check `outcomeRecoveryOf` before caching or expiring it.
- A caller can settle another person's vote or trigger their refund. The contract determines the recipient.
- Check the [registry permissions](../specs/persistent-registries.md) before changing case ownership or removal. A newer approval can own the same topic.
