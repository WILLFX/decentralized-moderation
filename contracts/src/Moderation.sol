// SPDX-License-Identifier: MIT
pragma solidity ^0.8.28;

import {ModerationAuthority, moderationRulesHash} from "./ModerationAuthority.sol";

import {IERC20} from "forge-std/interfaces/IERC20.sol";
import {SafeTransferLib} from "solady/utils/SafeTransferLib.sol";
import {ReentrancyGuard} from "solady/utils/ReentrancyGuard.sol";

/// @notice Moderator custody. Stake and frozen time; there is no bond.
interface IStakeRegistry {
    function isActive(address a) external view returns (bool);
    function isFrozen(address a) external view returns (bool);
    function stakedCount() external view returns (uint256);
    function stakePeriodVersion() external view returns (uint8);
    function stakeStartedAtBlock(address a) external view returns (uint256);
    function authority() external view returns (address);
    function noteCommit(uint256 id, address voter) external;
    function settle(uint256 id, address voter) external;
}

interface IIndexRegistry {
    function authority() external view returns (address);
    function applyOutcome(uint256 id) external;
}

/// @title Moderation
/// @notice The case state machine of `specs/protocol.md`.
///
/// The lifecycle, §4:
///
///     submit
///       │  R_A = original future block hash for this round
///       ├── committee A commits      closes 15 min after the 3rd commit
///       │  R_B = scheduled future hash, retained without rerolls
///       ├── committee B commits      closes 15 min after the 3rd commit
///       ├── A and B reveal together  30 min
///       ├── 3 tickets on the combined tally -> PRELIMINARY OUTCOME (published)
///       └── 1 hour challenge window
///             challenged? -> committees C and D on the same pattern, tickets
///             drawn AFRESH over the whole pool. At most two challenges.
///
/// Two properties carry the design and are worth naming where they live:
///
/// **Committee B's target is scheduled before its hash exists.** Pair opening
/// sets a fallback; the third valid A commitment can revise it once. Under the
/// five-second minimum timestamp-step assumption, its hash arrives after A closes.
/// Positive-bit B commitments retain that exact hash for the rest of the round.
///
/// **Neither committee sees the other's votes.** Both reveal in the same phase
/// (`Phase.REVEAL`), so B commits with no tally to follow. Payment is for
/// coherence with the outcome, so a visible tally would make following it more
/// profitable than judging.
contract Moderation is ReentrancyGuard {
    using SafeTransferLib for address;

    // ---------------------------------------------------------------- types

    enum Phase {
        NONE,
        COMMIT_A,
        COMMIT_B,
        REVEAL,
        CHALLENGE,
        FINALIZED,
        UNRESOLVED
    }

    enum Outcome {
        NONE,
        APPROVE,
        REJECT
    }

    struct Case {
        // --- identity
        bytes32 contentHash;
        bytes32 metaHash;
        bytes32 claimKey;
        address submitter;
        uint8 topicCount;
        uint8 actionType; // 0 = LIST, 1 = REMOVE (§8)
        uint256 targetCaseId; // the listing a removal targets; 0 for a listing
        // --- lifecycle
        uint8 phase;
        uint8 challenges; // 0..MAX_CHALLENGES
        uint40 phaseDeadline;
        uint40 finalizedAt;
        // --- committee seeds: TWO per round (§4.1)
        uint40 seedBlockA;
        uint40 seedBlockB;
        uint40 outcomeSeedBlock; // armed when REVEAL closes; fresh each round
        uint8 eligBits; // N-4, pinned at submission from the staked count
        // --- per-committee counts, current round only. Kept APART because §4.4's
        // floor is per committee: a combined count cannot tell 6-and-0 from 3-and-3.
        uint32 commitsA;
        uint32 commitsB;
        uint32 revealsA;
        uint32 revealsB;
        // --- pooled across every round, never reset (§5)
        uint32 pooledApprove;
        uint32 pooledReject;
        // --- outcome
        uint8 preliminary; // published at each draw
        uint8 ticketsApprove; // of 3, at the latest draw
        bool everChallenged; // §7: a volunteered objection is on record
        uint128 pot;
    }

    struct Vote {
        bytes32 commitment;
        uint8 committee; // 1 = A, 2 = B
        uint8 round; // the challenge round it was cast in
        uint8 revealed; // Outcome
        bool settled;
    }

    struct PairSchedule {
        uint40 deadlineA;
        uint40 deadlineB;
        bytes32 entropyB;
        bool revised;
    }

    // ------------------------------------------------------------ constants

    bytes32 internal constant ELIGIBILITY_DOMAIN = keccak256("eligibility");
    bytes32 internal constant OUTCOME_DOMAIN = keccak256("outcome");
    bytes32 internal constant COMMIT_DOMAIN = keccak256("commit");

    uint8 public constant ACTION_LIST = 0;
    uint8 public constant ACTION_REMOVE = 1;

    uint8 public constant MAX_CHALLENGES = 2;
    uint256 public constant MAX_TOPICS = 5;
    // Transaction work bound only; neither case participation nor concurrency is capped.
    uint256 public constant MAX_SETTLEMENT_BATCH = 32;

    /// @dev Retained public constant for older clients. Eligibility uses the
    ///      original opcode/history hash and a persistent round cache.
    uint256 public constant BLOCKHASH_HORIZON = 250;
    address public constant BLOCK_HISTORY = 0x0000F90827F1C53a10cb7A02335B175320002935;
    uint256 public constant BLOCK_HISTORY_WINDOW = 8191;
    uint256 public constant MIN_BLOCK_SECONDS = 5;

    // ------------------------------------------------------------ immutables

    ModerationAuthority public immutable authority;
    bytes32 public immutable rulesHash;
    mapping(uint256 => address) public removalTargetModeration;
    event CrossVersionRemovalSubmitted(
        uint256 indexed caseId, address indexed targetModeration, uint256 indexed targetCaseId
    );
    error ConfigurationMismatch();

    IERC20 public immutable token;
    IStakeRegistry public immutable stakes;
    IIndexRegistry public immutable index;

    uint256 public immutable commitWindow; // 15 min, from the 3rd commit
    uint256 public immutable revealWindow; // 30 min
    uint256 public immutable challengeWindow; // 1 hour
    uint256 public immutable maxWaitForThird; // 30 minutes per eligibility tier
    uint256 public immutable freezePerLoss; // §2

    /// @dev Per-committee minimum counted on revealed votes, not commitments.
    ///      Commitments alone do not expose a choice for the outcome draw.
    uint256 public immutable minRevealsPerCommittee;
    uint256 public immutable seedLag;
    uint256 public immutable feeMin;

    /// @dev Immutable guideline version and keccak-256 of MODERATION_GUIDELINES.md.
    ///      Every case in this contract uses the same text. A guideline revision
    ///      requires a new deployment; case records retain their original identity.
    uint32 public immutable guidelinesVersion;
    bytes32 public immutable guidelinesHash;

    // ---------------------------------------------------------------- state

    uint256 public nextCaseId = 1;
    mapping(uint256 => Case) internal cases;
    mapping(uint256 => PairSchedule) internal pairSchedules;

    mapping(uint256 => bytes32[MAX_TOPICS]) internal caseTopics;
    mapping(uint256 => mapping(address => Vote)) internal votes;
    // Same storage slot/type as the former public refundOwed mapping. The getter
    // below retains its ABI and also reports refunds already due by schedule.
    mapping(uint256 => uint256) private refundCredits;
    // Round-scoped original hashes survive all history windows. Never accept a caller hash.
    mapping(uint256 => mapping(uint8 => bytes32)) internal outcomeHashes;
    mapping(uint256 => bool) public outcomeExpired;

    // Appended state: existing case, vote and pair-schedule layouts stay unchanged.
    struct EligibilityClock {
        uint40 openedAtA;
        bytes32 entropyA;
    }
    mapping(uint256 => EligibilityClock) internal eligibilityClocks;

    /// @dev A listing may have at most one removal case open at a time, and a
    ///      listing already removed cannot be removed again.
    function openRemovalOf(uint256 id) external view returns (uint256) {
        (, uint256 removalId) = authority.openRemoval(authority.targetKey(address(this), id));
        return removalId;
    }
    function removed(uint256 id) external view returns (bool) {
        return authority.removed(authority.targetKey(address(this), id));
    }

    // --------------------------------------------------------------- events

    event Submitted(uint256 indexed caseId, address indexed submitter, bytes32 claimKey);
    event RemovalSubmitted(uint256 indexed caseId, uint256 indexed targetCaseId, address indexed by);
    event Removed(uint256 indexed targetCaseId, uint256 indexed removalCaseId);
    event Committed(uint256 indexed caseId, address indexed m, uint8 committee, uint8 round);
    event Revealed(uint256 indexed caseId, address indexed m, uint8 vote);
    event PhaseChanged(uint256 indexed caseId, uint8 from, uint8 to);
    event PreliminaryOutcome(uint256 indexed caseId, uint8 outcome, uint8 ticketsApprove, uint8 round);
    event Challenged(uint256 indexed caseId, address indexed by, uint8 against);
    event Finalized(uint256 indexed caseId, uint8 outcome);
    event Unresolved(uint256 indexed caseId);
    event PairScheduled(uint256 indexed caseId, uint8 indexed round, uint256 targetB, uint256 deadlineA, uint256 deadlineB);
    event Claimed(uint256 indexed caseId, address indexed m, uint256 paid, bool frozen);
    event OutcomeDrawArmed(uint256 indexed caseId, uint8 indexed round, uint256 targetBlock, uint256 recoverUntil);
    event OutcomeHashCached(uint256 indexed caseId, uint8 indexed round, uint256 targetBlock, bytes32 originalHash);
    event OutcomeDrawExpired(uint256 indexed caseId, uint8 indexed round, uint256 targetBlock, uint8 fallbackOutcome, uint8 terminalPhase);

    // --------------------------------------------------------------- errors

    error BadPhase();
    error CommitRoundRequired();
    error CommitRoundChanged();
    error TooEarly();
    error TooLate();
    error NotEligible();
    error StakePeriodNotEstablished();
    error UnsupportedStakeRegistry();
    error AlreadyVoted();
    error NoCommitment();
    error BadReveal();
    error SeedUnavailable();
    error NothingToClaim();
    error BadSettlementBatch();
    error BadOutcome();
    error BadTopics();
    error FeeTooLow();
    error ChallengeExhausted();
    error ChallengeIntentRequired();
    error ChallengeIntentChanged();
    error NotARemovableListing();
    error BadFloor();
    error FeeTooLarge();
    error BadGuidelines();
    error BadSchedule();
    error OutcomeRecoverable();
    error OutcomeIntentChanged();

    /// @dev Named constructor settings avoid positional mix-ups between amounts
    ///      and durations with the same type.
    struct Config {
        address token;
        address stakes;
        address index;
        uint256 commitWindow;
        uint256 revealWindow;
        uint256 challengeWindow;
        uint256 maxWaitForThird;
        uint256 freezePerLoss;
        uint256 seedLag;
        uint256 feeMin;
        uint256 minRevealsPerCommittee;
        uint32 guidelinesVersion;
        bytes32 guidelinesHash;
    }

    constructor(Config memory cfg, ModerationAuthority authority_) {
        if (cfg.seedLag == 0 || cfg.commitWindow != 15 minutes || cfg.maxWaitForThird != 30 minutes) revert BadSchedule();
        token = IERC20(cfg.token);
        stakes = IStakeRegistry(cfg.stakes);
        // A logic-only replacement against an old registry must fail closed.
        if (stakes.stakePeriodVersion() != 1) revert UnsupportedStakeRegistry();
        index = IIndexRegistry(cfg.index);
        commitWindow = cfg.commitWindow;
        revealWindow = cfg.revealWindow;
        challengeWindow = cfg.challengeWindow;
        maxWaitForThird = cfg.maxWaitForThird;
        freezePerLoss = cfg.freezePerLoss;
        seedLag = cfg.seedLag;
        feeMin = cfg.feeMin;

        // A floor of 0 is not "the floor turned off", it is a footgun: with no
        // floor, a case that nobody revealed reaches `_decide` with an empty
        // tally, which resolves REJECT and pays nobody instead of refunding the
        // publisher for a judgment that never happened. `k = 1` is the weakest
        // meaningful setting and is already strictly stronger than the combined
        // "any reveal at all" check this replaced, because it demands one in EACH
        // committee.
        if (cfg.minRevealsPerCommittee == 0) revert BadFloor();
        minRevealsPerCommittee = cfg.minRevealsPerCommittee;

        // Both are rejected at zero rather than defaulted. A zero hash would pin the
        // cases of this deployment to no document at all, which is the state this
        // exists to end; a zero version gives a reader no way to say which revision
        // they are looking at.
        if (cfg.guidelinesVersion == 0 || cfg.guidelinesHash == bytes32(0)) revert BadGuidelines();
        guidelinesVersion = cfg.guidelinesVersion;
        guidelinesHash = cfg.guidelinesHash;
        authority = authority_;
        rulesHash = moderationRulesHash(cfg);
        if (cfg.token != authority_.token() || stakes.authority() != address(authority_)
            || index.authority() != address(authority_)) revert ConfigurationMismatch();
    }

    // ------------------------------------------------------------- submit

    function submit(bytes32 contentHash, bytes32 metaHash, bytes32[] calldata topics, uint256 fee)
        external
        nonReentrant
        returns (uint256 caseId)
    {
        if (topics.length == 0 || topics.length > MAX_TOPICS) revert BadTopics();
        for (uint256 i; i < topics.length; ++i) {
            if (topics[i] == bytes32(0)) revert BadTopics();
        }
        if (fee < feeMin) revert FeeTooLow();

        caseId = nextCaseId++;
        Case storage c = cases[caseId];

        c.contentHash = contentHash;
        c.metaHash = metaHash;
        c.claimKey = keccak256(abi.encode(contentHash, metaHash));
        c.submitter = msg.sender;
        c.topicCount = uint8(topics.length);
        for (uint256 i; i < topics.length; ++i) {
            caseTopics[caseId][i] = topics[i];
        }

        _open(caseId, fee);
        emit Submitted(caseId, msg.sender, c.claimKey);
    }

    /// @dev §8 — a removal targets an entry already listed and runs through the
    ///      same engine: same committees, same staging, same tickets, same
    ///      challenge. **Approve means remove.**
    ///
    ///      It references the listing's case rather than re-supplying its hashes
    ///      and topics, so the two cannot disagree about what is being removed —
    ///      a removal naming its own topic list could remove an entry from one
    ///      topic and leave it under another.
    function submitRemoval(uint256 targetId, uint256 fee) external nonReentrant returns (uint256 id) {
        return _submitRemoval(address(this), targetId, fee);
    }

    function submitRemoval(address target, uint256 targetId, uint256 fee) external nonReentrant returns (uint256 id) {
        return _submitRemoval(target, targetId, fee);
    }

    function _submitRemoval(address target, uint256 targetId, uint256 fee) internal returns (uint256 id) {
        if (fee < feeMin) revert FeeTooLow();
        authority.requireCase(target, targetId, false);
        Moderation.Case memory t = Moderation(target).caseInfo(targetId);
        if (t.phase != uint8(Phase.FINALIZED) || t.actionType != ACTION_LIST || t.preliminary != uint8(Outcome.APPROVE))
        {
            revert NotARemovableListing();
        }
        id = nextCaseId++;
        Case storage c = cases[id];
        c.contentHash = t.contentHash;
        c.metaHash = t.metaHash;
        c.claimKey = t.claimKey;
        c.submitter = msg.sender;
        c.topicCount = t.topicCount;
        c.actionType = ACTION_REMOVE;
        c.targetCaseId = targetId;
        removalTargetModeration[id] = target;
        caseTopics[id] = Moderation(target).topicsOf(targetId);
        _open(id, fee);
        emit RemovalSubmitted(id, targetId, msg.sender);
        emit CrossVersionRemovalSubmitted(id, target, targetId);
    }

    function _open(uint256 caseId, uint256 fee) internal {
        Case storage c = cases[caseId];

        // `pot` is a uint128 and `fee` is not, so an unchecked cast would credit a
        // truncated pot while `safeTransferFrom` below moved the full amount — the
        // submitter's loss, silently. No plausible token reaches this, but the token
        // is a constructor argument and the cast is the only thing standing between
        // that choice and a silent one.
        if (fee > type(uint128).max) revert FeeTooLarge();
        c.pot = uint128(fee);
        c.eligBits = _eligBits();
        c.phase = uint8(Phase.COMMIT_A);
        emit PhaseChanged(caseId, uint8(Phase.NONE), uint8(Phase.COMMIT_A));
        c.seedBlockA = uint40(block.number + seedLag);
        _schedulePair(caseId);
        address(token).safeTransferFrom(msg.sender, address(this), fee);
        authority.registerCase(caseId, removalTargetModeration[caseId], c.targetCaseId);
    }

    function _schedulePair(uint256 caseId) internal {
        Case storage c = cases[caseId];
        uint256 wait = _committeeWait(c);
        uint256 deadlineA = block.timestamp + wait;
        uint256 deadlineB = deadlineA + wait;
        if (deadlineB > type(uint40).max) revert BadSchedule();
        _revealDeadline(deadlineB);
        uint256 target = _futureTarget(wait);
        eligibilityClocks[caseId] = EligibilityClock(uint40(block.timestamp), bytes32(0));
        pairSchedules[caseId] = PairSchedule(uint40(deadlineA), uint40(deadlineB), bytes32(0), false);
        c.seedBlockB = uint40(target);
        c.phaseDeadline = uint40(deadlineA);
        emit PairScheduled(caseId, c.challenges, target, deadlineA, deadlineB);
    }

    function _committeeWait(Case storage c) internal view returns (uint256) {
        // Include a complete interval at zero, even when the initial threshold is zero.
        return (uint256(c.eligBits) + 1) * maxWaitForThird;
    }

    function _futureTarget(uint256 window) internal view returns (uint256 target) {
        target = block.number + window / MIN_BLOCK_SECONDS
            + (window % MIN_BLOCK_SECONDS == 0 ? 0 : 1) + seedLag;
        if (target > type(uint40).max) {
            revert BadSchedule();
        }
    }

    /// @dev Pin N-4 from the total STAKED count at submission. Commit rejects
    ///      frozen callers separately. Challenges retain the original starting threshold,
    ///      even if moderators later stake, leave, freeze or thaw.
    function _eligBits() internal view returns (uint8) {
        uint256 n = stakes.stakedCount();
        uint8 bits;
        while (n > 1) {
            n >>= 1;
            ++bits;
        }
        // Populations below 32 retain a zero-bit eligibility threshold.
        return bits > 4 ? bits - 4 : 0;
    }

    // ------------------------------------------------------------- voting

    /// @dev One vote per case, not per committee. A moderator eligible for both
    ///      committees of a round votes in whichever they reach first.
    ///      Declining A does not consume that vote: an otherwise eligible
    ///      moderator can still join B.
    function commitIntentVersion() external pure returns (uint8) {
        return 1;
    }

    /// @dev Reject the legacy selector, including transactions prepared before a round changed.
    function commit(uint256, bytes32) external pure {
        revert CommitRoundRequired();
    }

    function commit(uint256 caseId, uint8 expectedRound, bytes32 h) external {
        Case storage c = cases[caseId];
        if (expectedRound != c.challenges) revert CommitRoundChanged();
        uint8 committee = _currentCommittee(caseId);
        if (committee == 0) revert BadPhase();
        if (h == bytes32(0)) revert NoCommitment();
        PairSchedule storage schedule = pairSchedules[caseId];
        if (block.timestamp >= (committee == 1 ? schedule.deadlineA : schedule.deadlineB)) revert TooLate();
        if (!stakes.isActive(msg.sender) || stakes.isFrozen(msg.sender)) revert NotEligible();
        if (votes[caseId][msg.sender].commitment != bytes32(0)) revert AlreadyVoted();
        if (!_stakeEstablished(caseId, msg.sender, committee)) revert StakePeriodNotEstablished();
        // Zero bits widens selection, never the stake-period cutoff.
        // B still opens only after A closes; positive thresholds use its future seed.
        bytes32 entropy = _requiredBits(caseId, committee) == 0
            ? bytes32(0) : _eligibilitySeed(caseId, committee);
        if (!_matchesEligibility(caseId, msg.sender, committee, entropy)) revert NotEligible();

        votes[caseId][msg.sender] =
            Vote({commitment: h, committee: committee, round: c.challenges, revealed: 0, settled: false});

        stakes.noteCommit(caseId, msg.sender);

        uint32 n;
        if (committee == 1) {
            if (entropy != bytes32(0)) eligibilityClocks[caseId].entropyA = entropy;
            n = ++c.commitsA;
            if (n == 3) {
                if (schedule.revised || block.number >= c.seedBlockB || schedule.entropyB != bytes32(0)) {
                    revert SeedUnavailable();
                }
                uint256 target = _futureTarget(commitWindow);
                schedule.deadlineA = uint40(block.timestamp + commitWindow);
                uint256 deadlineB = block.timestamp + commitWindow + _committeeWait(c);
                if (deadlineB > type(uint40).max) revert BadSchedule();
                _revealDeadline(deadlineB);
                schedule.deadlineB = uint40(deadlineB);
                schedule.revised = true;
                c.seedBlockB = uint40(target);
                c.phaseDeadline = schedule.deadlineA;
                emit PairScheduled(caseId, c.challenges, target, schedule.deadlineA, schedule.deadlineB);
            }
        } else {
            if (c.phase == uint8(Phase.COMMIT_A)) {
                c.phase = uint8(Phase.COMMIT_B);
                emit PhaseChanged(caseId, uint8(Phase.COMMIT_A), uint8(Phase.COMMIT_B));
            }
            if (entropy != bytes32(0)) schedule.entropyB = entropy;
            n = ++c.commitsB;
            if (n == 3) {
                uint256 deadline = block.timestamp + commitWindow;
                if (deadline > type(uint40).max) revert BadSchedule();
                _revealDeadline(deadline);
                schedule.deadlineB = uint40(deadline);
            }
            c.phaseDeadline = schedule.deadlineB;
        }

        emit Committed(caseId, msg.sender, committee, c.challenges);
    }

    function reveal(uint256 caseId, uint8 v, bytes32 salt) external {
        _syncScheduledPhase(caseId);
        Case storage c = cases[caseId];
        if (c.phase != uint8(Phase.REVEAL)) revert BadPhase();
        if (block.timestamp >= c.phaseDeadline) revert TooLate();
        if (v != uint8(Outcome.APPROVE) && v != uint8(Outcome.REJECT)) revert BadOutcome();

        Vote storage vt = votes[caseId][msg.sender];
        if (vt.commitment == bytes32(0)) revert NoCommitment();
        if (vt.revealed != 0) revert AlreadyVoted();
        if (vt.round != c.challenges) revert BadPhase();
        if (vt.commitment != commitHash(caseId, vt.round, msg.sender, v, salt)) revert BadReveal();

        vt.revealed = v;
        if (vt.committee == 1) ++c.revealsA;
        else ++c.revealsB;

        if (v == uint8(Outcome.APPROVE)) ++c.pooledApprove;
        else ++c.pooledReject;

        emit Revealed(caseId, msg.sender, v);
    }

    function commitHash(uint256 caseId, uint8 round, address m, uint8 v, bytes32 salt)
        public
        view
        returns (bytes32)
    {
        return keccak256(abi.encode(COMMIT_DOMAIN, block.chainid, address(this), caseId, round, m, v, salt));
    }

    // ------------------------------------------------------- phase advance

    /// @notice Optional synchronization for older integrations. Participation
    /// does not require either closing call on this implementation.
    function closeCommitA(uint256 caseId) external {
        Case storage c = cases[caseId];
        if (c.phase != uint8(Phase.COMMIT_A)) revert BadPhase();
        if (block.timestamp < pairSchedules[caseId].deadlineA) revert TooEarly();
        _syncScheduledPhase(caseId);
    }

    function closeCommitB(uint256 caseId) external {
        Case storage c = cases[caseId];
        if (c.phase != uint8(Phase.COMMIT_A) && c.phase != uint8(Phase.COMMIT_B)) revert BadPhase();
        (uint8 phase,) = _effectivePhase(caseId);
        if (phase == uint8(Phase.COMMIT_A) || phase == uint8(Phase.COMMIT_B)) revert TooEarly();
        _syncScheduledPhase(caseId);
    }

    function initialCommitteeRevealFloor() external view returns (uint256) {
        return minRevealsPerCommittee;
    }

    /// @notice Read-only timing capability. The schedule can shorten when a third
    /// commitment arrives; the closing time of a locked committee cannot extend.
    function revealScheduleOf(uint256 caseId) external view returns (uint8 version, uint40 opensAt, uint40 deadline) {
        Case storage c = cases[caseId];
        if (c.phase == uint8(Phase.NONE)) revert BadPhase();
        if (c.challenges == 0 && c.commitsA == 0 && block.timestamp >= pairSchedules[caseId].deadlineA) {
            return (1, 0, 0);
        }
        opensAt = c.challenges == 0 && c.commitsA < minRevealsPerCommittee
            ? pairSchedules[caseId].deadlineA : pairSchedules[caseId].deadlineB;
        return (1, opensAt, _revealDeadline(opensAt));
    }

    function _revealDeadline(uint256 opensAt) internal view returns (uint40) {
        uint256 end = opensAt + revealWindow;
        if (end > type(uint40).max) revert BadSchedule();
        return uint40(end);
    }

    function _initialABelowFloor(uint256 caseId) internal view returns (bool) {
        Case storage c = cases[caseId];
        return c.challenges == 0 && c.commitsA < minRevealsPerCommittee
            && block.timestamp >= pairSchedules[caseId].deadlineA;
    }

    // One timing rule serves reads and writes. REVEAL remains the effective phase
    // after its deadline until closeReveal performs the outcome/fallback work.
    function _effectivePhase(uint256 caseId) internal view returns (uint8 phase, uint40 deadline) {
        Case storage c = cases[caseId];
        if (c.phase != uint8(Phase.COMMIT_A) && c.phase != uint8(Phase.COMMIT_B)) {
            return (c.phase, c.phaseDeadline);
        }
        PairSchedule storage p = pairSchedules[caseId];
        if (block.timestamp < p.deadlineA) return (uint8(Phase.COMMIT_A), p.deadlineA);
        if (c.challenges == 0 && c.commitsA < minRevealsPerCommittee) {
            if (c.commitsA == 0) return (uint8(Phase.UNRESOLVED), p.deadlineA);
            return (uint8(Phase.REVEAL), _revealDeadline(p.deadlineA));
        }
        if (block.timestamp < p.deadlineB) return (uint8(Phase.COMMIT_B), p.deadlineB);
        return (uint8(Phase.REVEAL), _revealDeadline(p.deadlineB));
    }

    // Materialize only the derived phase. Never base a reveal deadline on the
    // advancing caller's timestamp. Returns true only for new zero-A completion.
    function _syncScheduledPhase(uint256 caseId) internal returns (bool) {
        Case storage c = cases[caseId];
        (uint8 phase, uint40 deadline) = _effectivePhase(caseId);
        if (phase == c.phase) return false;
        if (phase == uint8(Phase.UNRESOLVED)) {
            _toUnresolved(caseId);
            return true;
        }
        uint8 previousPhase = c.phase;
        c.phase = phase;
        c.phaseDeadline = deadline;
        emit PhaseChanged(caseId, previousPhase, phase);
        return false;
    }

    /// @dev The outcome seed is armed at reveal close and consumed by `draw`, so
    ///      the tally is frozen before the randomness that resolves it exists —
    ///      and a fresh height is armed for every round, because §5 draws afresh.
    ///
    ///      This is also where §4.4's per-committee minimum is enforced, because
    ///      this is the first moment both committees' REVEALED counts are final.
    ///      `revealsA` and `revealsB` are per-round: `challenge` resets them, so
    ///      each round must field its own two committees rather than inheriting
    ///      the first round's.
    ///
    ///      **What a failed floor means depends on whether anything was decided
    ///      yet, and the two cases are not symmetric.** On the first round no
    ///      outcome exists, so the case is UNRESOLVED and the fee is refunded —
    ///      the publisher paid for a judgment that never happened. On a challenge
    ///      round a preliminary outcome already stands, and voiding the case would
    ///      hand any challenger a way to destroy a decided case by challenging and
    ///      then bringing nobody. So the standing outcome finalizes instead: the
    ///      challenge bought two committees, they did not materialise, and the
    ///      challenge failed to produce evidence.
    ///
    ///      The challenger is not let off. Their vote was opposite the outcome
    ///      that now finalizes, so `claim` settles them as incoherent and freezes
    ///      them — a vote that changed nothing and still cost the ordinary
    ///      liability. This fallback settlement does not establish who caused
    ///      the round to fail.
    function closeReveal(uint256 caseId) external {
        if (_syncScheduledPhase(caseId)) return;
        Case storage c = cases[caseId];
        if (c.phase != uint8(Phase.REVEAL)) revert BadPhase();
        // Keep the first target even after its hash is known or expired.
        // `challenge` clears it when opening the next round.
        if (c.outcomeSeedBlock != 0) revert BadPhase();
        if (block.timestamp < c.phaseDeadline) revert TooEarly();

        uint256 k = minRevealsPerCommittee;
        if (c.revealsA < k || c.revealsB < k) {
            if (c.challenges == 0) return _toUnresolved(caseId);
            return _finalize(caseId);
        }

        c.outcomeSeedBlock = uint40(block.number + seedLag);
        emit OutcomeDrawArmed(caseId, c.challenges, c.outcomeSeedBlock,
            uint256(c.outcomeSeedBlock) + BLOCK_HISTORY_WINDOW);
    }

    /// @notice Capability/data for a runtime-authenticated client. No external history read.
    function outcomeRecoveryOf(uint256 caseId) external view returns
        (uint8 version, bytes32 originalHash, uint256 recoverUntil, bool expired)
    {
        Case storage c = cases[caseId];
        return (1, outcomeHashes[caseId][c.challenges],
            c.outcomeSeedBlock == 0 ? 0 : uint256(c.outcomeSeedBlock) + BLOCK_HISTORY_WINDOW,
            outcomeExpired[caseId]);
    }

    /// @dev Only the target chosen by closeReveal is recoverable. Opcode first,
    /// then the chain's EIP-2935 history. A missing/reverting/malformed read is
    /// unavailable evidence, never permission to terminate early.
    function _originalOutcomeHash(uint256 caseId) internal view returns (bytes32 value) {
        Case storage c = cases[caseId];
        value = outcomeHashes[caseId][c.challenges];
        if (value != bytes32(0)) return value;
        uint256 target = c.outcomeSeedBlock;
        if (target == 0 || block.number <= target) revert TooEarly();
        if (block.number - target <= 256) value = blockhash(target);
        if (value == bytes32(0)) value = _historyB(target);
    }

    /// @notice Preserve the original hash without drawing or moving funds.
    function cacheOutcome(uint256 caseId) external {
        Case storage c = cases[caseId];
        if (c.phase != uint8(Phase.REVEAL)) revert BadPhase();
        bytes32 value = _originalOutcomeHash(caseId);
        if (outcomeHashes[caseId][c.challenges] == bytes32(0)) {
            outcomeHashes[caseId][c.challenges] = value;
            emit OutcomeHashCached(caseId, c.challenges, c.outcomeSeedBlock, value);
        }
    }

    /// @notice Terminal fallback only beyond the original history boundary and
    /// with no cached hash. Bind the reviewed round and target; never reroll.
    /// Ordinary challenge settlement follows the last completed outcome. A loss
    /// against that fallback does not establish responsibility for draw failure.
    function expireOutcome(uint256 caseId, uint8 expectedRound, uint40 expectedTarget) external {
        Case storage c = cases[caseId];
        if (c.phase != uint8(Phase.REVEAL)) revert BadPhase();
        if (c.challenges != expectedRound || c.outcomeSeedBlock != expectedTarget) revert OutcomeIntentChanged();
        uint256 target = c.outcomeSeedBlock;
        if (target == 0 || block.number <= target + BLOCK_HISTORY_WINDOW) revert TooEarly();
        if (outcomeHashes[caseId][c.challenges] != bytes32(0)) revert OutcomeRecoverable();
        outcomeExpired[caseId] = true;
        if (c.challenges == 0) _toUnresolved(caseId);
        else _finalize(caseId);
        emit OutcomeDrawExpired(caseId, c.challenges, target, c.preliminary, c.phase);
    }

    /// @dev Permissionless. Publishes the preliminary outcome and opens the
    ///      challenge window (§4.2). No money moves here (§4.3).
    function draw(uint256 caseId) external {
        Case storage c = cases[caseId];
        if (c.phase != uint8(Phase.REVEAL)) revert BadPhase();
        uint256 sb = c.outcomeSeedBlock;
        if (sb == 0 || block.number <= sb) revert TooEarly();
        bytes32 originalHash = _originalOutcomeHash(caseId);
        if (outcomeHashes[caseId][c.challenges] == bytes32(0)) {
            outcomeHashes[caseId][c.challenges] = originalHash;
            emit OutcomeHashCached(caseId, c.challenges, sb, originalHash);
        }
        (uint8 outcome, uint8 tickets) = _decide(caseId, originalHash);
        c.preliminary = outcome;
        c.ticketsApprove = tickets;

        if (c.challenges >= MAX_CHALLENGES) {
            _finalize(caseId);
        } else {
            c.phase = uint8(Phase.CHALLENGE);
            c.phaseDeadline = uint40(block.timestamp + challengeWindow);
            emit PhaseChanged(caseId, uint8(Phase.REVEAL), uint8(Phase.CHALLENGE));
        }
        emit PreliminaryOutcome(caseId, outcome, tickets, c.challenges);
    }

    // ---------------------------------------------------------- challenge

    /// @dev §4.2 — a challenge IS a vote, and it is opposite the published
    ///      outcome by construction. It discloses its direction, counts once, and
    ///      carries the ordinary liability: an incoherent challenger is frozen
    ///      like any other incoherent voter.
    /// @notice Version 1 binds the reviewed current round and preliminary outcome.
    /// Runtime pins must still authenticate the implementation; this marker alone does not.
    function challengeIntentVersion() external pure returns (uint256) {
        return 1;
    }

    /// @notice Legacy requests lack reviewed intent and can never cast a vote.
    function challenge(uint256) external pure {
        revert ChallengeIntentRequired();
    }

    function challenge(uint256 caseId, uint8 expectedRound, uint8 expectedPreliminary) external {
        Case storage c = cases[caseId];
        if (c.phase != uint8(Phase.CHALLENGE)) revert BadPhase();
        if (block.timestamp >= c.phaseDeadline) revert TooLate();

        if (expectedPreliminary != uint8(Outcome.APPROVE) && expectedPreliminary != uint8(Outcome.REJECT)) {
            revert BadOutcome();
        }
        if (c.challenges != expectedRound || c.preliminary != expectedPreliminary) {
            revert ChallengeIntentChanged();
        }

        // Enforce the cap here as well as when the draw opens a challenge window.
        if (c.challenges >= MAX_CHALLENGES) revert ChallengeExhausted();
        if (!stakes.isActive(msg.sender) || stakes.isFrozen(msg.sender)) revert NotEligible();
        if (votes[caseId][msg.sender].commitment != bytes32(0)) revert AlreadyVoted();

        uint8 against =
            c.preliminary == uint8(Outcome.APPROVE) ? uint8(Outcome.REJECT) : uint8(Outcome.APPROVE);

        // a public, already-revealed vote: recorded as cast, never re-revealed
        votes[caseId][msg.sender] = Vote({
            commitment: bytes32(uint256(1)),
            committee: 0,
            round: c.challenges,
            revealed: against,
            settled: false
        });
        if (against == uint8(Outcome.APPROVE)) ++c.pooledApprove;
        else ++c.pooledReject;

        stakes.noteCommit(caseId, msg.sender);
        c.everChallenged = true;
        ++c.challenges;

        // a fresh pair of committees, on the same staged pattern
        c.commitsA = 0;
        c.commitsB = 0;
        c.revealsA = 0;
        c.revealsB = 0;
        c.outcomeSeedBlock = 0;
        c.phase = uint8(Phase.COMMIT_A);
        emit PhaseChanged(caseId, uint8(Phase.CHALLENGE), uint8(Phase.COMMIT_A));
        c.seedBlockA = uint40(block.number + seedLag);
        _schedulePair(caseId);

        emit Challenged(caseId, msg.sender, against);
    }

    function closeChallenge(uint256 caseId) external {
        Case storage c = cases[caseId];
        if (c.phase != uint8(Phase.CHALLENGE)) revert BadPhase();
        if (block.timestamp < c.phaseDeadline) revert TooEarly();
        _finalize(caseId);
    }

    // ---------------------------------------------------------- settlement

    function _finalize(uint256 caseId) internal {
        Case storage c = cases[caseId];
        uint8 previousPhase = c.phase;
        c.phase = uint8(Phase.FINALIZED);
        emit PhaseChanged(caseId, previousPhase, c.phase);
        c.finalizedAt = uint40(block.timestamp);

        _applyOutcome(caseId);
        authority.completeCase(caseId);
        emit Finalized(caseId, c.preliminary);
    }

    function _applyOutcome(uint256 id) internal {
        index.applyOutcome(id);
        if (cases[id].actionType == ACTION_REMOVE && cases[id].preliminary == uint8(Outcome.APPROVE)) {
            emit Removed(cases[id].targetCaseId, id);
        }
    }

    function _toUnresolved(uint256 caseId) internal {
        Case storage c = cases[caseId];
        uint8 previousPhase = c.phase;
        c.phase = uint8(Phase.UNRESOLVED);
        emit PhaseChanged(caseId, previousPhase, c.phase);
        c.finalizedAt = uint40(block.timestamp);
        refundCredits[caseId] += c.pot;
        c.pot = 0;
        authority.completeCase(caseId);
        emit Unresolved(caseId);
    }

    /// @dev Pull settlement, one moderator at a time, permissionless. §6.
    ///      Coherent: paid a share of the pot. Incoherent: `FREEZE_PER_LOSS`
    ///      added to their total frozen time — the only penalty in the design.
    ///
    ///      **A commitment never revealed is frozen for the same duration as a
    ///      wrong one, and the amount is forced rather than chosen.** Reveals are
    ///      public transactions in a shared phase, so a moderator can watch the
    ///      tally form and withhold if they would be incoherent. If withholding
    ///      cost less than being wrong, then anyone expecting to lose would
    ///      withhold and revealing would be the dominated move. Equal removes the
    ///      choice: both cost the same, so revealing is weakly better because it
    ///      keeps the chance of being paid.
    /// @dev Also callable on an UNRESOLVED case, and it has to be. A vote is
    ///      settled by claim or the bounded no-reward batch. Accounting releases
    ///      the moderator's open-vote count. Without this an unresolved case would
    ///      strand every committer's stake permanently, because
    ///      `StakeRegistry.withdraw` refuses while a vote is open.
    ///
    ///      **On an UNRESOLVED case a non-revealer is still frozen, and that is
    ///      not tidiness — it closes a vector the per-committee floor opens.** A
    ///      case is UNRESOLVED when a committee finished below the floor. A
    ///      moderator whose own reveal was needed to reach it can therefore push
    ///      the case to UNRESOLVED by withholding: the fee is refunded, nothing is
    ///      listed, and repeating it censors a submission indefinitely. Free, if
    ///      non-reveal were free here. A revealer on an unresolved case is NOT
    ///      frozen — they did their part and the case failed for want of others —
    ///      and nobody is paid, because there is no outcome to be coherent with.
    function claim(uint256 caseId, address m) external nonReentrant {
        Case storage c = cases[caseId];
        bool resolved = c.phase == uint8(Phase.FINALIZED);
        if (!resolved && c.phase != uint8(Phase.UNRESOLVED)) revert BadPhase();

        Vote storage vt = votes[caseId][m];
        if (vt.commitment == bytes32(0) || vt.settled) revert NothingToClaim();
        bool frozen = _settleVote(caseId, m, c, vt);
        uint256 paid;

        if (!resolved) {
            emit Claimed(caseId, m, 0, frozen);
            return;
        }

        if (vt.revealed == c.preliminary) {
            paid = shareOf(caseId);
            // paid from this contract's own balance — the fee never left it, so
            // routing the reward through the registry would only move custody
            // around for no reason
            if (paid != 0) address(token).safeTransfer(m, paid);
        }
        emit Claimed(caseId, m, paid, frozen);
    }

    /// @notice Permissionless, bounded accounting without reward transfers.
    /// Addresses are discovery hints only. On-chain votes and the terminal case
    /// determine eligibility and penalties. Omissions leave votes untouched.
    /// Duplicate, absent and settled votes are skipped, as are all finalized
    /// winners (even when their rounded reward is zero).
    function settleUnrewarded(uint256 caseId, address[] calldata moderators)
        external nonReentrant returns (uint256 settledCount)
    {
        if (moderators.length == 0 || moderators.length > MAX_SETTLEMENT_BATCH) revert BadSettlementBatch();
        Case storage c = cases[caseId];
        bool resolved = c.phase == uint8(Phase.FINALIZED);
        if (!resolved && c.phase != uint8(Phase.UNRESOLVED)) revert BadPhase();

        for (uint256 i; i < moderators.length; ++i) {
            address m = moderators[i];
            Vote storage vt = votes[caseId][m];
            if (vt.commitment == bytes32(0) || vt.settled
                || (resolved && vt.revealed == c.preliminary)) continue;
            bool frozen = _settleVote(caseId, m, c, vt);
            ++settledCount;
            emit Claimed(caseId, m, 0, frozen);
        }
    }

    /// @dev Shared accounting: no payout, and no change to the existing freeze rule.
    /// Both callers validate terminal state and an unsettled, recorded vote first.
    function _settleVote(uint256 caseId, address m, Case storage c, Vote storage vt)
        internal returns (bool frozen)
    {
        vt.settled = true;
        frozen = vt.revealed == uint8(Outcome.NONE)
            || (c.phase == uint8(Phase.FINALIZED) && vt.revealed != c.preliminary);
        stakes.settle(caseId, m);
    }

    /// @dev The pot over the number of coherent revealed votes. Fixed at
    ///      finalization, so every claimant computes the same number.
    function shareOf(uint256 caseId) public view returns (uint256) {
        Case storage c = cases[caseId];
        uint256 winners =
            c.preliminary == uint8(Outcome.APPROVE) ? c.pooledApprove : c.pooledReject;
        return winners == 0 ? 0 : uint256(c.pot) / winners;
    }

    function withdrawRefund(uint256 caseId) external nonReentrant {
        _syncScheduledPhase(caseId);
        Case storage c = cases[caseId];
        uint256 owed = refundCredits[caseId];
        if (owed == 0) revert NothingToClaim();
        refundCredits[caseId] = 0;
        address(token).safeTransfer(c.submitter, owed);
    }

    // ---------------------------------------------------------- the draw

    /// @dev §5. Three tickets against the combined tally; the outcome is the
    ///      majority. The comparison is cross-multiplied rather than modular:
    ///      both are uniform, but only this form is MONOTONE in the tally, so a
    ///      round that adds no votes cannot move the answer and a round that adds
    ///      votes can only move it toward the side it added.
    ///
    ///      `_estimator` is the raw share, decided in `specs/protocol.md` §5 against
    ///      the Laplace form `(A+1)/(N+2)`. It stays isolated in one function because
    ///      that is where the decision lives, not because it is still open.
    function _decide(uint256 caseId, bytes32 entropy) internal view returns (uint8 outcome, uint8 tickets) {
        (uint256 num, uint256 den) = _estimator(caseId);
        if (den == 0) return (uint8(Outcome.REJECT), 0);

        Case storage c = cases[caseId];
        for (uint256 i; i < 3; ++i) {
            uint256 u = uint128(
                uint256(
                    keccak256(
                        abi.encode(
                            OUTCOME_DOMAIN, block.chainid, address(this), caseId, c.challenges, i, entropy
                        )
                    )
                )
            );
            // A ticket approves only when the sample is strictly below the share.
            if (u * den < num << 128) tickets += 1;
        }
        outcome = tickets >= 2 ? uint8(Outcome.APPROVE) : uint8(Outcome.REJECT);
    }

    /// @dev The raw share `A/N`. A unanimous tally therefore decides with
    ///      certainty. The alternative, `(A+1)/(N+2)`, never returns certainty and
    ///      was introduced so a single revealed vote could not decide a case
    ///      outright — a job §4.1's third-commit clock may already do. Open.
    function _estimator(uint256 caseId) internal view returns (uint256 num, uint256 den) {
        Case storage c = cases[caseId];
        num = c.pooledApprove;
        den = uint256(c.pooledApprove) + c.pooledReject;
    }

    function decideAt(uint256 caseId, bytes32 entropy) external view returns (uint8, uint8) {
        return _decide(caseId, entropy);
    }

    // ------------------------------------------------------- eligibility

    function _historyB(uint256 height) internal view returns (bytes32 value) {
        if (height == 0 || block.number <= height || block.number - height > BLOCK_HISTORY_WINDOW) {
            revert SeedUnavailable();
        }
        (bool ok, bytes memory result) = BLOCK_HISTORY.staticcall(abi.encode(height));
        if (!ok || result.length != 32) revert SeedUnavailable();
        value = abi.decode(result, (bytes32));
        if (value == bytes32(0)) revert SeedUnavailable();
    }

    function _eligibilitySeed(uint256 caseId, uint8 committee) internal view returns (bytes32 value) {
        Case storage c = cases[caseId];
        value = committee == 1 ? eligibilityClocks[caseId].entropyA : pairSchedules[caseId].entropyB;
        if (value != bytes32(0)) return value;
        uint256 target = committee == 1 ? c.seedBlockA : c.seedBlockB;
        if (target == 0 || block.number <= target) revert SeedUnavailable();
        if (block.number - target <= 256) value = blockhash(target);
        if (value == bytes32(0)) value = _historyB(target);
    }

    function _requiredBits(uint256 caseId, uint8 committee) internal view returns (uint8) {
        Case storage c = cases[caseId];
        PairSchedule storage p = pairSchedules[caseId];
        uint256 opened = committee == 1 ? eligibilityClocks[caseId].openedAtA : p.deadlineA;
        bool locked = (committee == 1 ? c.commitsA : c.commitsB) >= 3;
        // A locked deadline identifies the timestamp of the third valid commit.
        uint256 at = locked ? (committee == 1 ? p.deadlineA : p.deadlineB) - commitWindow : block.timestamp;
        uint256 steps = at > opened ? (at - opened) / maxWaitForThird : 0;
        return steps >= c.eligBits ? 0 : c.eligBits - uint8(steps);
    }

    /// @notice Versioned eligibility details at this block. No history or RPC-dependent read.
    function eligibilityScheduleOf(uint256 caseId, uint8 committee) external view returns
        (uint8 version, uint40 openedAt, uint8 bits, uint40 nextWidenAt, bool locked, bytes32 originalHash, uint40 target)
    {
        Case storage c = cases[caseId];
        if (c.phase == uint8(Phase.NONE) || (committee != 1 && committee != 2)) revert BadPhase();
        if (committee == 2 && _initialABelowFloor(caseId)) revert BadPhase();
        PairSchedule storage p = pairSchedules[caseId];
        openedAt = committee == 1 ? eligibilityClocks[caseId].openedAtA : p.deadlineA;
        bits = _requiredBits(caseId, committee);
        locked = (committee == 1 ? c.commitsA : c.commitsB) >= 3;
        uint256 deadline = committee == 1 ? p.deadlineA : p.deadlineB;
        if (!locked && bits != 0 && block.timestamp < deadline) {
            nextWidenAt = uint40(uint256(openedAt) + (uint256(c.eligBits - bits) + 1) * maxWaitForThird);
        }
        originalHash = committee == 1 ? eligibilityClocks[caseId].entropyA : p.entropyB;
        target = committee == 1 ? c.seedBlockA : c.seedBlockB;
        version = 1;
    }

    function _matchesEligibility(uint256 caseId, address m, uint8 committee, bytes32 seed)
        internal view returns (bool)
    {
        uint8 bits = _requiredBits(caseId, committee);
        if (bits == 0) return true;
        uint256 h = uint256(
            keccak256(abi.encode(ELIGIBILITY_DOMAIN, block.chainid, address(this), caseId, committee, seed, m))
        );
        return h >> (256 - bits) == 0;
    }

    function _stakeEstablished(uint256 caseId, address m, uint8 committee) internal view returns (bool) {
        uint256 started = stakes.stakeStartedAtBlock(m);
        Case storage c = cases[caseId];
        uint256 target = committee == 1 ? c.seedBlockA : c.seedBlockB;
        return stakes.isActive(m) && started != 0 && started < target;
    }

    /// @notice Optional client explanation; isEligible and commit enforce the same cutoff.
    function stakeEstablishedFor(uint256 caseId, address m) external view returns (bool) {
        uint8 committee = _currentCommittee(caseId);
        return committee != 0 && _stakeEstablished(caseId, m, committee);
    }

    function _eligible(uint256 caseId, address m, uint8 committee) internal view returns (bool) {
        if (!_stakeEstablished(caseId, m, committee)) return false;
        if (_requiredBits(caseId, committee) == 0) return true;
        return _matchesEligibility(caseId, m, committee, _eligibilitySeed(caseId, committee));
    }

    function _currentCommittee(uint256 caseId) internal view returns (uint8) {
        (uint8 phase, uint40 deadline) = _effectivePhase(caseId);
        if (block.timestamp >= deadline) return 0;
        if (phase == uint8(Phase.COMMIT_A)) return 1;
        if (phase == uint8(Phase.COMMIT_B)) return 2;
        return 0;
    }

    function isEligible(uint256 caseId, address m) external view returns (bool) {
        uint8 committee = _currentCommittee(caseId);
        if (committee == 0) return false;
        PairSchedule storage schedule = pairSchedules[caseId];
        if (block.timestamp >= (committee == 1 ? schedule.deadlineA : schedule.deadlineB)) return false;
        return _eligible(caseId, m, committee);
    }


    // ------------------------------------------------------------- views

    function pairScheduleOf(uint256 caseId) external view returns (PairSchedule memory) {
        return pairSchedules[caseId];
    }

    function caseInfo(uint256 caseId) external view returns (Case memory c) {
        c = cases[caseId];
        (c.phase, c.phaseDeadline) = _effectivePhase(caseId);
    }

    /// @notice Includes a zero-A refund already due by schedule. Withdrawal
    /// materializes completion and releases the case before paying the submitter.
    function refundOwed(uint256 caseId) external view returns (uint256) {
        Case storage c = cases[caseId];
        (uint8 phase,) = _effectivePhase(caseId);
        return refundCredits[caseId] + (phase == uint8(Phase.UNRESOLVED)
            && c.phase != uint8(Phase.UNRESOLVED) ? c.pot : 0);
    }

    function voteOf(uint256 caseId, address m) external view returns (Vote memory) {
        return votes[caseId][m];
    }

    function topicsOf(uint256 caseId) external view returns (bytes32[MAX_TOPICS] memory) {
        return caseTopics[caseId];
    }
}
