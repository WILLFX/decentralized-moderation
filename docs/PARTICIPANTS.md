# Participant guide

Open Swarm Publish, Swarm Review or Swarm Search from the
[release entry](releases/TESTNET_MVP.md). The official deployment is already
configured. You do not need a profile file or a local Bee node.

## Accounts and costs

Search needs no wallet, payment or storage setup. Publishing and moderation use
a compatible browser wallet on **Chiado, chain ID 10200**. Connecting an account
does not authorize a transaction.

The minimum moderation fee is **0.01 TEST**, and the moderator stake is **10 TEST**.
Chiado test xDAI pays transaction gas. Check the displayed amounts before signing.
The TEST faucet and network funding information are in the
[operator guide](OPERATORS.md#fund-test-accounts).

Publishing storage is separate: testnet postage uses sBZZ and test ETH on Sepolia.
Publisher offers browser-managed storage under Account, with an encrypted storage-key
backup. Keep that backup and its password; it is separate from your wallet and any
private-vote recovery file. A personal Bee connection is optional. Storage purchases
and uploads require your consent. A content reference does not guarantee permanent storage.

## Publish content

1. Start in **Editor** with a file or an existing content reference. The built-in
   uploader accepts unencrypted files up to 256 KiB. It verifies the stored bytes
   against the reference. Inspect the content before acknowledging it.
2. Supply a title, description and one to five topics. Category describes the
   work; Format describes the file. Selecting a format sets its MIME value.
   Custom format accepts an exact MIME value. Language and source are optional.
3. Choose **Review publication**. Review the description and verified guidelines,
   then complete the acknowledgements. Connect your wallet when needed.
4. If token approval is required, approve the displayed amount for the displayed
   contract. Approval alone does not pay the review fee or create a case.
5. Choose **Submit for moderation**. The app uploads and verifies the description
   before requesting payment. Cancelling the wallet does not undo that upload.
   Follow the status beside the action until the submission is confirmed.

Use **My submissions** to follow the case. A confirmed submission is not an
approval, and a preliminary outcome is not final. An unresolved case can have a
refund payable to its original submitter; withdrawing it requires a transaction.

**Save draft** downloads your authoring text. Save it before closing the tab and
use **Resume a draft** when returning. Text in the same tab can survive a reload,
but do not rely on browser storage as your only backup. Drafts do not restore wallet
authorization or verified review acknowledgements.

If payment may already have been sent, use **Check payment** or **Saved requests**
before trying again. Known transaction hashes are checked without a second payment.

For a reference created outside Publisher, choose the correct raw-file or collection
mode when inspecting it. A collection reference identifies a file manifest, not the
raw bytes. An external viewer opening successfully does not replace byte verification.

## Request removal

Choose **Request removal** in Publisher. Identify the approval contract and approved
LIST case. The target must belong to the same registry family as the submitting
contract. Review its content references and current topic ownership before paying
the fee. A removal copies the target's references; it needs no new content upload.

An approved removal removes a topic only while that topic still belongs to the
target approval. A newer approval can remain listed. The removal verdict and the
listing's current status are therefore different facts.

## Moderate content

### Find work and check eligibility

**Home** keeps **Your work** and **Open case** together. You can browse and read
public cases without connecting a wallet. Connect to check your saved obligations.
The list depends on saved records and supported contract identities; an empty list
does not prove that an account has no obligations elsewhere.

Open a case to review its question, content, description, topics and guidelines.
Permitted raster images can appear inline after their bytes are verified. Other
content uses the separate viewer link. A removal asks whether to **Remove this
listing** or **Keep this listing**.

Resolve wallet, staking and recovery prerequisites beside the case task. Staking
does not guarantee eligibility. Your uninterrupted stake period must start before
the selecting committee's seed block. Staking after selection becomes known does
not qualify you for that committee, even after selection widens to everyone.
Withdrawal and restaking establish a new period.

Selection widens every 30 minutes until the third valid commitment. That commitment
locks the threshold and leaves 15 more minutes to commit. The same stake can support
concurrent cases, but an address can vote only once in each case. Frozen accounts
cannot make new commitments or challenges; existing reveal obligations remain.

### Protect, submit and reveal a vote

1. Review the case and save your decision. Create or unlock private vote storage
   in the case's recovery step.
2. Download the encrypted recovery file, then select it so the app can verify it
   contains this exact vote. A wrong or unreadable file can be retried without
   discarding the saved decision. Keep the file and its password until settlement.
3. Submit the commitment with explicit wallet confirmation. It hides your choice
   and secret, but creates a duty to return and reveal. A submitted transaction is
   not yet a confirmed vote. Follow its status beside the action.
4. Return through **Your work** or the saved case link. Unlock or restore the exact
   vote if needed. Follow the displayed return time: reveal can open earlier while
   participation is still changing the schedule.
5. Reveal within the **30-minute reveal window**. The app checks finalized evidence
   and leaves a safety margin for inclusion before disclosing the secret. Allow time
   for the wallet and network. A late visit or closing transaction does not extend
   the window.
6. After a final or unresolved outcome, use the case's claim or settlement action.
   It releases that vote's obligation and applies its reward or freeze, if any.

A contrary vote or missing reveal adds **eight days** of frozen time. Penalties
accumulate; the stake is not confiscated. In an unresolved initial case, a revealed
vote earns no reward and no outcome-based freeze; a missing reveal still incurs a
freeze. Settling one vote does not mean all stake is withdrawable: other obligations
or freezes may remain.

### Challenges and completion

A preliminary outcome normally has a **one-hour challenge window**. An eligible
challenger who has not voted in the case makes a public vote against that outcome.
There is no separate bond or review fee, but gas and ordinary vote consequences
apply. Each case allows at most two challenges. Read the consequences before signing.

The current contracts open voting and reveal phases from their schedules. You do
not need to send closing transactions to make those windows available. Outcome
drawing, finalization, exceptional recovery and settlement still need a caller and
gas. These operations are separate from your personal duty; they remain available
under **Account → Advanced case operations**. Older contracts keep their own timing rules.

## Discover content

Open Search, enter up to five topics, one per line, and search. Results match any
entered topic; those matching more topics rank first across pages. Matching topics
are shown on each result. The app collects results in bounded batches automatically,
with progress and cancellation. Use Next and Previous to read the collected results.

Select a result to check its current listing. **Still listed**, **No longer listed**
and **Couldn't check** are different states. A failed check is not evidence of removal.
The last-check time and a retry remain available. Changing the result clears its old
verification and content link. Open content when ready; approval does not guarantee
that the storage peers can currently deliver it.

## Return after an interruption

Keep your draft, private recovery files and browser site data. Connecting the same
wallet in another browser does not recover a private vote. Storage-key backups,
vote backups and public transaction history serve different purposes.

If a wallet response is uncertain, check the saved transaction rather than sending
again. Publisher provides **Saved requests**; Moderator has transaction history in
Account and follow-up beside the case action. Supply a wallet hash only when the
app does not already have it. A receipt check never resends the transaction.

For work on an older deployment, use its original application or a supported saved
case link. Case numbers are local to a moderation contract. This release does not
move older stakes, listings, cases or refunds into the new family.

Visible pages update deadlines and transaction status, but cannot notify you after
you close them. Return in time to reveal. If current evidence cannot be verified,
refresh it before acting; historical information is not permission to sign.

Report problems through [GitHub Issues](https://github.com/WILLFX/decentralized-moderation/issues).
Include public case or transaction details, never passwords or private recovery files.
