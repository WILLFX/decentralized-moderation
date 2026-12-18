# Swarm Publish

The publisher website prepares content and metadata, reviews fees, submits listing
cases and follows their progress. It has Editor, Review & submit, My publications,
Account, and Saved requests workspaces.

Use the [participant guide](../../docs/PARTICIPANTS.md#publish-content) for the
workflow and the [release entry](../../docs/releases/TESTNET_MVP.md) for the
published build. Official configuration is bundled; [history](../../docs/PUBLISHER_HISTORY.md) explains
saved requests and archives.

## Implementation

This directory owns Publisher's Rust implementation, HTML and styles. Its modules separate
authoring, content access, setup, metadata validation, review/payment progress,
publication follow-up and public transaction recovery. Shared metadata and calldata
rules live in `swarm-core`.

A local raw-file upload is limited to 256 KiB and is verified before the form adopts
its reference. Collection mode opens a Bee collection through a separate origin.
The selected content access mode must match the reviewer/reader profiles. Drafts
preserve text, not send permission or current evidence. Approval and submission
remain separate wallet actions.

Review preparation loads and authenticates guidelines without requiring a wallet.
For a connected account it also reads the fee and balances, filling the minimum only
when the fee field is empty. The explicit approval/submission action publishes and
verifies the reviewed metadata before opening the wallet; its storage cost and public
effect are disclosed beside that action. A remembered upload is verified rather than
uploaded again. There is no separate metadata-upload command or prerequisite checklist.

Known payment receipts are checked automatically in Review and Request removal,
including an immediate check after broadcast. Removal checks stay bound to the reviewed
target. Hashless/uncertain requests retain their manual recovery path and block sends.
Approval confirmation updates allowance; it never triggers submission automatically.
While the review or removal workspace is open, the existing polling cycle also
refreshes fee and balance evidence without changing the entered amount. Failed
allowance refreshes can therefore recover without another manual prerequisite.

Pending requests retain their original context. History reconciliation uses the
actual transaction and canonical receipt before resolving a request. Archives
retain uncertain records and exact backup requirements.

Build with `bash build.sh publisher` from the repository root.
