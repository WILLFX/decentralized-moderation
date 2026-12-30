# Moderator

[How to vote and return](../../docs/PARTICIPANTS.md#moderate-content)

| Code | Responsibility |
| --- | --- |
| [journey.rs](journey.rs), [controls.rs](controls.rs) | Match duties to the selected case and explain the next wallet action. |
| [evidence.rs](evidence.rs), [monitor.rs](monitor.rs) | Read public cases and refresh personal evidence for the connected account. |
| [position.rs](position.rs) | Preserve reading position across case changes. |
| [stake.rs](stake.rs) | Check eligibility and guide staking or withdrawal. |
| [vault.rs](vault.rs), [workflow.rs](workflow.rs) | Protect, back up and reveal the exact vote. |
| [requests.rs](requests.rs), [receipt.rs](receipt.rs) | Reconcile pending requests without resending. |

Case numbers repeat across contracts. A link can restore the deployment and case, never a secret, acknowledgment or signing authority. Saved records cover known work only. Locked votes and failed reads can leave gaps.

The encrypted vault accepts version 1 payloads. Version 2 retains earlier secrets when a provably unsent choice changes. Older clients cannot read version 2. All retained records count toward the 512 limit. Reveal must match the mined commitment.

Keep choices and salts out of the public journal. Reserve the reveal request before the second [disclosure check](../../docs/SECURITY_AND_OPERATING_BASIS.md#private-choices-and-disclosure). Do not add journal I/O between that check and the wallet.
