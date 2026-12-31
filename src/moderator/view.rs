pub(crate) use crate::browser::presentation::{choice, duration, moment, question};
// Human-facing descriptions. These never authorize a protocol action.
use swarm_core::{moderator::*, review::Metadata};

pub(crate) fn metadata(m: &Metadata) -> String {
    format!(
        "Title: {}\nDescription: {}\nDeclared type: {}\nDeclared content type: {}\nTopics: {}\nLanguage: {}\nPublisher-supplied source: {}\n\nThese metadata bytes are authenticated. Check whether their claims honestly describe the content.",
        m.title, m.description.as_deref().unwrap_or("Not provided"), m.entry_type,
        m.content_type, m.topics.join(", "), m.language.as_deref().unwrap_or("Not provided"),
        m.source.as_deref().unwrap_or("Not provided")
    )
}

pub(crate) fn phase_label(s: &CaseSnapshot) -> &'static str {
    if !s.initial_committee_floor.known() {
        return "Voting status unavailable";
    }
    match s.case.phase {
        1 | 2 if committee_at(s).is_some() => "Voting open",
        1 | 2 => "Waiting for phase advancement",
        3 if s.case.outcome_seed_block != 0 => "Completing review",
        3 if s.source.timestamp >= s.case.phase_deadline => "Reveal ended",
        3 => "Reveal open",
        4 if s.source.timestamp >= s.case.phase_deadline => "Awaiting finalization",
        4 => "Challenge period",
        5 => "Review complete",
        6 => "Unresolved",
        _ => "Unavailable",
    }
}

pub(crate) fn verdict(c: &CaseInfo) -> Option<String> {
    let stage = match c.phase {
        4 => "Preliminary decision",
        5 => "Final decision",
        6 => {
            return Some(if c.finalized_at == 0 {
                "Unresolved · case completion is still pending".into()
            } else {
                "Unresolved · no decision was completed".into()
            })
        }
        _ => return None,
    };
    let decision = match (c.action_type, c.preliminary) {
        (0, 1) => "approve this publication",
        (0, 2) => "reject this publication",
        (1, 1) => "remove the targeted listing",
        (1, 2) => "reject the removal request",
        _ => "decision value unavailable",
    };
    Some(format!("{stage}: {decision}"))
}

pub(crate) fn settlement_summary(s: &CaseSnapshot) -> String {
    if !recorded_vote(s) {
        return "No vote is recorded for this account in this case. No personal vote settlement is owed here.".into();
    }
    let vote = if s.vote.revealed == 0 {
        "No reveal is recorded for your vote.".to_owned()
    } else {
        format!(
            "Your {}: {}.",
            if s.vote.committee == 0 {
                "public challenge vote"
            } else {
                "revealed vote"
            },
            choice(s.case.action_type, s.vote.revealed)
        )
    };
    if s.vote.settled {
        return format!("{vote} This vote no longer holds your stake. Other votes or freezes may still prevent withdrawal.");
    }
    if ![5, 6].contains(&s.case.phase) {
        return format!("{vote} This vote remains unsettled. The decision is preliminary and may change; wait for the final outcome before claiming or settling.");
    }
    let consequence = if s.vote.revealed == 0 {
        "No reveal is recorded. Settlement pays no reward and applies the existing non-reveal freeze."
    } else if s.case.phase == 6 {
        "Your vote was disclosed, but the case is unresolved. Settlement pays no reward and applies no outcome-based freeze."
    } else if [1, 2].contains(&s.case.preliminary) && s.vote.revealed == s.case.preliminary {
        "Your disclosed vote agrees with the final decision. Settlement collects its reward share, which may round to zero, without a losing-vote freeze."
    } else if [1, 2].contains(&s.case.preliminary) {
        "Your disclosed vote differs from the final decision. Settlement pays no reward and applies the existing losing-vote freeze."
    } else {
        "The decision value is unavailable; the reward or freeze consequence cannot be described from this evidence."
    };
    format!("{vote} {consequence}")
}

pub(crate) fn deadline(s: &CaseSnapshot) -> Option<(&'static str, u64)> {
    if !s.initial_committee_floor.known() {
        return None;
    }
    if s.case.phase == 1 && initial_a_below_floor(s) {
        return Some(("Voting deadline reached", s.schedule.deadline_a));
    }
    match s.case.phase {
        1 | 2 => match committee_at(s) {
            Some(1) => Some(("Voting deadline", s.schedule.deadline_a)),
            _ => Some(("Voting deadline", s.schedule.deadline_b)),
        },
        3 if s.case.outcome_seed_block == 0 => Some(("Reveal deadline", s.case.phase_deadline)),
        4 => Some(("Challenge deadline", s.case.phase_deadline)),
        _ => None,
    }
}

/// A presentation group for checked, known work. It is neither a duty index nor
/// permission to send: opening a row must collect fresh evidence again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WorkKind {
    Required,
    Waiting,
    Blocked,
    Preparation,
    Settled,
    Other,
}

fn recorded_vote(s: &CaseSnapshot) -> bool {
    Uint256::hex(&s.vote.commitment).is_ok_and(|v| v != Uint256::ZERO)
}

// Includes an observed reveal while its receipt is still being followed.
pub(crate) fn reveal_task(s: &CaseSnapshot) -> bool {
    s.case.phase == 3
        && s.case.outcome_seed_block == 0
        && recorded_vote(s)
        && matches!(s.vote.committee, 1 | 2)
        && s.vote.round == s.case.challenges
        && !s.vote.settled
}

/// Whether recovering a secret can still help this vote. This is presentation
/// only; both disclosure guards remain mandatory at the actual reveal.
pub(crate) fn can_return_to_reveal(s: &CaseSnapshot) -> bool {
    recorded_vote(s)
        && [1, 2].contains(&s.vote.committee)
        && !s.vote.settled
        && s.vote.revealed == 0
        && s.vote.round == s.case.challenges
        && (matches!(s.case.phase, 1 | 2)
            || s.case.phase == 3
                && s.case.outcome_seed_block == 0
                && s.source.timestamp < s.case.phase_deadline)
}

pub(crate) fn reveal_finality_issue(reason: &str) -> Option<&'static str> {
    match reason {
        "FINALIZED_TAG_CHANGED" => Some("The finalized block changed during verification. This can happen as the chain advances."),
        "FINALIZED_HEADER_UNAVAILABLE" => Some("The network did not return a usable finalized block."),
        "FINALIZED_REVEAL_REQUIRED" => Some("The finalized case does not yet show an open reveal window."),
        _ => None,
    }
}

pub(crate) fn reveal_hold_note(reason: &str) -> String {
    if let Some(issue) = reveal_finality_issue(reason) {
        return format!("{issue} Check reveal availability to read finalized and latest evidence again. This check sends nothing. The deadline still applies.");
    }
    match reason {
        "WINDOW_EXPIRED" | "INCLUSION_BUDGET" => "No safe disclosure window remains at this check. Unlocking or restoring cannot extend the window. Keep your recovery file while the case completes.".into(),
        _ => format!("Reveal readiness could not be verified. {}", error(reason)),
    }
}

pub(crate) fn work_kind(s: &CaseSnapshot, eligibility: Eligibility) -> WorkKind {
    let recorded = recorded_vote(s);
    let actions = case_actions(s, eligibility);
    if recorded && s.vote.settled {
        WorkKind::Settled
    } else if actions.allowed(Action::Claim)
        || actions.allowed(Action::Reveal) && [1, 2].contains(&s.vote.committee)
    {
        WorkKind::Required
    } else if recorded
        && matches!(
            draw_window(s),
            DrawWindow::LastObserved | DrawWindow::Expired
        )
    {
        WorkKind::Blocked
    } else if recorded {
        WorkKind::Waiting
    } else if actions.allowed(Action::Commit) {
        WorkKind::Preparation
    } else {
        // Public progress and a possible challenge do not create a personal
        // vote obligation. A challenge already recorded above does.
        WorkKind::Other
    }
}

/// Explain only blocked *new* participation. A recorded vote keeps its own duty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ParticipationBlock {
    InactiveStake,
    FrozenStake,
    NotSelected,
    SeedUnavailable,
    ScheduleUnavailable,
}
pub(crate) fn participation_block(
    s: &CaseSnapshot,
    eligibility: Eligibility,
) -> Option<ParticipationBlock> {
    if recorded_vote(s) || committee_at(s).is_none() {
        return None;
    }
    let actions = case_actions(s, eligibility);
    let commit = actions
        .actions
        .iter()
        .find(|a| a.action == Action::Commit)?;
    if commit.allowed {
        return None;
    }
    Some(match commit.reason {
        "STAKE_INACTIVE_OR_FROZEN" if !s.moderator.staked => ParticipationBlock::InactiveStake,
        "STAKE_INACTIVE_OR_FROZEN" => ParticipationBlock::FrozenStake,
        "SCHEDULE_REVISION_UNAVAILABLE" => ParticipationBlock::ScheduleUnavailable,
        "LOTTERY_RESULT" if eligibility == Eligibility::NotSelected => {
            ParticipationBlock::NotSelected
        }
        "SeedUnavailable" => ParticipationBlock::SeedUnavailable,
        _ => return None,
    })
}
pub(crate) fn participation_hint(block: ParticipationBlock) -> &'static str {
    match block {
        ParticipationBlock::InactiveStake => "This account has no active stake. Check Stake before joining new votes.",
        ParticipationBlock::FrozenStake => "Stake is frozen for new votes. Check Stake for the end time.",
        ParticipationBlock::NotSelected => "This account is not selected at this read. Refresh eligibility or browse other cases.",
        ParticipationBlock::SeedUnavailable => "Selection evidence is unavailable. Refresh case evidence or browse other cases.",
        ParticipationBlock::ScheduleUnavailable => "The committee schedule cannot accept a new vote at this read. Refresh or browse other cases.",
    }
}
pub(crate) fn participation_note(block: ParticipationBlock, frozen_until: &str) -> String {
    if block == ParticipationBlock::FrozenStake {
        format!("New votes are frozen until {frozen_until}. Refresh case evidence after that time.")
    } else {
        participation_hint(block).into()
    }
}
pub(crate) fn own_duty(s: &CaseSnapshot, eligibility: Eligibility) -> &'static str {
    if !s.initial_committee_floor.known() {
        return "Current voting rules could not be verified. Keep your recovery; this page will retry.";
    }
    match work_kind(s, eligibility) {
        WorkKind::Settled => "Your vote is settled. No further vote action is due.",
        WorkKind::Required if case_actions(s, eligibility).allowed(Action::Claim) => {
            "Settle your recorded vote. The result determines any payment or frozen time."
        }
        WorkKind::Required => "Your reveal is due. Open the case and reveal before its deadline.",
        WorkKind::Blocked => {
            "Review completion needs operator attention. Keep your recovery file until you can settle."
        }
        WorkKind::Waiting if s.vote.committee == 0 => {
            "Your challenge is recorded. Return to claim or settle after the review finishes."
        }
        WorkKind::Waiting if s.vote.round != s.case.challenges => {
            "Your vote is from an earlier round. Settle after the case finishes."
        }
        WorkKind::Waiting if s.vote.revealed != 0 => {
            "The latest case shows your reveal. Keep your recovery file until settlement."
        }
        WorkKind::Waiting if [1, 2].contains(&s.case.phase) => {
            "Your vote is recorded. Revealing is not open yet; checks pause when hidden and stop when you close this page or change accounts."
        }
        WorkKind::Waiting => {
            "Reveal is no longer available at this read. Keep recovery until settlement."
        }
        WorkKind::Preparation => {
            "You are eligible to vote. Review the content before deciding whether to join."
        }
        WorkKind::Other => participation_block(s, eligibility)
            .map(participation_hint)
            .unwrap_or("No on-chain vote is recorded for this account."),
    }
}

/// Sort only the known checked rows. Never compare a block-height draw limit to
/// a timestamp, or imply that a settlement has an invented time deadline.
pub(crate) fn work_order(s: &CaseSnapshot, eligibility: Eligibility) -> (u8, u64) {
    let next_deadline = || deadline(s).map(|(_, time)| time).unwrap_or(u64::MAX);
    match work_kind(s, eligibility) {
        WorkKind::Required if case_actions(s, eligibility).allowed(Action::Claim) => (0, u64::MAX),
        WorkKind::Required => (0, s.case.phase_deadline),
        WorkKind::Blocked => (1, u64::MAX),
        WorkKind::Waiting => (2, next_deadline()),
        WorkKind::Preparation => (3, next_deadline()),
        WorkKind::Other => (4, u64::MAX),
        WorkKind::Settled => (5, u64::MAX),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DrawWindow {
    Unarmed,
    Waiting,
    Open,
    LastObserved,
    Expired,
}
pub(crate) fn draw_window(s: &CaseSnapshot) -> DrawWindow {
    let target = s.case.outcome_seed_block;
    if s.case.phase != 3 || target == 0 {
        return DrawWindow::Unarmed;
    }
    if s.source.number <= target {
        return DrawWindow::Waiting;
    }
    if let Some(r) = &s.outcome_recovery {
        return if r.cached() || s.source.number < r.recover_until {
            DrawWindow::Open
        } else if s.source.number == r.recover_until {
            DrawWindow::LastObserved
        } else {
            DrawWindow::Expired
        };
    }
    match s.source.number - target {
        251.. => DrawWindow::Expired,
        250 => DrawWindow::LastObserved,
        _ => DrawWindow::Open,
    }
}
/// Browser preparation can withhold a new request; the core execution rule is unchanged.
pub(crate) fn draw_request_hold(s: &CaseSnapshot) -> Option<&'static str> {
    match draw_window(s) {
        DrawWindow::LastObserved => Some("DRAW_WINDOW_EXHAUSTED_AT_READ"),
        DrawWindow::Expired => Some("DRAW_TARGET_EXPIRED"),
        _ => None,
    }
}
pub(crate) fn draw_phase_note(s: &CaseSnapshot) -> Option<String> {
    if let Some(r) = &s.outcome_recovery {
        if r.expired {
            return Some(if s.case.challenges == 0 {
                "Initial draw expired: unresolved. The account that opened this case can recover the fee. Settle recorded votes. Non-reveal penalties remain.".into()
            } else {
                "Expired draw: last completed outcome finalized. Ordinary rewards and freezes follow that fallback; they do not prove responsibility for draw failure. Settle recorded votes.".into()
            });
        }
        if s.case.phase == 3 && s.case.outcome_seed_block != 0 {
            return Some(if r.cached() {
                "Original draw hash saved. Anyone may draw; this hash has no expiry.".into()
            } else if s.source.number > r.recover_until {
                "Original hash recovery ended without a cache. Complete the expired draw to unlock settlement.".into()
            } else if s.source.number == r.recover_until {
                "Final recovery block observed. Refresh evidence; a new draw request would arrive too late.".into()
            } else if s.source.number <= s.case.outcome_seed_block {
                format!(
                    "Draw opens after target block {}. Refresh case evidence.",
                    s.case.outcome_seed_block
                )
            } else {
                "Draw now, or save the original hash for later. A failed history read does not permit early expiry.".into()
            });
        }
    }
    Some(match draw_window(s) {
        DrawWindow::Unarmed => return None,
        DrawWindow::Waiting => format!(
            "Draw is not open yet. Refresh from block {}.",
            s.case.outcome_seed_block.saturating_add(1)
        ),
        DrawWindow::Open if s.case.outcome_seed_block.saturating_add(250) - s.source.number == 1 =>
            "One later valid block remains at this read. Anyone may draw; inclusion is not guaranteed.".into(),
        DrawWindow::Open =>
            "Anyone may draw now. Timely inclusion is required; no caller is guaranteed.".into(),
        DrawWindow::LastObserved =>
            "New draw requests are blocked: the final valid block is already observed. Refresh evidence.".into(),
        DrawWindow::Expired =>
            "Recovery support was not verified at this read. Keep transaction history and refresh; no expiry action is enabled.".into(),
    })
}
pub(crate) fn preparation_step(
    reviewed: bool,
    unlocked: bool,
    saved: bool,
    covered: bool,
) -> &'static str {
    if !reviewed {
        "Read the content and guidelines, then confirm your review."
    } else if !unlocked {
        "Protect your private vote with a password before choosing your decision."
    } else if !saved {
        "Choose your decision below. It stays private until you reveal it."
    } else if !covered {
        "Save the encrypted recovery file and select the saved copy for verification."
    } else {
        "Recovery verified. Review your decision here, then approve the commitment in your wallet."
    }
}

/// Connection failures belong beside the wallet control, with Recovery reachable.
pub(crate) fn wallet_guidance(code: &str) -> Option<&'static str> {
    Some(match code.split(':').next().unwrap_or(code) {
        "WALLET_SELECTION_REQUIRED" => "Choose the wallet you want to connect.",
        "WALLET_DISCOVERY_FAILED" => "Wallet discovery could not finish. Reload this page and try again.",
        "WALLET_UNAVAILABLE" => "No browser wallet is available to this page. Open this site in a browser with your wallet enabled, then connect again.",
        "WALLET_PROVIDER_UNSUPPORTED" => "This wallet does not provide the connection API this app needs. Use a compatible Ethereum browser wallet.",
        "WALLET_EVENTS_UNAVAILABLE" => "This wallet cannot report account and network changes safely. Use a compatible Ethereum browser wallet.",
        "WALLET_EVENT_CLEANUP_FAILED" => "The earlier wallet connection could not be cleaned up. Reload this page before connecting again.",
        "WALLET_EVENT_REGISTRATION_FAILED" => "The wallet connection could not be monitored safely. Retry connection or reload this page.",
        "WALLET_REJECTED" => "Wallet access was declined. Connect again when you are ready.",
        "WALLET_REQUEST_FAILED" => "The wallet did not complete the account request. Check its prompt, then connect again.",
        "WALLET_CHAIN_MISMATCH" => "Select the deployment's network in your wallet, then connect again.",
        "NO_WALLET_ACCOUNT" => "Unlock your wallet and select an account, then connect again.",
        _ => return None,
    })
}

pub(crate) fn error(code: &str) -> String {
    let explanation = match code {
        "OTHER_VERSION_REQUEST_UNRESOLVED" => "An unfinished request belongs to another case contract. Select its original contract in Account, then open Transactions before sending again.",
        "UNKNOWN_CASE_VERSION" | "CASE_VERSION_MISMATCH" | "DEPLOYMENT_VERSION_MISMATCH" => "The case contract or authority does not match this profile. Refresh the intended profile; keep private recovery and saved requests.",
        "EXISTING_WORK_ONLY" => "This profile is for existing work. New staking is disabled; case completion, receipt checks and eligible withdrawals remain available.",
        "REQUEST_UNRESOLVED" => "A previous request is unfinished. Open Transactions and check its hash from your wallet activity before sending again. Keep your private recovery and site data.",
        "REQUEST_TRANSACTION_MISMATCH" => "This transaction does not match the unfinished request. Keep the request and check the original wallet activity.",
        "FINALITY_NOT_AVAILABLE" => "The source cannot confirm finality yet. Keep the saved request and check its receipt later.",
        "REQUEST_ORIGINAL_UNAVAILABLE" => "The original transaction could not be verified. Keep the saved request and check wallet activity; another hash alone cannot resolve it.",
        "REQUEST_WAIT_FINALITY" => "The matching transaction is mined. Wait for chain finality, then check its receipt again before sending another action.",
        "REQUEST_BUSY_IN_ANOTHER_TAB" => "A transaction check or another tab is updating saved requests. Wait briefly and retry; no transaction was queued.",
        "REQUEST_COORDINATION_UNAVAILABLE" | "REQUEST_COORDINATION_FAILED" => "Sending is unavailable in this browser or connection. Use a secure HTTPS site or your local Bee gateway. Keep this site's data and recovery files.",
        "REQUEST_STORAGE_FAILED" | "REQUEST_HISTORY_INVALID" | "REQUEST_HISTORY_CONFLICT" | "REQUEST_HISTORY_FULL" => "The saved request could not be safely updated. Sending is blocked. Keep this site's data and recovery files.",
        "COMMIT_CAPABILITY_UNKNOWN" | "INITIAL_A_CAPABILITY_UNKNOWN" => "Could not verify this deployment's commitment rules. Refresh case evidence and retry before signing. An RPC error is not evidence of legacy behavior; an unrecognized older deployment needs its runtime compatibility reviewed.",
        "COMMIT_CAPABILITY_UNSUPPORTED" => "This contract reports an unsupported commitment version. Use a compatible client; no legacy transaction was prepared.",
        "RPC_READ_FAILED" => "Could not read chain evidence. Refresh to try again.",
        "VAULT_LOCKED" => "Private storage is locked. Unlock the existing vault first. If its password is unavailable, keep its data and restore your recovery file in a separate browser profile with fresh site storage. Do not clear this vault.",
        "NO_VALID_VOTE_RECORDS" => "None of the vote secrets matched their commitments. Nothing was imported or verified. Keep this file and try another backup.",
        "BACKUP_AUTHENTICATION_FAILED" => "The recovery file could not be opened. Check that you selected the intended file and entered its recovery password.",
        "SELECT_RECOVERY_FILE" => "Choose the encrypted recovery file saved on your device first.",
        "BACKUP_REQUIRED" => "Export the encrypted recovery, select the saved file, and verify that it covers this exact vote before committing.",
        "VOTE_CONFLICT" => "A different private choice is already saved for this vote context. No transaction was sent by preparation. Keep the existing recovery; this version does not replace saved choices.",
        "SECRET_MISMATCH" | "SECRET_NOT_FOUND" => "The matching private vote is missing. Import the recovery made for this account, deployment, case, round and committee.",
        "REVIEW_REQUIRED" => "Load the verified documents, review the declared metadata and content, and complete both acknowledgements before saving or committing.",
        "WALLET_NOT_DISPATCHED" => "The request did not reach MetaMask. Refresh the current evidence and check the account and deadline before trying again.",
        "WALLET_NOT_CONNECTED" => "Connect the intended wallet account first.",
        "CHOICE_PROTECTED" => "This choice cannot be changed safely. Keep its recovery file and check any earlier transaction.",
          "SELECT_CASE_FIRST" => "Open a case from My work or the review queue first.",
        "VAULT_CHANGED" => "Private storage changed in another tab. Lock and unlock again before continuing; keep your recovery files.",
        "FINALIZED_REVEAL_REQUIRED" => "Finalized evidence does not show this case in REVEAL. Keep your recovery file. If the latest case is in REVEAL, wait for finalized evidence to catch up, then refresh the case before trying Reveal again.",
        "LATEST_REVEAL_REQUIRED" => "The latest verified case is outside REVEAL. Refresh the case to see its current phase and next available action. Keep your recovery file until settlement.",
        "HEAD_STALE" | "EVIDENCE_STALE" => "The chain evidence is too old for a safe reveal. Refresh the case and check readiness again. If this continues, check the configured RPC connection.",
        "HEAD_CLOCK_AHEAD" | "CLOCK_INVALID" => "The device clock and chain time could not be checked safely. Check your device time, then refresh the case before trying Reveal again.",
        "INCLUSION_BUDGET" => "Too little time remains under the configured inclusion budget. This application will not reveal. Keep your recovery file and refresh the case for its next available action.",
        "WINDOW_EXPIRED" => "No conservative reveal time remains after the configured clock allowance. This application will not disclose your vote. Refresh the case and retain recovery; settlement requires a terminal case.",
        "OUTCOME_ARMED" => "Reveal has closed and an outcome target is already scheduled. Refresh the case and follow its bounded draw window. An earlier reveal readiness pass cannot be reused.",
        "DEADLINE_CHANGED" | "ROUND_CHANGED" => "The reveal context changed between the evidence reads. Refresh the selected case and repeat readiness with its current deadline and round.",
        "TIMING_PROFILE_REQUIRED" => "The configured timing profile is invalid. Obtain the intended deployment profile; do not weaken timing settings to force a reveal.",
        "CHALLENGE_INTENT_UNSUPPORTED" => "This deployment does not support a challenge bound to your reviewed choice. No challenge was sent.",
        "DRAW_TARGET_EXPIRED" => "No new draw request was prepared at this read. Refresh the case to check original-hash recovery or the expiry action. Keep recovery and transaction history.",
        "DRAW_WINDOW_EXHAUSTED_AT_READ" => "The last valid execution block is already in the observed chain. A newly included draw would be too late. No new draw request was prepared; refresh the case and keep recovery/history.",
        "OUTCOME_NOT_DRAWABLE" | "SEED_UNAVAILABLE" => "The outcome draw could not be prepared from current evidence. Refresh the case and read its target, observed height and last valid execution block. Waiting only helps before the target; it cannot replace an expired target.",
        _ => "The action could not complete. Its checks remain in force. Refresh the relevant evidence before continuing; check wallet activity and any receipt before retrying a send.",
    };
    format!("{explanation}\nDetails: {code}")
}

/// The chain read owns the threshold; local time never authorizes a commitment.
pub(crate) fn eligibility_guidance(
    s: &CaseSnapshot,
    schedule: Option<&EligibilitySchedule>,
    stake_established: Option<bool>,
) -> Option<String> {
    if !s.initial_committee_floor.known() {
        return Some("Voting rules could not be verified. You can inspect the case, but joining or advancing it requires a fresh successful check.".into());
    }
    if s.case.phase == 1 && initial_a_below_floor(s) {
        return Some(if s.case.commits_a == 0 {
            "Voting ended without votes. This older deployment still needs an operator to complete the unresolved case before its fee is refundable.".into()
        } else {
            "Voting ended below the minimum. This older deployment needs an operator to open reveal for existing voters. Keep your saved vote; its reveal deadline starts when that transaction confirms.".into()
        });
    }
    if stake_established == Some(false)
        && s.moderator.staked
        && Uint256::hex(&s.vote.commitment).is_ok_and(|h| h == Uint256::ZERO)
    {
        return Some("This stake began too late for the current voting window. Widening will not change that cutoff; check another window or case.".into());
    }
    let committee = committee_at(s)?;
    let e = schedule?;
    let _ = committee;
    let status = if e.locked {
        "Selection is fixed for the rest of this voting window.".to_string()
    } else if e.next_widen_at != 0 {
        format!(
            "More moderators may qualify in {} · {}. This page checks for changes while visible.",
            duration(e.next_widen_at.saturating_sub(s.source.timestamp)),
            moment(e.next_widen_at)
        )
    } else {
        "Selection is open to all moderators who meet this case’s stake and participation rules."
            .to_string()
    };
    Some(status)
}
