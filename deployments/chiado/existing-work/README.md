# Earlier Chiado deployments

Use these profiles to finish work against the original contracts. Match the moderation address and access mode. Case numbers can repeat across deployments.

| Source | Publisher | Moderator | Reader |
| --- | --- | --- | --- |
| Earlier workflow deployment, moderation `0x7969b0941d2f41181b85211d95150c3b2501be50` | [Profile](earlier-workflow/publisher.json) | [Profile](earlier-workflow/moderator.json) | [Profile](earlier-workflow/reader.json) |
| Released MVP deployment, moderation `0x006392a3f365c3ed4b2ab39897c6de9e2346cdc8` | [Profile](released-mvp/publisher.json) | [Profile](released-mvp/moderator.json) | [Profile](released-mvp/reader.json) |
| Earlier family (4 November), moderation `0x1fc3c373bb6575e92118095746ee4dde9f653d40` · raw files | [Profile](persistent-20261104/raw/publisher.json) | [Profile](persistent-20261104/raw/moderator.json) | [Profile](persistent-20261104/raw/reader.json) |
| Same previous family · Bee files and collections | [Profile](persistent-20261104/collections/publisher.json) | [Profile](persistent-20261104/collections/moderator.json) | [Profile](persistent-20261104/collections/reader.json) |
| Earlier family (2 December), moderation `0x8e9a95205f038eef6d8e817c5b8780f8a7b7a69b` - raw files | [Profile](moderation-20261202/raw/publisher.json) | [Profile](moderation-20261202/raw/moderator.json) | [Profile](moderation-20261202/raw/reader.json) |
| Same previous version - Bee files and collections | [Profile](moderation-20261202/collections/publisher.json) | [Profile](moderation-20261202/collections/moderator.json) | [Profile](moderation-20261202/collections/reader.json) |

The 2 December profile includes two registered versions. Its authority, stake registry and index differ from the [current deployment](../deployment.json). Check the token in each profile. No balances or listings move between families.

Clients that honor `existingWork` block new fee approvals, submissions and stakes. Existing votes, case completion, refunds, withdrawals and recovery still follow the original contracts. This setting cannot shut down older applications or contracts.

Loopback presets point to the user's Bee. Match raw `/bytes` or collection `/bzz` access across clients. Preserve the deployment pins and purpose when changing connections. Only sources compiled into a client are available there.
