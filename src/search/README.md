# Swarm Search

Open the app, enter topics, select a result and open its content. The official
source is supplied with the application. No wallet or Bee setup is required.

Enter up to five topics, one per line. Search ranks literal matches first.
Each verified listing appears in rank order while up to two descriptions
load independently. Search checks related topics after the last exact match.
Related cards follow all exact matches and fill free space on the last exact
page. Both groups use the same pagination. Unknown terms still work literally.
Search embeds the reviewed vocabulary in the application. Only its explicit
paths and topic spellings can expand a query. Aliases of one concept count
once for related ranking, and each card names the supporting listed topic.

Each group ranks across pages at one canonical block. Scan from the highest
possible match count down to one, exhausting each level before returning lower
scores. Ties follow requested-topic and index order. Each claim appears once, from
its first matching topic index. Topic overlap is authenticated on-chain, not
inferred from descriptive text. This can reread indexes up to five times, but uses
bounded memory rather than an accumulated result corpus.

Related discovery considers every distinct approved expression, counting
indexes sequentially in groups of 24. Both groups use one ordered scan.
Next appears only when a distinct listing for the next page is verified.
Changing pages keeps the current page in place until its replacement is ready.
Each batch reads up to 24 candidates and pauses after 192 contract calls,
finishing the current candidate first. A 350 ms yield separates batches.
Search retains unused page keys and continues at the verified cursor until
it finds the next result or exhausts every rank. A failed transport read gets
two automatic retries. If the connection stays down during discovery,
Retry connection continues from the last verified batch in this tab.
Changed source evidence blocks the snapshot. A cancelled or incomplete scan
is marked as partial. The first 48 candidate scores can be reused in this snapshot.
Opening a card always obtains new evidence. Editing the query invalidates
both the foreground and background reads. Related cards append without
replacing existing cards, their focus or their verification state.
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
