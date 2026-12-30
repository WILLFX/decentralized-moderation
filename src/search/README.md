# Search

[How to search](../../docs/PARTICIPANTS.md#discover-content) · [Vocabulary and provenance](vocabulary/README.md)

## Ranking and pagination

Search uses one canonical snapshot of the current family's index. It scans exact topic matches first, from the highest match count to one. Ties follow query and index order. Each claim appears once, at its first matching index.

[Related discovery](discovery.rs) uses only reviewed vocabulary paths. Aliases for one concept count once. Unknown terms still match literally. Related results fill the last exact page before adding pages. Ranking never grants approval.

| Work | Bound |
| --- | --- |
| Related index counts | Groups of 24 |
| Scan | 24 candidates or 192 calls per batch, finishing the current candidate |
| Between batches | 350 ms yield |
| Cached scores and previous pages | First 48 scores and most recent 64 page cursors |
| Description loads | Two at a time |

Continue from the verified cursor until the next distinct result or exhaustion. After two automatic retries, **Retry connection** resumes verified progress in the same tab. Changed evidence blocks the snapshot. A new query cancels outstanding reads.

## Before opening

Authenticate the finalized approval, metadata reference and ordered topics. On selection, recheck current membership and origin. Clear the old link immediately when selection changes and ignore late replies. A fresh search is needed to rerank changed listings.
