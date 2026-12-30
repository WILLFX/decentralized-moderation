# Publisher

[Publish a listing](../../docs/PARTICIPANTS.md#publish-content) · [Recover an interrupted request](../../docs/PARTICIPANTS.md#return-after-an-interruption)

## What carries over

- [Content](content.rs) keeps a proposed replacement separate from the active reference. Compare exact bytes on readback. External inspection in standalone Publisher records the user's judgment, without authenticating the remote bytes.
- [Drafts](authoring.rs) preserve authoring data. A restored draft still needs inspection and current authorization. Keep the original file and encrypted storage backup separately.
- [Review](mod.rs) checks the exact public description before a payment. Uploading, approving an allowance and submitting are distinct decisions.
- [Recovery](recovery.rs) binds receipts to the account, chain, contract and operation. For removal, verify the target contract and case as well as the copied references, topics and fee.

## Saved requests

If saving a returned hash fails, keep the tab open. Export the relevant history page and retry saving. A busy lock protects another tab's write. Do not clear site data or resend to bypass it.

When active history fills, choose **Download archive backup**. Select that file, choose **Verify saved archive backup**, then **Archive verified resolved records**. A download alone changes nothing. A page export covers only that page.

Only resolved records can be archived. They remain available for duplicate checks, receipts, case follow-up and refunds. A changed receipt can reactivate a record. Treat imported status labels as unverified. Use a client that understands all stored request types.

| Limit | Records | Size |
| --- | ---: | ---: |
| Active history | 100 | 256 KiB |
| Retained history including archives | 2,000 | 4 MiB |
| One archive backup | 100 | 1 MiB |

Browser quota can be lower. Archiving frees active slots only. A different browser origin does not inherit the old journal.
