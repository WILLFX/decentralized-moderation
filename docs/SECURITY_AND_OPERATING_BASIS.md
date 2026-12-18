# Transaction and trust model

This reference explains the operating assumptions behind the contracts and clients.
Participant actions are in the [participant guide](PARTICIPANTS.md); infrastructure
configuration is in the [operator guide](OPERATORS.md).

## Deployment identity and chain reads

Bundled official configuration identifies the chain, moderation contract, registries, token,
runtime code hashes and immutable guidelines identity. Persistent-family profiles
also pin the shared authority and known moderation versions. During deployment
verification, clients compare runtime code, contract links and the contract's guidelines version/hash
with the profile pins. This does not fetch or authenticate the guidelines document.
Moderator checks document bytes when loading review material; Publisher checks
them when loading guidelines. Reader checks the contract pins without loading
the document. Participants trust the application distribution for these official identities; runtime configuration cannot replace them with a supplied profile.

Contract reads and receipts are pinned to canonical block hashes and rechecked
when an operation completes. The selected RPC supplies that chain evidence.
Canonical/finalized labels are observations from that provider, not an independent
consensus implementation inside the browser. A wallet must use the same intended
account and network as the reviewed operation.

## Private choices and disclosure

A commitment hides a choice using a random salt. The encrypted vault and recovery
file preserve both. Public request history is not a replacement for that private
backup. After reveal, the vote and salt are public on chain. A transaction removed
by reorganization cannot make already disclosed information private again.

Before disclosure the client requires finalized and latest case/schedule evidence,
wallet context, a fresh head and enough real time for inclusion. It repeats the
final disclosure check after wallet reads. Clock allowance and inclusion budget
are profile parameters, not extensions to contract deadlines. An inaccurate local
clock, stale head or delayed finality can block a reveal. Deadline inclusion still
requires timely submission and network processing.

## Interrupted signing

The clients retain the original account, deployment and operation when a wallet
request begins. A missing response is not proof that no transaction was sent.
Receipt reconciliation checks the actual sender, destination, nonce, input and
mined block. An imported history file supplies hints, not trusted confirmations.

Private choices may be changed only under the implemented proof-of-no-send rules.
Retained secrets remain available for matching a mined commitment. A replacement
or cancellation must satisfy the original request's reconciliation rules; a page
reload or unavailable receipt cannot authorize an unsafe retry.

## Timing and original hashes

Group scheduling assumes a minimum five-second timestamp step. Progressive-selection
contracts read both groups' original hashes from native or EIP-2935 history and
retain them with positive-bit commitments. Earlier deployments keep their original
seed access rules. Outcome draws use their originally armed hash, with native
history, extended history or a round-specific cache. A cached original has no
draw-age limit. Missing history does not permit a replacement sample.

An uncached outcome can expire only beyond the precise on-chain history boundary.
Initial expiry refunds the fee; challenge expiry uses the last completed outcome
and ordinary settlement. See the [protocol](../specs/protocol.md#431-original-hash-recovery-and-expiry)
for exact conditions. These rules need callers and gas; elapsed time alone performs
no recovery, settlement or payment.

## Participation and incentives

Progressive-selection contracts widen each committee's threshold every 30 minutes
until its third commitment, then lock it for the remaining 15-minute window.
Widening is derived from chain time and needs no transaction. Original seeds come
from native or EIP-2935 history and are retained by positive-bit commitments.
Quiet committees reach zero before history expiry within the protocol's stated
Chiado operating range. Outside that range an uncached, expired seed can prevent
positive-bit admission. Zero-bit admission needs no seed lookup. Earlier
deployments retain their original rules.

Selection starts from the staked-address count fixed at case opening. In the current
family, the uninterrupted stake period must start before the relevant committee seed
block, including at zero required bits. Withdrawal clears that period; restaking starts
a new one. Earlier registries do not retroactively gain this check.
One stake per address and frozen time impose costs; they do not identify a unique
person. Block-derived randomness can also be influenced by block production.

Rewards follow agreement with the final outcome. They are not a contract assessment
of a participant's honesty or correctness. Frozen-time penalties tie up stake
rather than confiscating it. Outcome completion and settlement have no separate funded keeper
reward, so someone must choose to pay their gas. Each group still needs the configured
minimum number of reveals to produce a new outcome.

## Content and storage

Metadata and guideline hash checks identify exact documents. Moderators apply the
content rules; an authenticated description is not automatically a truthful one.
External content links require another origin. A different URL path on the same
origin is insufficient to separate browser storage.

The current applications allow framed and inherited-origin pages, but reject insecure
contexts and opaque origins. They use the effective security origin rather than
`location.origin`, which can be `"null"` for `about:srcdoc`. External content links
must have a different origin. Permitted raster images may be shown inline after
their bytes are verified against the case's content reference.

Allowing a frame does not isolate it from an unsandboxed same-origin parent.
The viewer and other code executing at that origin remain within the application's
trust boundary. CSP and `noopener` do not separate same-origin browser storage.
Hosts must not treat different paths as isolation from arbitrary active content.

Moving to a different origin does not move browser storage. Use an encrypted
recovery export and its password through the normal import path, and keep the
original site data until its work is complete. Swarm references identify immutable
builds; publishing a new collection does not change an older collection's behavior.


Swarm storage depends on postage and service availability. An approved listing
neither renews storage nor removes dangerous bytes from the network. Readers check
current index membership before opening content; that is a time-specific observation.
