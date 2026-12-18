# Swarm Search

Open the app, enter topics, select a result and open its content. The official
source is supplied with the application. No wallet or Bee setup is required.

Enter up to five topics, one per line, and search. Results match any entered topic
and show which topics matched. There is no matching-mode selector or category file.

Ranking is global across pages at one canonical block: scan from the highest
possible match count down to one, exhausting each level before returning lower
scores. Ties follow requested-topic and index order. Each claim appears once, from
its first matching topic index. Topic overlap is authenticated on-chain, not
inferred from descriptive text. This can reread indexes up to five times, but uses
bounded memory rather than an accumulated result corpus.

Collection continues automatically in sequential batches of at most 24 candidates
until six results are ready or the search is exhausted. Progress shows the match
level and scanned entries. Cancel stops collection; each completed batch retains
its canonical checkpoint, so Resume search continues after cancellation or failure.
Failed or cancelled batches cannot advance that checkpoint. Result controls are
mounted after collection or explicit interruption, not rebuilt during each batch.
Previous-page cursors are retained for the most recent 64 pages. Ranking and match labels describe the search snapshot;
a fresh search is required to rank changed listings again.
Each listing's origin
must bind to an authenticated, finalized approval in the official persistent
registry family. Metadata must match its Swarm reference and ordered topic keys.

Selecting a result automatically checks current membership and provenance again.
The content link appears only after verification, alongside the check time and a
refresh action. Changing selection cancels the previous check and removes its
link. Late responses cannot restore it. Content opens on a separate origin with
no opener or referrer; a collection route remains available for collection content.

The shared protocol helpers also support approval checks in Publisher and Moderator.
Their historical-case recovery is independent of Reader's current-index search.
Separate historical indexes and arbitrary deployment profiles are not searched.

Build with `bash build.sh search` from the repository root.
