# Participant guide

Use the [release entry](releases/TESTNET_MVP.md) to open a website and obtain the
profile for the deployment you want. A **profile** is a JSON file that identifies
the contracts and the connections the website should use. It contains configuration,
not a wallet or a private vote.

## Connect to the intended deployment

1. Obtain the profile from the release entry or the operator you chose. Select it
   in the website's Source area. Publisher and Reader also accept public profile
   links. Review the displayed deployment and accept the profile.
2. Publisher and Moderator let you choose a compatible browser wallet. Connect the
   account you intend to use and select the profile's chain. The release uses
   **Chiado, chain ID 10200**. Reader needs no wallet.
3. Use the application's deployment check before signing. Loading a profile or
   connecting an account does not itself submit a transaction.

The supplied local-Bee profiles are an option for people using a Bee on their own
device. For a hosted or different Bee service, use the operator's profile or the
existing connection settings. A loopback address such as `127.0.0.1` refers to the
device running your browser, not to a project server.

### Fees and access

Publishers need TEST for the review fee and Chiado test xDAI for wallet transactions.
Moderators need TEST for the fixed stake and test xDAI for transactions. The release
uses a minimum review fee of **0.01 TEST** and a stake of **10 TEST**. Check the
website's current amounts before signing. An operator can supply TEST; its public
faucet contract is described in the [operator guide](OPERATORS.md#fund-test-accounts).

Content and metadata uploads need a Bee upload service and a usable postage batch.
Use an operator's service or your own connection. Postage pays for Swarm storage;
it is separate from the moderation fee. Reader and Moderator need read access,
not an upload batch.

## Publish content

1. Open **Editor** in Swarm Publish. Write a title, select the item kind (such as
   article or image), supply the file format (such as `text/plain`) and add one to
   five topics. Add a description, language or source where useful. Save a draft
   file to keep the text after closing the tab.
2. Supply content. The built-in uploader accepts an unencrypted file up to 256 KiB.
   Apply the Bee endpoint and usable batch in Source & wallet, select the file and
   upload explicitly. The website checks the returned reference and downloaded
   bytes. Use the **raw-content profiles** for this route.
3. For an existing Bee file or collection, paste its reference and select collection
   mode. A collection groups files under paths, often with a default page. Open
   its root or default page for inspection. Use the **collection-content profiles**
   for the moderator and reader that will open it. The operator guide explains
   [matching content access](OPERATORS.md#match-content-access).
4. Inspect the content and the deployment's guidelines. Choose **Review & submit**,
   correct any field errors and review the metadata. Upload that metadata through
   the applied Bee connection. Content upload, metadata upload and case submission
   are separate actions.
5. Review the fee. If spending permission is needed, approve the displayed amount
   for the displayed moderation contract. Approval does not pay the fee or submit
   a case. Submit explicitly and check the transaction receipt.

Use **My submissions** to return to submitted cases. Submission is not approval;
a preliminary outcome is not final. If a case becomes unresolved, the website can
show a refund owed to the original submitter. Withdrawing that refund is a separate
transaction. A later removal can take an approved listing out of the index.

The same tab can resume a listing after a completed metadata upload. It rechecks
the saved upload without uploading it again; reconnect and renew the content and
review acknowledgements before paying. Save a draft file before closing the tab.

Draft files keep authoring text. They do not restore wallet connection, uploaded
metadata checks or permission to send. **Saved requests** retains transaction
follow-up. See [publisher history](PUBLISHER_HISTORY.md) for backup and archive use.

## Request removal

In Publisher, choose **Request removal**. Select the approval contract from the
loaded profile and enter its approved LIST case ID. Reader's listing evidence
shows both values. The target must belong to the same persistent registry family
as the active submitting contract; separate deployments are not interchangeable.

Read the target, review its references and current topic ownership, choose the
fee and acknowledge the request. Approve the exact fee if needed, check that
receipt, then submit the removal explicitly. No content or metadata upload is
needed: the contract copies the target approval's references and topics.

Use **Saved requests** for interrupted transactions and **My submissions** to
reopen the removal case. An approved removal can leave newer approvals listed.
The case verdict and current index membership are separate facts. An unresolved
case can have a fee refund payable to its original submitter.

## Moderate content

### Stake and choose work

Open Swarm Review, accept the intended profile, connect your account and check the
deployment. In **Stake**, refresh your balance, approve the exact stake if needed,
and stake. Frozen stake cannot make new commitments or challenges; existing
commitments still need to be revealed. Unsettled votes prevent withdrawal even
when no freeze remains.

Use **Browse cases** to find work. Eligibility depends on the account, case and
current voting group; being staked does not guarantee a place in every group.
Being eligible and declining to participate creates no penalty.

In **Selected case**, read the question, content, metadata, topics and guidelines.
For a listing, decide whether it belongs in the index. For a removal, decide whether
an existing listing should be taken out. The practical choices differ: **Approve
on a removal means remove**, not approve the original content again.

For a removal, **Load and verify review documents** also reads current topic
ownership. **Refresh listing status** updates it separately during follow-up.
The panel distinguishes topics listed under the target approval, topics listed
under another approval, and topics not listed. These observations are dated to
the same chain block as the case. They do not establish which transaction removed
a topic, and they do not cancel an existing vote's reveal or settlement duties.
If ownership cannot be read, it is shown as unknown; the normal vote and recovery
checks still apply. Older sources without origin records retain their existing
review and settlement paths.

On deployments with progressive selection, case cards and **Selected case** show
eligibility and the next relevant time at the last chain read. Selection details remain available under case evidence. Selection widens
every 30 minutes until the committee receives its third valid commitment. That
commitment locks selection and leaves 15 more minutes to commit. Visible case and work screens refresh chain evidence automatically; older deployments retain their original selection rules.

### Save, commit and reveal

1. Create or unlock private vote storage in **Recovery**. Save your choice, export
   its encrypted recovery file, then select that file and verify that it covers
   the choice. Keep the file and its password. Preparing a choice sends nothing.
2. Review and commit the choice while its commit window is open. Commitment sends
   a hash that hides the choice and its random secret. It also creates an obligation
   to reveal and settle later.
3. Return through **My work**. The case shows its deadlines and the next available
   action. Reconnect and unlock or import recovery as needed. While the page is visible, it checks for phase changes; it cannot notify you after the page is closed.
4. Reveal the saved choice during the shared reveal period. The website checks
   finalized chain state and the time left for inclusion before disclosing the
   secret. Allow time for wallet confirmation and network inclusion; a timer at
   zero does not extend the contract's deadline.
5. After a final or unresolved result, settle the vote. Settlement releases its
   outstanding-vote count and pays any reward or applies frozen time. It is a
   separate transaction, not an automatic transfer.

The release's reveal period is 30 minutes. Each contrary vote or missing reveal
adds **eight days** of frozen time. Multiple freezes accumulate. On an unresolved
initial case, a moderator who revealed gets neither a reward nor an outcome-based
freeze; missing reveals still receive the freeze.

**Change choice** is available only for a choice created in the current unlocked
session that can be proved unsent. Earlier secrets are retained, and a changed
choice needs a new verified recovery backup. A missing receipt or an imported file
does not make an attempted choice editable.

### Challenges and progress

A preliminary outcome normally opens a one-hour challenge period. A challenge is
an immediate **public vote against that outcome**, from an active moderator who
has not voted in the case. It needs no separate bond or review fee, but the vote
can earn a reward or frozen time when settled. Each case permits two challenges.
Read the outcome and consequences in the action review before signing.

Deadlines do not execute transactions. Closing a phase, drawing an outcome,
finalizing a case and settling votes can require a caller to pay gas. Follow the
case's available advancement actions. If a challenge cannot produce another
outcome, the preceding outcome can stand and ordinary settlement applies. A freeze
against that fallback is a settlement consequence, not proof of misconduct.

## Discover content

Open Swarm Search, review the Reader profile and choose **Use this source**. Enter
a topic and search. The website normalizes topic text and shows the applied query.
You can also load an optional category graph supplied as a JSON file to search
related groups of topics.

Results come from the selected deployment's index. Collection progress and display
pages are separate: an incomplete collection is not proof that no more matches
exist. Use the displayed continuation or paging controls.

A result shows its authenticated description and the listing that introduced it.
Select a result to expand it and check its current listing. That refreshes membership
and metadata at a new chain block. Content opens separately, leaving your search
available. Use a profile with the content access mode chosen for that submission.

## Return after an interruption

If a wallet response is missing, check the saved request and wallet activity before
trying again. Publisher uses **Saved requests**; Moderator uses **Transactions**.
Attach the transaction hash where available and check its receipt. The websites
keep the original account, deployment and request details; they do not resend an
uncertain request automatically.

Keep browser site data, authoring files and private recovery files until their work
is complete. Changing browser origin creates a different storage area. Connecting
the same wallet elsewhere does not recover a private vote by itself.

Send feedback through [GitHub Issues](https://github.com/WILLFX/decentralized-moderation/issues).
Include public case/transaction details where relevant, not private recovery data.

## Interface shortcuts

Moderator opens on **My work**, with due actions first. **Browse cases** finds new
work; wallet, stake, recovery and transaction history are under **Account**.
The selected case keeps its next action beside the instruction. **Unlock saved
vote** returns to that case after unlocking or importing recovery. A returned
transaction hash means submitted; confirmed status comes from receipt recovery.

Publisher's **Format** selector sets the MIME value immediately. **Custom format**
accepts an exact MIME value; **Category** remains separate. Payment shows the exact
approval amount when needed, then **Submit for moderation**. Uncertain payments
must be checked before another submission. Confirmed submissions link to their
case rather than claiming a final moderation outcome.

Selecting a verified Reader result expands it and checks its current listing.
**Open content** is offered only after that check; it remains a separate user
choice. An unavailable check does not mean the listing was removed.

## Scheduled participation and advanced operations

On contracts that expose scheduled reveal timing, voting and reveal availability
follow the recorded deadlines without a separate closing transaction. A full
reveal window starts at the scheduled voting close, even if nobody opens the
website or sends a transaction then. Late closing calls do not extend it.
Schedules can change while votes are still arriving; keep My work open for
updates or return to check the live schedule. Once reveal is open, its deadline
is fixed. Older deployments can still need explicit phase advancement.

Normal case work presents voting, reveal, challenge and claim/settlement.
**Account > Advanced case operations** retains permissionless completion,
outcome draw, hash recovery and expiry controls. These operations still need
someone to send a transaction. The application never sends them in the
background, so a case can remain waiting despite a deadline passing.

Publisher loads fee information on connection and guidelines during review,
without granting spending permission or checking review acknowledgements for
you. Known payment receipts and the open submission's status are checked while
the relevant screen is visible. A submitted or approved case is not automatically
a currently listed publication. Uncertain sends still require recovery.

Reader checks current listing status when a result is opened. Content opens only
on your click after verification; it can still be unavailable at the content
service. Failed checks never make content trusted. Evidence and manual rechecks
remain in each result's disclosure. All three interfaces follow the system's
light or dark appearance without changing wallets, sources or saved work.

Background checks retain the selected case and do not change draft fields, receipt
hash inputs or case-ID inputs. A failed publication-status check labels the last
successful result as historical and disables refund readiness until a fresh check
succeeds. Changing wallet or source keeps prepared publication data, but requires
new authorization and review evidence. A moderator's acknowledgements are not
cleared by polling; if a different round or review material appears, the case
must be explicitly reviewed again before acting.

Before voting closes, the reveal opening can move earlier when participation
increases. The moderator view gives a conservative time to check back. Once the
closing deadline locks, it shows the fixed opening and reveal deadline. Older
deployments keep their original advancement rules. Routine Reader rechecks remain
beside Open content; technical diagnostics stay in the evidence disclosure.

Automatic checks prioritize the selected case and imminent known obligations.
They do not replace comprehensive verification before a transaction or reveal.
If Moderator evidence becomes stale, use **Refresh current case**; historical
review material stays visible, but review and action controls remain unavailable
until the refresh succeeds. Background interface updates yield to interaction.
Publisher checks continue while fields are focused; they do not rewrite edited
values, and control changes wait until they can be applied without disturbing input.
