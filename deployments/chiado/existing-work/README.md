# Existing-work connection profiles

These profiles keep access to the earlier Chiado deployments through updated
clients that support `purpose: "existingWork"`. They disable new publication
fee approvals, new submissions and fresh staking in those clients. Existing-case
voting and completion, receipt recovery, refunds and eligible stake withdrawals
remain available under the contracts' original checks.

| Source | Publisher | Moderator | Reader |
| --- | --- | --- | --- |
| Earlier workflow deployment, moderation `0x7969b0941d2f41181b85211d95150c3b2501be50` | [Profile](earlier-workflow/publisher.json) | [Profile](earlier-workflow/moderator.json) | [Profile](earlier-workflow/reader.json) |
| Released MVP deployment, moderation `0x006392a3f365c3ed4b2ab39897c6de9e2346cdc8` | [Profile](released-mvp/publisher.json) | [Profile](released-mvp/moderator.json) | [Profile](released-mvp/reader.json) |
| Previous persistent family (4 November), moderation `0x1fc3c373bb6575e92118095746ee4dde9f653d40` â€” raw files | [Profile](persistent-20261104/raw/publisher.json) | [Profile](persistent-20261104/raw/moderator.json) | [Profile](persistent-20261104/raw/reader.json) |
| Same previous family â€” Bee files and collections | [Profile](persistent-20261104/collections/publisher.json) | [Profile](persistent-20261104/collections/moderator.json) | [Profile](persistent-20261104/collections/reader.json) |

| Previous version in the current family (2 December), moderation `0x8e9a95205f038eef6d8e817c5b8780f8a7b7a69b` - raw files | [Profile](moderation-20261202/raw/publisher.json) | [Profile](moderation-20261202/raw/moderator.json) | [Profile](moderation-20261202/raw/reader.json) |
| Same previous version - Bee files and collections | [Profile](moderation-20261202/collections/publisher.json) | [Profile](moderation-20261202/collections/moderator.json) | [Profile](moderation-20261202/collections/reader.json) |

Some sources share a TEST token; others use different token addresses. Each profile
selects its actual token and registries. The 2 December version shares the current authority, stake registry and index;
its profiles include both registered versions. Existing stakes and listings stay
in place. The earlier sources in this table belong to separate deployments. The earlier approval stays at its
original index; it is not copied or re-reviewed merely to populate another index.

The supplied connections are local-Bee presets. Loopback URLs refer to the browser
user's device. Adapt RPC/read gateways for your own or an operator's services;
keep deployment pins and the existing-work purpose. The table identifies raw
`/bytes` and collection `/bzz` content access for the
previous persistent family; the two earlier sources use raw access. Keep the
selected mode consistent across the three websites. No upload stamp or
authorization is supplied.

This is client policy, not an on-chain shutdown. Old websites and direct contract
calls remain possible. Use a matching purpose-aware client: older builds may
reject or ignore the field. Adding a profile does not update a published website
or register an old deployment in a new authority.
