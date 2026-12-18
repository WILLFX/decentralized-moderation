# Swarm Review

Home combines personal obligations and public case discovery. Reading cases needs
no wallet. Public evidence has its own type and never supplies a fictitious voter,
stake or eligibility result to the signing path. Connecting adds the real account's
verified participation state.

A case is one continuous task. New voters review the content, resolve the relevant
prerequisites, choose a decision, save verified recovery, then submit explicitly.
Returning voters see the applicable reveal, waiting, challenge or settlement step.
Irrelevant preparation controls stay out of that task. Account opens focused
maintenance dialogs, not another workspace or a shared toolbox.

Home checks saved public requests and unlocked vote records across bundled pinned
versions. Case identity includes the contract address. Opening saved work selects
that known version automatically and invalidates the previous signing context.
Unknown versions, failed reads and locked private records are reported as incomplete
coverage; local records are not a chain-wide obligation index. Checks are bounded,
cancellable and do not block wallet actions or rearrange a list during interaction.

Case URLs contain only the pinned contract address and public case number. Reload
and Back reopen verified evidence; no secret, acknowledgement or signing authority
is restored from the URL. Downloading a backup alone never proves coverage: the
selected saved file is checked by the existing vault implementation.

Normal evidence reads authenticate deployments. Reveal still runs both disclosure
guards. Operator completion calls remain explicit, attached to their case. No
navigation, background read or prerequisite sends a wallet transaction.

Use the [participant guide](../../docs/PARTICIPANTS.md#moderate-content) for
staking, private choices, reveals and follow-up. The [release entry](../../docs/releases/TESTNET_MVP.md)
contains the published build and public profiles. The [protocol](../../specs/protocol.md)
defines selection, deadlines, challenges and settlement.

## Implementation

This directory owns Moderator's Rust implementation, HTML and styles, including
case/work presentation, private-vote workflow and public request reconciliation.
`swarm-core` in `src/protocol` supplies profile, schedule, ABI and review
calculations. Navigation cannot authorize a transaction or change its reviewed
account/deployment/case context.

Private votes use an encrypted vault with user-held verified backups. The current
payload retains earlier secrets when a provably unsent choice is changed. The
active record controls commitment; revelation matches the actual mined commitment
across retained secrets. Payload version 2 adds retained records to the version-1
encrypted envelope. Older version-1 payloads remain importable; older application
builds cannot read version-2 payloads. The 512-record bound includes retained records.

The public journal stores intent digests, nonce boundaries and receipt follow-up,
not choices or salts. It uses Web Locks for cross-tab writes and keeps uncertain
requests across reloads. Reveals reserve their journal entry before the second
unchanged disclosure guard; the successful path from that guard to the wallet
performs no added journal I/O.

Challenge requests bind the reviewed round/outcome. Recovery and expiry calls bind
the reviewed target and use runtime-authenticated capabilities. Public advancement
is available separately from private-vote work.

Build with `bash build.sh moderator` from the repository root.
