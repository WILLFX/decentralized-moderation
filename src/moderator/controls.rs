//! Moderator UI bindings. Remote documents are always text, never HTML.
use super::{busy, document, element, text, App};
fn notice(value: &str) -> String {
    text("notice", value);
    value.to_owned()
}
use crate::browser::{presentation::moment, BrowserResult as Result};
use crate::moderator::{
    evidence::{self, CaseEvidence, ModeratorEvidence},
    view,
    workflow::{self, Broadcast, Session},
};
use js_sys::Array;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    rc::Rc,
};
use swarm_core::{
    moderator::*,
    recovery::{VoteContext, VoteRecord},
    ModeratorProfile,
};
use wasm_bindgen::{closure::Closure, JsCast, JsValue};
use wasm_bindgen_futures::{spawn_local, JsFuture};
use web_sys::{HtmlAnchorElement, HtmlInputElement};
#[path = "inline_image.rs"]
mod inline_image;
#[path = "position.rs"]
mod position;
#[path = "receipt.rs"]
mod receipt;
use receipt::{Check, FollowUp};
#[path = "journey.rs"]
mod journey;
#[path = "monitor.rs"]
mod monitor;
#[path = "stake.rs"]
mod stake;
pub(super) fn install_journey(app: Rc<RefCell<App>>) {
    journey::install(app);
}
pub(super) fn show_notice(value: &str) {
    journey::show_notice(value);
}
pub(super) fn focus_source(app: &Rc<RefCell<App>>, id: &str) {
    if matches!(
        app.borrow().controls.journey.support,
        Some(journey::Support::Stake | journey::Support::Records)
    ) {
        journey::render(&app.borrow());
    } else {
        journey::open_support(app, journey::Support::Wallet);
    }
    journey::focus(id);
}
pub(super) fn connected(app: &Rc<RefCell<App>>) {
    app.borrow_mut().controls.reset_discovery();
    journey::connected(app);
    discover(app, false);
    stake::discover(app);
}
#[derive(Clone)]
struct KnownCase {
    profile: Rc<ModeratorProfile>,
    id: Uint256,
}
impl KnownCase {
    fn key(&self) -> String {
        format!("{}-{}", self.profile.deployment.moderation.address, self.id)
    }
}
#[derive(Clone)]
struct Reading {
    profile: ModeratorProfile,
    case: evidence::PublicCase,
    review: Option<evidence::VerifiedReview>,
}
impl Reading {
    fn same_material(&self, profile: &ModeratorProfile, next: &evidence::PublicCase) -> bool {
        let old = &self.case;
        deployment_id(&self.profile) == deployment_id(profile)
            && self.profile.deployment.guidelines.hash == profile.deployment.guidelines.hash
            && old.id == next.id
            && old.case.content_hash == next.case.content_hash
            && old.case.meta_hash == next.case.meta_hash
            && old.topics == next.topics
            && old.case.action_type == next.case.action_type
            && old.case.target_case_id == next.case.target_case_id
            && old.target_moderation == next.target_moderation
            && old.case.claim_key == next.case.claim_key
            && old.case.submitter == next.case.submitter
    }
    fn same_review(&self, profile: &ModeratorProfile, next: &evidence::PublicCase) -> bool {
        self.same_material(profile, next)
            && self.case.case.challenges == next.case.challenges
            && match (self.case.case.phase, next.case.phase) {
                (1 | 2, 1 | 2) => true,
                (4, 4) => self.case.case.preliminary == next.case.preliminary,
                _ => false,
            }
    }
}

// A checkpoint records reading progress only. Always derive available actions
// from the current account's checked case, including after a refresh.
fn review_opportunity(e: &CaseEvidence) -> bool {
    let s = &e.snapshot;
    if monitor::freshness(
        s.source.timestamp,
        journey::wall(),
        Some(s.case.phase_deadline),
    ) != monitor::Status::Verified
    {
        return false;
    }
    let actions = case_actions(s, e.eligibility);
    actions.allowed(Action::Commit) || e.challenge_bound && actions.allowed(Action::Challenge)
}
pub(super) fn navigation_revision(app: &App) -> u64 {
    app.controls.journey.revision
}
fn backup_is_vote_step(app: &App) -> bool {
    app.controls.journey.view == journey::View::Case
        && !app.controls.journey.maintenance
        && app.controls.journey.support != Some(journey::Support::Recovery)
        && selected(app).is_ok_and(|e| {
            case_actions(&e.snapshot, e.eligibility).allowed(Action::Commit)
                && local_record(app, e).is_ok()
        })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ClaimCheck {
    Final,
    Pending,
    History,
    OtherPending,
}

impl ClaimCheck {
    fn receipt(row: &crate::moderator::requests::Request) -> Option<Self> {
        if row.action != Action::Claim.signature() {
            return None;
        }
        if !row.settled {
            Some(Self::Pending)
        } else if row.resolved_outcome() == Some("confirmed") {
            Some(Self::Final)
        } else {
            None
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Final => "Check settlement result",
            Self::Pending => "Check settlement request",
            Self::History => "Check saved requests",
            Self::OtherPending => "Check pending request",
        }
    }
}

fn case_submission_request(app: &App) -> Result<Option<crate::moderator::requests::Request>> {
    if !app.wallet.connected || app.controls.journey.view != journey::View::Case {
        return Ok(None);
    }
    let profile = app.profile.as_ref().ok_or("PROFILE_REQUIRED")?;
    let id = app
        .controls
        .selected
        .as_ref()
        .map(|e| e.snapshot.case_id)
        .or_else(|| {
            app.controls
                .reading
                .as_ref()
                .filter(|r| {
                    r.profile.deployment.moderation.address == profile.deployment.moderation.address
                })
                .map(|r| r.case.id)
        });
    let Some(id) = id else {
        return Ok(None);
    };
    let voter = app
        .wallet
        .account
        .as_deref()
        .ok_or("WALLET_NOT_CONNECTED")?;
    let case = id.to_decimal();
    let terminal = app.controls.selected.as_ref()
        .map(|e| e.snapshot.case.phase)
        .or_else(|| app.controls.reading.as_ref().map(|r| r.case.case.phase))
        .is_some_and(|phase| matches!(phase, 5 | 6));
    Ok(crate::moderator::requests::load(profile, voter)?
        .into_iter()
        .rev()
        .find(|r| r.case_id.as_deref() == Some(&case)
            && (!terminal || r.action == Action::Claim.signature()))
        .filter(|r| r.action == "commit" || r.action == Action::Claim.signature()))
}

fn refund_summary(app: &App, s: &CaseSnapshot) -> String {
    let amount = crate::browser::token_amounts::describe(
        s.refund_owed, app.profile.as_ref().and_then(|p| p.display.as_ref())
    );
    let recipient = if s.case.action_type == 1 { "removal requester" } else { "listing submitter" };
    format!("Anyone can return {amount} to the {recipient}, {}. You pay the network fee if you send this transaction. It does not affect your vote or reward.", s.case.submitter)
}

fn render_settlement(app: &App, request: Option<&crate::moderator::requests::Request>) {
    let c = &app.controls;
    let Some(e) = c.selected.as_ref().filter(|e| matches!(e.snapshot.case.phase, 5 | 6)) else {
        return;
    };
    let s = &e.snapshot;
    let claim = request.filter(|r| r.action == "claim(uint256,address)");
    let check = claim.and_then(ClaimCheck::receipt);
    let pending = check == Some(ClaimCheck::Pending);
    let confirmed = check == Some(ClaimCheck::Final);
    let fresh = c.case_current && !c.journey.returned
        && monitor::freshness(s.source.timestamp, journey::wall(), None) == monitor::Status::Verified;
    if pending || confirmed || s.vote.settled || !fresh {
        journey::hidden("claim", true);
    }
    if !fresh {
        journey::hidden("operator-route", true);
        journey::hidden("operator-section", true);
        text("settlement-heading", "Your vote · check current status");
        text("settlement-summary", "Refresh the case to verify your vote. Saved transaction results are shown separately.");
        text("next-step", "Refresh case evidence to check your vote status.");
        return;
    }
    let recorded = Uint256::hex(&s.vote.commitment).is_ok_and(|v| v != Uint256::ZERO);
    if s.vote.settled {
        text("settlement-heading", "Your vote is settled");
        text("settlement-note", "");
        text("next-step", "No further vote action is due for this case.");
    } else if !recorded {
        text("next-step", "No vote is recorded for this account. No personal settlement is due.");
    } else if confirmed {
        text("settlement-heading", "Settlement receipt finalized");
        text("settlement-summary", "The current case read does not show settlement yet. Refresh case evidence to verify the result.");
        text("next-step", "Check settlement result. Refresh the vote status without sending again.");
    } else if pending {
        text("settlement-heading", if claim.is_some_and(|r| r.hash.is_none() && c.awaiting_wallet.as_ref() != Some(r)) {
            "Settlement request · outcome unknown"
        } else {
            "Settlement request in progress"
        });
        text("next-step", "Follow the existing settlement request below. Do not send again.");
    } else {
        let journal = stake::journal(app);
        text("settlement-heading", "Your vote and settlement");
        text("next-step", if c.history_unavailable(app.profile.as_ref()) || journal.is_err() {
            "Check saved requests before settling."
        } else if journal.is_ok_and(|j| j.pending.is_some()) {
            "Check the unfinished transaction before another send."
        } else {
            "Your vote still needs settlement. A network fee applies."
        });
    }
}

fn render_submission_status(app: &App) {
    let request = case_submission_request(app).ok().flatten();
    render_settlement(app, request.as_ref());
    journey::hidden("commit-status", true);
    journey::hidden("settlement-status", true);
    let Some(request) = request else {
        return;
    };
    let claim = request.action == "claim(uint256,address)";
    if !claim
        && request.settled
        && app
            .controls
            .selected
            .as_ref()
            .is_some_and(|e| [5, 6].contains(&e.snapshot.case.phase))
    {
        if app
            .controls
            .last_transaction
            .as_ref()
            .is_some_and(|tx| request.hash.as_deref() == Some(tx.hash.as_str()))
        {
            journey::hidden("case-send-status", true);
        }
        return;
    }
    let prefix = if claim { "settlement" } else { "commit" };
    journey::hidden(&format!("{prefix}-status"), false);
    if claim && app.controls.selected.is_none() {
        journey::hidden("settlement-controls", false);
        journey::hidden("claim", true);
        text("settlement-heading", "Saved settlement request");
        text("settlement-summary", "Current vote evidence is unavailable. Check the case to verify the vote and any payout.");
    }
    if claim && !request.settled {
        text("settlement-note", "");
    }
    let progress = app.controls.following(&request);
    let message = if claim && request.unsent() {
        "Settlement request stopped before sending. No transaction was sent by this request."
    } else if request.unsent() {
        "The wallet request was declined or stopped before sending. Your saved decision is retained."
    } else if request.settled {
        match request.resolved_outcome() {
            Some("confirmed") if claim => "Settlement transaction confirmed and final.",
            Some("confirmed") => "Commitment confirmed and final. This receipt covers only the private commitment. Check the current case for your reveal deadline and next step.",
            Some("cancelled") if claim => "Settlement request cancelled by a verified same-nonce transaction.",
            Some("cancelled") => "Vote request cancelled by a verified same-nonce transaction. No vote was sent by that cancellation.",
            Some("reverted") if claim => "Settlement transaction reverted and is final. It did not change the vote.",
            _ if claim => "Saved settlement result unavailable. Check transaction history.",
            Some("reverted") => "Commitment reverted and final. This transaction recorded no vote. Check the current case.",
            _ => "Commitment result unavailable. Check the saved request before taking another action.",
        }
    } else if app.controls.awaiting_wallet.as_ref() == Some(&request) {
        if claim {
            "Waiting for wallet approval of the settlement transaction."
        } else {
            "Waiting for wallet approval to record your private commitment. This does not reveal your vote."
        }
    } else if let Some(progress) = progress {
        &progress.note
    } else if claim && request.hash.is_some() {
        "Settlement sent. Checking the saved transaction automatically. Another send stays blocked until its outcome is verified."
    } else if request.hash.is_some() {
        "Commitment submitted. Waiting for a final receipt. Keep your recovery file and check this case for reveal timing. Another submission stays blocked."
    } else if claim {
        "Settlement outcome uncertain: no hash was saved. Another send is blocked because this request may have reached the network. Recover it from wallet activity; do not send again."
    } else {
        "Vote submission is uncertain: no transaction hash was saved. A second send is blocked because the first may have reached the network. Recover this request from wallet activity; do not submit again."
    };
    if progress.is_some() && !request.settled && app.controls.awaiting_wallet.as_ref() != Some(&request) {
        let action = if claim { "Settlement transaction" } else { "Commitment" };
        text(&format!("{prefix}-status-text"), &format!("{action} · {message}"));
    } else {
        text(&format!("{prefix}-status-text"), message);
    }
    text(
        &format!("{prefix}-status-identity"),
        &format!(
            "Account {} · chain {} · contract {} · case {}",
            request.voter,
            request.chain,
            request.contract,
            request.case_id.as_deref().unwrap_or("")
        ),
    );
    text(
        &format!("{prefix}-status-hash"),
        request
            .resolved_hash
            .as_deref()
            .or(request.hash.as_deref())
            .unwrap_or("No hash saved."),
    );
    journey::hidden(&format!("{prefix}-status-check"), request.settled);
    if claim && request.resolved_outcome() == Some("confirmed") {
        journey::hidden("claim", true);
    }
    text(
        &format!("{prefix}-status-check"),
        if claim && request.hash.is_some() {
            "Check receipt"
        } else if request.hash.is_some() {
            "Check vote submission"
        } else {
            "Recover this request"
        },
    );
    disabled(
        &format!("{prefix}-status-check"),
        app.busy || progress.is_some_and(|p| p.running),
    );
    if !request.settled {
        journey::hidden("unfinished-request", true);
    }
    if app.controls.last_transaction.as_ref().is_some_and(|tx| {
        tx.case_id.map(|id| id.to_decimal()).as_deref() == request.case_id.as_deref()
            && request.hash.as_deref() == Some(tx.hash.as_str())
    }) {
        journey::hidden("case-send-status", true);
    }
}

type DeploymentId = (u64, String);
fn deployment_id(p: &ModeratorProfile) -> DeploymentId {
    (
        p.deployment.chain_id,
        p.deployment.moderation.address.to_ascii_lowercase(),
    )
}
fn current_reveal_hold(app: &App) -> Option<&'static str> {
    let c = &app.controls;
    let s = &c.selected.as_ref()?.snapshot;
    if !c.case_current || !view::can_return_to_reveal(s) {
        return None;
    }
    c.hold_reason(app.profile.as_ref()?, s)
}

// This is presentation only. Neither the current head nor a prior readiness
// check substitutes for the finalized receipt or the two disclosure guards.
fn render_reveal_status(app: &App, journal: &Result<crate::moderator::requests::Family>) {
    let c = &app.controls;
    let e = c.selected.as_ref();
    let finalized = journal.as_ref().is_ok_and(|j| j.finalized_reveal);
    let hold = current_reveal_hold(app).filter(|_| !finalized);
    let checking = c
        .polling
        .as_ref()
        .is_some_and(|p| p.manual.get() && p.current(app));
    let retry = element("retry-reveal-status");
    let keep_focus = retry.matches(":focus").unwrap_or(false)
        && c.journey.view == journey::View::Case
        && e.is_some();
    let issue = c.history_unavailable(app.profile.as_ref()) || journal.is_err();
    let pending = journal.as_ref().ok().and_then(|j| j.pending.as_ref());
    let can_check = hold.is_some() && !app.busy && c.pending.is_none();
    let restricted = matches!(hold, Some("INCLUSION_BUDGET" | "WINDOW_EXPIRED"));
    journey::hidden("reveal-hold", hold.is_none() && !keep_focus && !checking);
    let _ = retry.set_attribute(
        "aria-disabled",
        if checking || !can_check {
            "true"
        } else {
            "false"
        },
    );
    let _ = retry.set_attribute("aria-busy", if checking { "true" } else { "false" });
    disabled("retry-reveal-status", !keep_focus && !can_check);
    if hold.is_some() || keep_focus || checking {
        let note = if checking {
            "Checking finalized and latest evidence. This sends nothing.".into()
        } else if let Some(reason) = hold {
            view::reveal_hold_note(reason)
        } else {
            "Check finished. Follow the current case status. Nothing was sent by this check.".into()
        };
        if element("reveal-hold-text").text_content().as_deref() != Some(&note) {
            text("reveal-hold-text", &note);
        }
    }
    let Some(e) = e else { return };
    let s = &e.snapshot;
    if c.journey.view != journey::View::Case || !app.wallet.connected || !view::reveal_task(s) {
        disabled("reveal-vote", true);
        journey::hidden("reveal-controls", true);
        if !view::can_return_to_reveal(s) {
            journey::hidden("unlock-saved-vote", true);
        }
        return;
    }
    let now = journey::wall();
    let ended = c.case_current && s.source.timestamp >= s.case.phase_deadline;
    // A saved result is historical. Only the current head describes what
    // the case shows now, and only the exact journal receipt proves finality.
    let fresh = c.case_current
        && !document().hidden()
        && !c.journey.returned
        && monitor::freshness(s.source.timestamp, now, Some(s.case.phase_deadline))
            == monitor::Status::Verified;
    let observed = fresh && s.vote.revealed != 0;
    let ready = fresh
        && view::can_return_to_reveal(s)
        && case_actions(s, e.eligibility).allowed(Action::Reveal);
    let mut recover = None;
    let mut authorize = false;
    let instruction = if let Some((_, r)) = pending {
        let same = r.action == "reveal"
            && r.case_id.as_deref() == Some(s.case_id.to_decimal().as_str())
            && app.profile.as_ref().is_some_and(|p| {
                p.deployment
                    .moderation
                    .address
                    .eq_ignore_ascii_case(&r.contract)
            });
        if same && observed {
            "Reveal visible at the latest block. Still waiting for a final receipt. Do not send again."
        } else if same {
            "Reveal unresolved. Check the saved transaction before any retry."
        } else {
            "Check the unfinished transaction before another send."
        }
    } else if issue {
        "Retry saved requests to verify transaction history before sending."
    } else if finalized {
        if observed {
            "Reveal finalized. Return after the case finishes to settle."
        } else {
            "Reveal receipt finalized. Rechecking the case. Do not send again."
        }
    } else if observed {
        "Reveal visible at the latest block. Finality has not been verified here. Keep your backup."
    } else if ended {
        "The reveal period ended. Follow the remaining case duty."
    } else if !ready {
        "Recheck the current case and deadline before relying on earlier evidence."
    } else if restricted {
        "The last check found too little time for safe disclosure. Keep your backup."
    } else if hold.is_some() || checking {
        "Reveal is on hold. Check availability below."
    } else if app.busy || c.pending.is_some() {
        "Follow the current confirmation. Do not send again."
    } else if !app.vault.is_unlocked() || local_record(app, e).is_err() {
        if !app.vault.is_unlocked() && app.vault.has_saved_data() != Ok(false) {
            recover = Some("Unlock saved vote");
            "Unlock your saved vote to continue."
        } else {
            recover = Some("Restore saved vote");
            "Restore the matching vote backup to continue."
        }
    } else {
        authorize = true;
        "Review and authorize your reveal. Both safety checks run again before disclosure."
    };
    let guidance = if ready && !finalized && !restricted {
        format!(
            "{} About {} min left to reveal. Missing it can freeze your stake.",
            instruction,
            s.case.phase_deadline.saturating_sub(now).div_ceil(60)
        )
    } else {
        instruction.into()
    };
    if element("next-step").text_content().as_deref() != Some(&guidance) {
        text("next-step", &guidance);
    }
    if let Some(label) = recover {
        if element("unlock-saved-vote").text_content().as_deref() != Some(label) {
            text("unlock-saved-vote", label);
        }
    }
    journey::hidden("unlock-saved-vote", recover.is_none());
    if finalized && !issue && pending.is_none() && !app.busy {
        // Retire any earlier broadcast prompt once the receipt is final.
        text("reveal-result", "");
    }
    journey::hidden("reveal-controls", !authorize);
    disabled("reveal-vote", !authorize);
}

// Keep terminal messaging in the full case render, so timer updates do
// not replace settlement guidance or another action's confirmation.
fn render_closed_reveal(app: &App) {
    let e = app.controls.selected.as_ref();
    if let Some(e) = e.filter(|e| {
        app.controls.case_current
            && e.snapshot.vote.revealed == 0
            && !e.snapshot.vote.settled
            && [1, 2].contains(&e.snapshot.vote.committee)
            && Uint256::hex(&e.snapshot.vote.commitment).is_ok_and(|v| v != Uint256::ZERO)
            && !view::can_return_to_reveal(&e.snapshot)
    }) {
        text(
            "next-step",
            &format!(
                "Reveal is no longer available for this vote. {}",
                view::own_duty(&e.snapshot, e.eligibility)
            ),
        );
        if app.controls.journey.support == Some(journey::Support::Recovery) {
            text("vault-duty", "Recovered records can still be kept, but cannot reopen this vote's reveal window. Follow the remaining case duty above.");
            journey::hidden("vault-duty", false);
        }
    }
}

fn clock_ms() -> f64 {
    journey::now().unwrap_or_else(js_sys::Date::now)
}

#[derive(Clone, Copy, PartialEq)]
enum Trigger {
    Auto,
    Case,
    Blocker,
}

fn urgent_for(app: &App, p: &ModeratorProfile) -> bool {
    let due = |s: &CaseSnapshot| {
        view::can_return_to_reveal(s)
            && s.case.phase == 3
            && s.case.phase_deadline > journey::wall()
            && s.case.phase_deadline.saturating_sub(journey::wall()) <= 300
    };
    let same = |other: &ModeratorProfile| {
        other.deployment.chain_id == p.deployment.chain_id
            && other
                .deployment
                .stakes
                .address
                .eq_ignore_ascii_case(&p.deployment.stakes.address)
    };
    let c = &app.controls;
    (c.case_current
        && app.profile.as_ref().is_some_and(&same)
        && c.selected.as_ref().is_some_and(|e| due(&e.snapshot)))
        || c.work.iter().any(|(key, row)| {
            same(&key.profile)
                && !row.needs_check()
                && row.value.as_ref().is_ok_and(|e| due(&e.snapshot))
        })
}

fn retry_journal(app: &Rc<RefCell<App>>) {
    let Ok(s) = session(app) else { return };
    if app.borrow().controls.reloading_journal
        || app.borrow().busy
        || app.borrow().controls.pending.is_some()
    {
        return;
    }
    app.borrow_mut().controls.reloading_journal = true;
    {
        let a = app.borrow();
        journal_notice(&a);
        render_reveal_status(&a, &stake::journal(&a));
    }
    let app = app.clone();
    spawn_local(async move {
        // In the isolated viewer acquiring the existing lock also reloads the
        // authenticated journal. No wallet authorization or journal write.
        let live = s.active.clone();
        let voter = s.voter.clone();
        let result = crate::moderator::requests::locked(move || {
            let (live, voter) = (live.clone(), voter.clone());
            async move {
                if !live() {
                    return Err("CONTEXT_CHANGED");
                }
                let mut issues = std::collections::BTreeMap::new();
                for p in official_sources()? {
                    if let Err(error) = crate::moderator::requests::load(&p, &voter) {
                        issues.insert(deployment_id(&p), error);
                    }
                }
                Ok(issues)
            }
        })
        .await;
        if s.current().is_err() {
            return;
        }
        {
            let mut a = app.borrow_mut();
            a.controls.reloading_journal = false;
            match result {
                Ok(issues) => {
                    a.controls.journal_issue = None;
                    a.controls.contract_issues = issues;
                }
                Err(code) => a.controls.journal_issue = Some(code),
            }
            a.controls.home_dirty = true;
        }
        render(&app.borrow());
        if app.borrow().controls.journal_issue.is_none() {
            check_submission(&app, Trigger::Auto);
        }
    });
}

// Only the original request (or an explicitly supplied, verified replacement)
// may resolve this journal entry. A case switch changes presentation only.
fn check_submission(app: &Rc<RefCell<App>>, trigger: Trigger) {
    use crate::moderator::requests;
    let Ok(s) = session(app) else { return };
    let manual = trigger != Trigger::Auto;
    let now = clock_ms();
    let (target, running) = {
        let a = app.borrow();
        if a.busy
            || document().hidden()
            || a.controls.pending.is_some()
            || a.controls.reloading_journal
        {
            return;
        }
        let target = match trigger {
            Trigger::Case => case_submission_request(&a),
            Trigger::Blocker => stake::pending(&a).map(|opt| opt.map(|(_, r)| r)),
            Trigger::Auto => Ok(None),
        };
        (target, a.controls.retries.values().any(|r| r.running))
    };
    if running {
        return;
    }
    let Ok(target) = target else {
        retry_journal(app);
        return;
    };
    if manual
        && target.as_ref().is_some_and(|r| {
            !r.settled && r.hash.is_none() && app.borrow().controls.following(r).is_none()
        })
    {
        dispatch(app.clone(), Command::ResumeRequest);
        return;
    }
    let mut issue = None;
    let mut errors = std::collections::BTreeMap::new();
    let mut job = None;
    if let Ok(profiles) = official_sources() {
        for p in profiles {
            let rows = match requests::load(&p, &s.voter) {
                Ok(v) => v,
                Err(e) => {
                    errors.insert(deployment_id(&p), e);
                    continue;
                }
            };
            let Some(r) = rows.into_iter().find(|r| !r.settled) else {
                continue;
            };
            if manual && target.as_ref() != Some(&r) {
                continue;
            }
            let a = app.borrow();
            let follow = a.controls.following(&r);
            if r.staking() {
                if !stake::automatic(&a, &r) {
                    continue;
                }
            } else if r.hash.is_none() && follow.is_none() {
                continue;
            }
            let urgent = urgent_for(&a, &p);
            let due = follow.map_or(0.0, |f| f.due(urgent));
            if !manual && now < due {
                continue;
            }
            let priority = FollowUp::priority(follow, urgent, now);
            if job.as_ref().is_none_or(|(key, _, _)| priority < *key) {
                job = Some((priority, p, r));
            }
        }
    } else {
        issue = Some("REQUEST_STORAGE_FAILED");
    }
    {
        let mut a = app.borrow_mut();
        // A cached read cannot clear a failed authenticated refresh.
        if issue.is_some() {
            a.controls.journal_issue = issue;
        }
        a.controls.contract_issues.extend(errors);
        journal_notice(&a);
        if a.controls.history_unavailable(a.profile.as_ref()) {
            render_reveal_status(&a, &stake::journal(&a));
        }
    }
    let Some((_, profile, request)) = job else {
        return;
    };
    let (revision, interaction) = {
        let a = app.borrow();
        (
            a.controls.journey.revision,
            a.controls.journey.interaction.get(),
        )
    };
    if request.staking() {
        stake::follow(app, (*profile).clone(), request, revision, interaction);
        return;
    }
    let hash = {
        let mut a = app.borrow_mut();
        let Some(h) = a
            .controls
            .following(&request)
            .map(|p| p.candidate.clone())
            .or_else(|| request.hash.clone())
        else {
            return;
        };
        if !a.controls.start_check(&request, &h) {
            return;
        }
        render_receipt_progress(&a, &request);
        h
    };
    let app = app.clone();
    spawn_local(async move {
        let (p, r, h, live) = (
            profile.clone(),
            request.clone(),
            hash.clone(),
            s.active.clone(),
        );
        let weak = Rc::downgrade(&app);
        let checked = requests::locked(move || {
            let (p, r, h, live, weak) =
                (p.clone(), r.clone(), h.clone(), live.clone(), weak.clone());
            async move {
                if !live()
                    || document().hidden()
                    || weak
                        .upgrade()
                        .is_none_or(|a| a.borrow().busy || a.borrow().controls.pending.is_some())
                {
                    return Err("CHECK_DEFERRED");
                }
                if !requests::load(&p, &r.voter)?.contains(&r) {
                    return Err("REQUEST_HISTORY_CONFLICT");
                }
                workflow::check_receipt(&p, &h, Some((&r, live.as_ref()))).await
            }
        })
        .await;
        if s.current().is_err() {
            return;
        }
        let mut a = app.borrow_mut();
        let result = a.controls.finish_check(&request, &hash, &checked);
        if !a.busy && !document().hidden() {
            render_receipt_progress(&a, &request);
        }
        drop(a);
        if result == Check::Final {
            // Release only controls belonging to the current context. An
            // unrelated receipt must never replace a selected case.
            if poll_owns_ui(&app, revision, interaction) {
                render(&app.borrow());
            } else {
                app.borrow_mut().controls.staking.dirty = true;
            }
            refresh_work(&app, true);
            discover(&app, false);
        }
        flush_home(&app);
    });
}

fn render_receipt_progress(a: &App, row: &crate::moderator::requests::Request) {
    journal_notice(a);
    let journal = stake::journal(a);
    render_pending(a, &journal);
    if !row.staking() {
        render_submission_status(a);
    }
    render_refund(a, &journal);
    render_reveal_status(a, &journal);
}

fn render_pending(app: &App, journal: &Result<crate::moderator::requests::Family>) {
    let represented = journey::case_receipt(app);
    let pending = match journal {
        Ok(j) => j
            .pending
            .as_ref()
            .map(|(_, r)| app.controls.request_message(r)),
        Err(_) => Some(
            "Cannot verify earlier sends. Keep your saved data and retry the journal check."
                .to_owned(),
        ),
    };
    text("unfinished-request-text", pending.as_deref().unwrap_or(""));
    text("resume-request", "Check transaction");
    disabled(
        "resume-request",
        app.controls.reloading_journal || app.controls.retries.values().any(|f| f.running),
    );
    journey::hidden(
        "unfinished-request",
        journal.is_err()
            || pending.is_none()
            || represented
            || app.controls.journey.support == Some(journey::Support::Stake)
                && app.wallet.connected,
    );
}

fn journal_notice(a: &App) {
    let c = &a.controls;
    let error = a
        .profile
        .as_ref()
        .and_then(|p| c.journal_problem(p))
        .or(c.journal_issue)
        .or_else(|| stake::journal(a).err());
    let unrelated = error.is_none() && !c.contract_issues.is_empty();
    journey::hidden(
        "journal-problem",
        !a.wallet.connected || error.is_none() && !unrelated && !c.reloading_journal,
    );
    disabled(
        "retry-journal",
        c.reloading_journal || a.busy || c.pending.is_some(),
    );
    text(
        "journal-note",
        if c.reloading_journal {
            "Checking saved requests…"
        } else if unrelated {
            "Saved requests on another deployment need checking. Keep your browser data."
        } else if error == Some("REQUEST_BUSY_IN_ANOTHER_TAB") {
            "Another tab is using saved requests. Retry when it finishes."
        } else if error == Some("REQUEST_HISTORY_INVALID") {
            "Some saved records are invalid. Keep your browser data. Retry the journal check before sending."
        } else {
            "Some saved requests could not be read. Keep this browser’s data. You can still read cases."
        },
    );
}

#[derive(Default)]
pub(super) struct State {
    selected: Option<CaseEvidence>,
    case_current: bool,
    moderator: Option<ModeratorEvidence>,
    staking: stake::Follow,
    next: Option<Uint256>,
    browse: Vec<evidence::Opportunity>,
    page_start: Option<Uint256>,
    scan_cursor: Option<Uint256>,
    opportunities: Vec<evidence::Opportunity>,
    arrivals: evidence::Arrivals,
    rechecks: std::collections::VecDeque<Recheck>,
    scan_limited: bool,
    suggestion_turn: usize,
    incomplete_sources: bool,
    retries: std::collections::BTreeMap<String, FollowUp>,
    journal_issue: Option<&'static str>,
    contract_issues: std::collections::BTreeMap<DeploymentId, &'static str>,
    reloading_journal: bool,
    titles: std::collections::BTreeMap<String, (String, String, Vec<String>)>,
    title_loading: bool,
    title_retry: std::collections::BTreeMap<String, f64>,
    interrupted: Vec<Interrupted>,
    hidden_position: Option<position::Position>,
    restore: Rc<position::Restore>,
    // Cached public material can stay visible after its review ends or the owner leaves.
    reading_only: bool,
    place_destination: Option<(String, KnownCase)>,
    review_owner: Option<(String, u64)>,

    reading: Option<Reading>,
    resume: Option<KnownCase>,
    discovery_epoch: Rc<Cell<u64>>,
    case_epoch: Rc<Cell<u64>>,
    public_stale: bool,
    case_loading: bool,
    review_loading: bool,
    work_epoch: Rc<Cell<u64>>,
    discovery_loading: bool,
    work_loading: bool,
    discovery_error: bool,
    discovery_checked: bool,
    work_error: bool,
    home_dirty: bool,
    home_paused: bool,
    unknown_work: usize,
    polling: Option<Rc<CasePoll>>,
    poll_turn: usize,
    case_needs_review: bool,
    review: Option<ReviewBinding>,
    last_transaction: Option<TransactionReturn>,
    awaiting_wallet: Option<crate::moderator::requests::Request>,
    pending_import: Option<PendingImport>,
    reveal_holds: std::collections::BTreeMap<(DeploymentId, Uint256), RevealHold>,
    work_ids: Vec<KnownCase>,
    observed_votes: BTreeSet<Uint256>,
    work_next: usize,
    visibility: monitor::Visibility,
    work_pass: u8,
    pending: Option<PendingReview>,
    changing: Option<VoteRecord>,
    journey: journey::State,
    work: Vec<(KnownCase, monitor::Duty<evidence::Participation>)>,
}
struct PendingImport {
    file: web_sys::File,
    wallet_epoch: u64,
    case_epoch: u64,
}
struct RevealHold {
    committee: u8,
    round: u8,
    commitment: String,
    deadline: u64,
    reason: &'static str,
}
impl RevealHold {
    fn matches(&self, s: &CaseSnapshot) -> bool {
        view::reveal_task(s)
            && s.vote.revealed == 0
            && self.round == s.vote.round
            && self.committee == s.vote.committee
            && self.commitment == s.vote.commitment
            && self.deadline == s.case.phase_deadline
    }
}
struct TransactionReturn {
    hash: String,
    voter: String,
    profile: ModeratorProfile,
    context: String,
    stake: bool,
    case_id: Option<Uint256>,
}
struct PendingReview {
    command: Command,
    wallet_epoch: u64,
    vault_generation: u64,
    case_id: Option<Uint256>,
    challenge_intent: Option<(u8, u8)>,
}
#[derive(Clone)]
struct Interrupted {
    owner: Option<(String, u64)>,
    key: KnownCase,
    reading: Reading,
    binding: Option<ReviewBinding>,
    position: position::Position,
    guidelines: bool,
    content: bool,
    reviewed: bool,
}
impl Reading {
    fn loses_material(&self, next: Option<&evidence::VerifiedReview>) -> bool {
        self.review.as_ref().is_some_and(|old| {
            old.metadata.is_some() && next.is_none_or(|r| r.metadata.is_none())
                || old.guidelines_text.is_some() && next.is_none_or(|r| r.guidelines_text.is_none())
        })
    }
}
impl Interrupted {
    fn has_more_evidence(&self, reading: &Reading, current: Option<&ReviewBinding>) -> bool {
        self.reading.loses_material(reading.review.as_ref())
            || self.binding.as_ref().is_some_and(|before| {
                current.is_none_or(|now| {
                    (before.metadata_valid && !now.metadata_valid)
                        || (before.guidelines_valid && !now.guidelines_valid)
                })
            })
    }
}
#[derive(Clone)]
struct ReviewBinding {
    case_id: Uint256,
    meta_hash: String,
    content_hash: String,
    round: u8,
    guidelines_hash: String,
    metadata_valid: bool,
    guidelines_valid: bool,
}
impl State {
    // Account-scoped state is discarded by clear_context. A hold only
    // restricts navigation/readiness; no positive authorization is stored.
    fn set_hold(&mut self, p: &ModeratorProfile, s: &CaseSnapshot, reason: Option<&'static str>) {
        let key = (deployment_id(p), s.case_id);
        if let Some(reason) = reason.filter(|_| view::reveal_task(s) && s.vote.revealed == 0) {
            self.reveal_holds.insert(
                key,
                RevealHold {
                    round: s.vote.round,
                    committee: s.vote.committee,
                    commitment: s.vote.commitment.clone(),
                    deadline: s.case.phase_deadline,
                    reason,
                },
            );
        } else {
            self.reveal_holds.remove(&key);
        }
    }
    fn hold_reason(&self, p: &ModeratorProfile, s: &CaseSnapshot) -> Option<&'static str> {
        self.reveal_holds
            .get(&(deployment_id(p), s.case_id))
            .filter(|h| h.matches(s))
            .map(|h| h.reason)
    }
    // Journal reads cover all versions of one persistent family.
    fn journal_problem(&self, p: &ModeratorProfile) -> Option<&'static str> {
        self.journal_issue.or_else(|| {
            let d = &p.deployment;
            let error = |address: &str| {
                self.contract_issues
                    .get(&(d.chain_id, address.to_ascii_lowercase()))
                    .copied()
            };
            error(&d.moderation.address).or_else(|| {
                d.persistent
                    .as_ref()?
                    .versions
                    .iter()
                    .find_map(|v| error(&v.moderation.address))
            })
        })
    }
    fn history_unavailable(&self, p: Option<&ModeratorProfile>) -> bool {
        self.reloading_journal || p.is_none_or(|p| self.journal_problem(p).is_some())
    }

    fn following(&self, row: &crate::moderator::requests::Request) -> Option<&FollowUp> {
        self.retries
            .get(&row.contract)
            .filter(|f| f.request.same_submission(row))
    }
    fn start_check(&mut self, row: &crate::moderator::requests::Request, hash: &str) -> bool {
        if self.retries.values().any(|x| x.running) {
            return false;
        }
        let f = self
            .retries
            .entry(row.contract.clone())
            .or_insert_with(|| FollowUp::new(row, hash));
        if !f.matches(row, hash) {
            *f = FollowUp::new(row, hash);
        }
        f.start()
    }
    fn finish_check(
        &mut self,
        row: &crate::moderator::requests::Request,
        hash: &str,
        checked: &Result<workflow::ReceiptResult>,
    ) -> Check {
        let Some(f) = self
            .retries
            .get_mut(&row.contract)
            .filter(|f| f.matches(row, hash))
        else {
            return Check::Deferred;
        };
        let result = match checked {
            Ok(receipt) if receipt.block.is_some() => Check::Final,
            Ok(_) => Check::Pending,
            Err(e) => Check::error(e),
        };
        f.finish(result, clock_ms());
        if result == Check::Journal {
            if let Err(code) = checked {
                if code.starts_with("REQUEST_COORDINATION") {
                    self.journal_issue = Some(*code);
                } else {
                    self.contract_issues
                        .insert((row.chain, row.contract.to_ascii_lowercase()), *code);
                }
            }
        }
        if result == Check::Final || result == Check::Mismatch && row.hash.as_deref() != Some(hash)
        {
            self.retries.remove(&row.contract);
        }
        result
    }
    fn request_message(&self, r: &crate::moderator::requests::Request) -> String {
        let label = crate::moderator::requests::label(&r.action);
        let case = r
            .case_id
            .as_ref()
            .map(|id| format!("Case {id} · "))
            .unwrap_or_default();
        let message = if let Some(f) = self.following(r) {
            &f.note
        } else if r.hash.is_none() {
            "Outcome unknown. Recover the hash from wallet activity."
        } else {
            "Submitted. Waiting for a receipt."
        };
        format!("{case}{label} · {message} Another send stays blocked.")
    }
    fn record_work(&mut self, key: KnownCase, row: Result<evidence::Participation>) {
        let identity = key.key();
        monitor::record(
            &mut self.work,
            key,
            row,
            |a, b| {
                a.id == b.id
                    && a.profile
                        .deployment
                        .moderation
                        .address
                        .eq_ignore_ascii_case(&b.profile.deployment.moderation.address)
            },
            |e| e.snapshot.source.number,
        );
        if let Some((known, duty)) = self.work.iter_mut().find(|(k, _)| k.key() == identity) {
            let Ok(e) = &duty.value else {
                return;
            };
            let s = &e.snapshot;
            let slot = (deployment_id(&known.profile), s.case_id);
            if self.reveal_holds.get(&slot).is_some_and(|h| !h.matches(s)) {
                self.reveal_holds.remove(&slot);
            }
            let pending = matches!(s.case.phase, 1 | 2) && view::can_return_to_reveal(s);
            let window = e.reveal_schedule.as_ref().map(|schedule| monitor::Window {
                round: s.vote.round,
                commitment: s.vote.commitment.clone(),
                opens: schedule.opens_at,
                deadline: schedule.deadline,
                check_by: journey::earliest_reveal(s, schedule),
                block: s.source.number,
                fixed: s.case.phase == 2 && s.case.commits_b >= 3,
            });
            let (round, commitment) = (s.vote.round, s.vote.commitment.clone());
            let block = s.source.number;
            let phase = s.case.phase;
            let finished = review_finished(s);
            duty.update_window(pending, round, &commitment, window);
            if finished {
                self.retire_place(&identity, block, phase);
            }
        }
    }
    fn interrupt_monitoring(&mut self, forget: bool) {
        monitor::interrupt(&mut self.work, &self.work_epoch, forget);
        self.work_loading = false;
        self.home_dirty = true;
        self.journey.returned = !forget;
        if forget {
            self.incomplete_sources = false;
            self.work_error = false;
            self.unknown_work = 0;
        }
    }
    // Remember a verified personal vote even when its case was opened by
    // number and its local journal or encrypted backup is unavailable.
    fn remember_duty(&mut self, profile: &ModeratorProfile, e: &CaseEvidence) {
        let s = &e.snapshot;
        let participation = || evidence::Participation {
            snapshot: s.clone(),
            eligibility: e.eligibility,
            reveal_schedule: e.reveal_schedule.clone(),
            challenge_bound: e.challenge_bound,
            uncertain: !s.initial_committee_floor.known()
                || e.eligibility == Eligibility::SeedUnavailable
                || s.case.phase == 4 && !e.challenge_bound,
            topics: e.topics.clone(),
            next_widen: e
                .eligibility_schedule
                .as_ref()
                .map(|t| t.next_widen_at)
                .filter(|at| *at != 0),
        };
        // A full return read supersedes an older discovery card for this
        // exact deployment. Never revive eligibility from a saved position.
        if profile.purpose.is_standard() {
            for row in self
                .browse
                .iter_mut()
                .chain(&mut self.opportunities)
                .filter(|r| r.public.id == s.case_id && r.public.source.number <= s.source.number)
            {
                row.public = evidence::PublicCase {
                    id: s.case_id,
                    case: s.case.clone(),
                    topics: e.topics.clone(),
                    source: s.source.clone(),
                    target_moderation: e.target_moderation.clone(),
                };
                row.personal = Some(participation());
                self.home_dirty = true;
            }
        }
        if matches!(s.case.phase, 3 | 5 | 6) {
            self.retire_place(&format!("{}-{}", profile.deployment.moderation.address, s.case_id), s.source.number, s.case.phase);
        }
        if Uint256::hex(&s.vote.commitment).is_ok_and(|v| v != Uint256::ZERO) {
            let key = KnownCase {
                profile: Rc::new(profile.clone()),
                id: s.case_id,
            };
            self.record_work(key, Ok(participation()));
            self.home_dirty = true;
        }
    }
    pub(super) fn journey_cancelled(&mut self) {
        self.journey.operation = None;
        self.journey.operation_case = None;
    }
    fn reset_discovery(&mut self) {
        self.discovery_epoch
            .set(self.discovery_epoch.get().wrapping_add(1));
        self.title_retry.clear();
        self.title_loading = false;
        self.discovery_loading = false;
        self.discovery_checked = false;
        self.discovery_error = false;
        self.page_start = None;
        self.next = None;
        self.browse.clear();
        self.opportunities.clear();
        self.rechecks.clear();
        self.arrivals = Default::default();
        self.scan_limited = false;
        self.suggestion_turn = 0;
        self.scan_cursor = None;
        self.home_dirty = true;
    }
    pub(super) fn clear_context(&mut self) {
        self.last_transaction = None;
        self.staking = Default::default();
        self.awaiting_wallet = None;
        self.reloading_journal = false;
        self.journal_issue = None;
        self.contract_issues.clear();
        self.pending_import = None;
        self.reveal_holds.clear();
        self.polling = None;
        self.case_epoch.set(self.case_epoch.get().wrapping_add(1));
        self.public_stale = true;
        self.case_loading = false;
        self.review_loading = false;
        self.selected = None;
        self.case_current = false;
        self.case_needs_review = false;
        self.poll_turn = 0;
        self.interrupt_monitoring(true);
        self.work_error = false;
        self.unknown_work = 0;
        self.observed_votes.clear();
        self.reading_only = true;
        self.restore.invalidate();
        self.hidden_position = None;

        self.place_destination = None;
        self.review_owner = None;

        self.journey.reviewed = false;
        self.retries.clear();
        self.reset_discovery();
        self.journey.observed_at = None;
        self.journey.follow_case = None;
        self.journey.return_to_vote = None;
        self.moderator = None;
        self.review = None;
        self.work_ids.clear();
        self.work_next = 0;
        self.pending = None;
        self.changing = None;
    }
}
const IDS: &[&str] = &[
    "my-work",
    "refresh-vote-time",
    "refresh-stale-case",
    "refresh-action-time",
    "load-cases",
    "include-closed-cases",
    "next-cases",
    "read-case",
    "case-id",
    "load-review",
    "refresh-removal-status",
    "guidelines-read",
    "content-read",
    "draft-approve",
    "draft-reject",
    "change-choice",
    "change-approve",
    "change-reject",
    "save-change",
    "cancel-change",
    "commit-vote",
    "reveal-vote",
    "unlock-vault",
    "vault-password",
    "backup-file",
    "backup-password",
    "export-vault",
    "verify-backup",
    "import-backup",
    "approve-stake",
    "stake",
    "withdraw-stake",
    "refresh-stake",
    "close-a",
    "close-b",
    "close-reveal",
    "draw",
    "cache-outcome",
    "expire-outcome",
    "challenge",
    "finalize",
    "claim",
    "refund",
    "resume-request",
    "receipt",
    "receipt-hash",
    "stake-hash",
    "case-check-receipt",
];
const ACTIONS: &[(&str, Action)] = &[
    ("close-a", Action::CloseCommitA),
    ("close-b", Action::CloseCommitB),
    ("close-reveal", Action::CloseReveal),
    ("draw", Action::Draw),
    ("cache-outcome", Action::CacheOutcome),
    ("expire-outcome", Action::ExpireOutcome),
    ("challenge", Action::Challenge),
    ("finalize", Action::CloseChallenge),
    ("claim", Action::Claim),
    ("refund", Action::WithdrawRefund),
];

#[cfg(feature = "isolated-moderator")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn isolated_journal_contracts() -> std::result::Result<Array, JsValue> {
    let contracts = Array::new();
    for p in official_sources().map_err(JsValue::from_str)? {
        if p.deployment.chain_id == 10200 {
            contracts.push(&p.deployment.moderation.address.to_ascii_lowercase().into());
        }
    }
    Ok(contracts)
}
fn official_sources() -> Result<Vec<Rc<ModeratorProfile>>> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let current = crate::browser::official::current()?
        .deployment
        .moderation
        .address;
    for (_, p) in crate::browser::official::profiles()? {
        let mut addresses = vec![p.deployment.moderation.address.clone()];
        if let Some(f) = &p.deployment.persistent {
            addresses.extend(f.versions.iter().map(|v| v.moderation.address.clone()));
        }
        for address in addresses {
            if seen.insert((p.deployment.chain_id, address.to_lowercase())) {
                // The primary profile has already been validated. Earlier
                // non-persistent deployments have no version table to search.
                let mut selected = if address.eq_ignore_ascii_case(&p.deployment.moderation.address)
                {
                    p.clone()
                } else {
                    swarm_core::versioning::select(&p, &address).map_err(|e| e.0)?
                };
                if address != current {
                    selected.purpose = swarm_core::ProfilePurpose::ExistingWork;
                }
                out.push(Rc::new(selected));
            }
        }
    }
    Ok(out)
}
fn known_profile(address: &str) -> Result<ModeratorProfile> {
    official_sources()?
        .into_iter()
        .find(|p| {
            p.deployment
                .moderation
                .address
                .eq_ignore_ascii_case(address)
        })
        .map(|p| (*p).clone())
        .ok_or("UNKNOWN_CASE_VERSION")
}
fn case_link(raw: &str) -> Result<(String, Uint256)> {
    let (_, identity) = raw.trim().split_once("#case=").ok_or("INVALID_CASE_LINK")?;
    let (address, number) = identity.split_once('/').ok_or("INVALID_CASE_LINK")?;
    let profile = known_profile(address)?;
    let id = Uint256::decimal(number).map_err(|_| "INVALID_CASE_LINK")?;
    if id == Uint256::ZERO {
        return Err("INVALID_CASE_LINK");
    }
    Ok((profile.deployment.moderation.address, id))
}

fn lookup_case(app: &Rc<RefCell<App>>) -> Result<()> {
    let value = input("case-id").value();
    let (address, id) = if value.contains('#') {
        case_link(&value)?
    } else {
        let id = Uint256::decimal(value.trim()).map_err(|_| "INVALID_CASE_NUMBER")?;
        if id == Uint256::ZERO {
            return Err("INVALID_CASE_NUMBER");
        }
        let address = app
            .borrow()
            .profile
            .as_ref()
            .ok_or("PROFILE_REQUIRED")?
            .deployment
            .moderation
            .address
            .clone();
        (address, id)
    };
    open_known(app, &address, id)
}

fn lookup_error(code: &str) {
    text("lookup-note", match code {
        "REQUEST_BUSY" => "Wait for the current action to finish, then open this case.",
        "UNKNOWN_CASE_VERSION" | "INVALID_CASE_LINK" => "Use a case link from a supported official deployment. This link could not be authenticated.",
        _ => "Enter a case number greater than zero, or paste a complete case link.",
    });
    journey::focus("lookup-note");
}

fn review_finished(s: &CaseSnapshot) -> bool {
    matches!(s.case.phase, 3 | 5 | 6)
        || Uint256::hex(&s.vote.commitment).is_ok_and(|v| v != Uint256::ZERO)
}

// A route is useful before the documents arrive. Only a new authenticated
// snapshot can restore acknowledgements, never the route or the scroll offset.
impl State {
    fn remember_position(&mut self) {
        self.hidden_position = Some(self.restore.capture());
        self.restore.stop();
    }

    fn places(&self) -> impl DoubleEndedIterator<Item = &Interrupted> {
        self.interrupted
            .iter()
            .filter(|place| place.owner == self.review_owner)
    }

    fn take_place(&mut self, key: &str) -> Option<Interrupted> {
        let i = self
            .interrupted
            .iter()
            .position(|s| s.owner == self.review_owner && s.key.key() == key)?;
        Some(self.interrupted.remove(i))
    }

    fn discard_place(&mut self) -> Option<KnownCase> {
        let (source, destination) = self.place_destination.take()?;
        // A background read may have freed a slot while the prompt was open.
        if self
            .places()
            .filter(|s| s.key.key() != destination.key())
            .count()
            > 4
        {
            self.take_place(&source)?;
        }
        Some(destination)
    }

    // Explicit edits win over cached evidence, including when a retry is partial.
    fn record_choice(&mut self, id: &str) {
        let Some(r) = &self.reading else { return };
        let checked = input(id).checked();
        if !checked {
            self.journey.reviewed = false;
        }
        if let Some(old) = self
            .interrupted
            .iter_mut()
            .find(|s| s.owner == self.review_owner && s.reading.same_review(&r.profile, &r.case))
        {
            if id == "content-read" {
                old.content = checked;
            } else {
                old.guidelines = checked;
            }
            if !checked {
                old.reviewed = false;
            }
        }
    }

    fn retire_place(&mut self, key: &str, block: u64, phase: u8) {
        // Completion applies to all readers. A recorded vote only ends this
        // account's review. Never let an older page recreate a retired slot.
        let public_end = matches!(phase, 3 | 5 | 6);
        self.interrupted.retain(|p| {
            (!public_end && p.owner != self.review_owner)
                || p.key.key() != key
                || p.reading.case.source.number > block
        });
        if self.reading.as_ref().is_some_and(|r| {
            r.case.source.number <= block
                && format!("{}-{}", r.profile.deployment.moderation.address, r.case.id) == key
        }) {
            self.restore.invalidate();
            self.reading_only = true;
        }
    }

    // Both public and personal reads can replace a document while it is
    // being read. Remember the passage before the DOM shows a failure.
    fn replace_material(&mut self, next: evidence::VerifiedReview) {
        self.review = None;
        if self.reading.as_ref().is_some_and(|r| r.loses_material(Some(&next))) {
            self.save_place();
        }
        if let Some(reading) = self.reading.as_mut() {
            reading.review = Some(next);
        }
    }

    fn save_place(&mut self) {
        if self.reading_only {
            return;
        }
        let Some(r) = self.reading.clone() else {
            return;
        };
        let key = KnownCase {
            profile: Rc::new(r.profile.clone()),
            id: r.case.id,
        };
        if !matches!(r.case.case.phase, 1 | 2 | 4)
            || self
                .selected
                .as_ref()
                .is_some_and(|e| review_finished(&e.snapshot))
        {
            return;
        }
        let position = self.hidden_position.unwrap_or_else(|| self.restore.capture());
        let prior = self.take_place(&key.key());
        if let Some(mut old) = prior {
            let same = old.reading.same_review(&r.profile, &r.case);
            if !self.case_current || (same && old.has_more_evidence(&r, self.review.as_ref())) {
                // Keep stronger evidence and the latest usable reading position independently.
                if same {
                    let ownership = self.case_current
                        && self.selected.as_ref().is_some_and(|e| matches!(e.removal_status, Some(Ok(_))));
                    old.position.update(position, &r, ownership);
                    // A partial result may add a document missing from the older
                    // display. Combining text must never combine permissions.
                    if let (Some(saved), Some(latest)) = (&mut old.reading.review, r.review) {
                        if latest.metadata.is_some() {
                            saved.metadata = latest.metadata;
                            saved.metadata_error = None;
                        }
                        if latest.guidelines_text.is_some() {
                            saved.guidelines_text = latest.guidelines_text;
                            saved.guidelines_error = None;
                        }
                    }
                    if self.case_current && self.review.is_none() {
                        old.binding = None;
                    }
                }
                self.interrupted.push(old);
                return;
            }
        }
        self.interrupted.push(Interrupted {
            key,
            owner: self.review_owner.clone(),
            reading: r,
            binding: self.review.clone(),
            guidelines: self.selected.is_some() && input("guidelines-read").checked(),
            content: self.selected.is_some() && input("content-read").checked(),
            reviewed: self.selected.is_some() && self.journey.reviewed,
            position,
        });
    }

    // Retain positions in this page only. A disconnected session cannot use
    // another account's review, and public reads never acquire its binding.
    pub(super) fn disconnect_reviews(&mut self) {
        self.save_place();
        self.clear_context();
        position::reset_visible();
        self.journey.follow_case = self.resume.as_ref().map(|route| route.id);
    }

    pub(super) fn attach_reviews(&mut self, account: &str, chain: u64) {
        self.review_owner = Some((account.to_owned(), chain));
    }
}

// Only the current reader's paused reviews count. The destination occupies
// the active position, including while its evidence is being checked.
fn prepare_switch(app: &Rc<RefCell<App>>, destination: KnownCase) -> bool {
    let mut a = app.borrow_mut();
    let c = &mut a.controls;
    c.save_place();
    c.place_destination = None;
    let target = destination.key();
    let mut paused = c.places().rev().filter(|p| p.key.key() != target);
    let Some(outgoing) = paused.next().map(|s| s.key.clone()) else {
        return true;
    };
    if paused.count() < 4 {
        return true;
    }
    text("place-question", &format!(
        "Four reviews are saved. Open case {} and discard your reading position and checks for case {}? Saved votes and transactions are unaffected.",
        destination.id, outgoing.id
    ));
    c.place_destination = Some((outgoing.key(), destination));
    let dialog = element("place-limit").unchecked_into::<web_sys::HtmlDialogElement>();
    drop(a);
    restore_current_url(app);
    let _ = dialog.show_modal();
    false
}
fn resume_review(app: &Rc<RefCell<App>>) {
    let mut a = app.borrow_mut();
    let c = &mut a.controls;
    let Some(current) = c.reading.as_ref() else {
        return;
    };
    let key = format!(
        "{}-{}",
        current.profile.deployment.moderation.address, current.case.id
    );
    let Some(checkpoint) = c
        .places()
        .find(|s| s.key.key() == key)
        .or_else(|| {
            c.interrupted
                .iter()
                .find(|s| s.owner.is_none() && s.key.key() == key)
        })
        .cloned()
    else {
        return;
    };
    if c.selected.is_some() && !c.case_current {
        return;
    }

    let previous = &checkpoint.reading;
    if !previous.same_material(&current.profile, &current.case) {
        return;
    }
    let case = &current.case.case;
    let same_question = previous.same_review(&current.profile, &current.case);
    let same_task = same_question
        && c.case_current
        && c.selected.as_ref().is_some_and(|e| {
            let s = &e.snapshot;
            s.case_id == current.case.id
                && s.case.challenges == case.challenges
                && Uint256::hex(&s.vote.commitment) == Ok(Uint256::ZERO)
        });
    // A refresh must not replay older checkboxes over edits on this page.
    let resume = same_task && c.selected.as_ref().is_some_and(review_opportunity);
    if same_task && c.review.is_some() {
        if resume && !checkpoint.has_more_evidence(current, c.review.as_ref()) {
            c.take_place(&key);
        }
        return;
    }
    // Read-only fallback can restore documents without consuming the checkpoint.
    if resume {
        c.take_place(&key);
    }
    let saved = checkpoint;
    let previous = saved.reading;
    let current = c.reading.as_ref().unwrap();
    let case = &current.case.case;
    if let Ok(url) = evidence::content_url(&current.profile, &case.content_hash) {
        let _ = element("content-link").set_attribute("href", &url);
    }
    if let Some(review) = previous.review {
        if let Some(m) = &review.metadata {
            text("metadata-summary", &m.title);
            text("metadata", &view::metadata(m));
        }
        if let Some(g) = &review.guidelines_text {
            text("guidelines", g);
        }
        // A partial read can preserve a checked document, but never grants
        // action readiness until the complete binding has been rebuilt.
        if same_task && saved.owner == c.review_owner {
            input("content-read").set_checked(saved.content);
            input("guidelines-read")
                .set_checked(saved.guidelines && review.guidelines_text.is_some());
            if let Some(b) = saved.binding.filter(|b| {
                b.guidelines_valid
                    && b.metadata_valid
                    && b.case_id == current.case.id
                    && b.round == case.challenges
                    && b.content_hash == case.content_hash
                    && b.meta_hash == case.meta_hash
                    && b.guidelines_hash == current.profile.deployment.guidelines.hash
                    && review.metadata.is_some()
                    && review.guidelines_text.is_some()
            }) {
                c.review = Some(b);
                c.journey.reviewed = saved.reviewed;
            }
        }
        if let Some(r) = c.reading.as_mut() {
            r.review = Some(review);
        }
    } else if same_task && saved.owner == c.review_owner {
        input("content-read").set_checked(saved.content);
    }
    if !same_question || (c.selected.is_some() && !same_task) {
        // A reveal, settlement or changed question takes visual priority.
        return;
    }
    drop(a);
    render(&app.borrow());
    position::start(app, saved.position);
}
fn reopen_case(app: &Rc<RefCell<App>>, id: Uint256) {
    let profile = app.borrow().profile.clone();
    if let Some(p) = profile {
        if let Err(code) = open_known(app, &p.deployment.moderation.address, id) {
            lookup_error(code);
        }
    }
}

fn open_known(app: &Rc<RefCell<App>>, address: &str, id: Uint256) -> Result<()> {
    if app.borrow().busy || app.borrow().controls.pending.is_some() {
        return Err("REQUEST_BUSY");
    }
    let profile = known_profile(address)?;
    if !prepare_switch(
        app,
        KnownCase {
            profile: Rc::new(profile.clone()),
            id,
        },
    ) {
        return Ok(());
    }
    open_destination(app, profile, id)
}

fn open_destination(app: &Rc<RefCell<App>>, profile: ModeratorProfile, id: Uint256) -> Result<()> {
    {
        let mut a = app.borrow_mut();
        if a.profile.as_ref().is_none_or(|p| {
            p.deployment.moderation.address != profile.deployment.moderation.address
        }) {
            // A new case source invalidates pending evidence, never the encrypted
            // vault. Every vote lookup and send remains bound to chain/contract/voter.
            a.wallet.epoch = a.wallet.epoch.wrapping_add(1);
            a.controls.moderator = None;
            a.controls.staking = Default::default();
            a.controls.last_transaction = None;
            a.controls.awaiting_wallet = None;
            a.controls.reloading_journal = false;
            a.controls.retries.retain(|_, f| !f.running);
            clear_transaction();
            a.controls
                .work_epoch
                .set(a.controls.work_epoch.get().wrapping_add(1));
            a.controls.work_loading = false;
            a.controls.selected = None;
            a.controls.review = None;
            a.controls.case_current = false;
            a.controls.pending = None;
            a.controls.changing = None;
            a.controls.reading = None;
            a.controls.journey.reviewed = false;
            if a.wallet.chain != Some(profile.deployment.chain_id) {
                a.wallet.connected = false;
            }
            a.profile = Some(profile.clone());
        }
    }
    crate::browser::versions::populate(&profile.deployment);
    dispatch(app.clone(), Command::Open(id));
    Ok(())
}

async fn open_public(app: &Rc<RefCell<App>>, id: Uint256) -> Result<String> {
    let profile = app.borrow().profile.clone().ok_or("PROFILE_REQUIRED")?;
    let token = app.borrow().controls.case_epoch.clone();
    let generation = token.get();
    let revision = app.borrow().controls.journey.revision;
    let case = evidence::read_public_case(&profile, id).await?;
    if token.get() != generation {
        return Err("CONTEXT_CHANGED");
    }
    let retained = {
        let mut a = app.borrow_mut();
        let c = &mut a.controls;
        c.selected = None;
        c.case_current = false;
        c.review = None;
        let previous = c.reading.take().filter(|r| r.same_material(&profile, &case));
        let retained = previous.is_some();
        if !retained {
            element("content-link").remove_attribute("href").unwrap();
            text("metadata", "");
            text("guidelines", "");
        }
        c.reading = Some(Reading {
            profile: profile.clone(),
            case: case.clone(),
            review: previous.and_then(|r| r.review),
        });
        c.public_stale = false;
        c.reading_only = false;
        c.journey.follow_case = Some(id);
        retained
    };
    if app.borrow().controls.journey.revision == revision
        && app.borrow().controls.journey.view != journey::View::Case
    {
        journey::show(app, journey::View::Case, false);
    }
    if !retained && app.borrow().controls.journey.view == journey::View::Case {
        resume_review(app);
    }
    let complete = app
        .borrow()
        .controls
        .reading
        .as_ref()
        .and_then(|r| r.review.as_ref())
        .is_some_and(|r| r.metadata.is_some() && r.guidelines_text.is_some());
    if !complete {
        load_case_material(app, None);
    }
    Ok(notice(
        "Case verified. Review material loads separately; no wallet is needed to read it.",
    ))
}
// Recheck the same public page in place. Only a different route needs a
// blank loading screen. Retire outstanding reads before starting the retry.
fn begin_lookup(app: &Rc<RefCell<App>>, id: Uint256) {
    let mut a = app.borrow_mut();
    let retry = a.controls.journey.view == journey::View::Case
        && a.controls.selected.is_none()
        && a.controls.reading.as_ref().zip(a.profile.as_ref()).is_some_and(|(r, p)| {
            r.case.id == id && deployment_id(&r.profile) == deployment_id(p)
        });
    if !retry {
        drop(a);
        begin_case(app, id);
        return;
    }
    let c = &mut a.controls;
    c.case_epoch.set(c.case_epoch.get().wrapping_add(1));
    c.public_stale = true;
    c.case_loading = true;
    c.review_loading = false;
    c.review = None;
    c.case_current = false;
    if c.reading_only {
        c.restore.arm();
    } else {
        c.restore.stop();
    }
    render(&a);
}

fn begin_case(app: &Rc<RefCell<App>>, id: Uint256) {
    let token = app.borrow().controls.case_epoch.clone();
    token.set(token.get().wrapping_add(1));
    {
        let mut a = app.borrow_mut();
        // Advance the suggestion mix on a deliberate case change, never on a timer.
        if a.controls.selected.as_ref().is_some_and(|e| e.snapshot.case_id != id) {
            a.controls.suggestion_turn = a.controls.suggestion_turn.wrapping_add(1);
        }
        a.controls.pending_import = None;
        a.controls.public_stale = false;
        a.controls.hidden_position = None;
        a.controls.reading_only = false;
        a.controls.reading = None;
        a.controls.selected = None;
        a.controls.case_current = false;
        a.controls.review = None;
        a.controls.case_loading = true;
        a.controls.review_loading = false;
        a.controls.journey.reviewed = false;
        a.controls.journey.follow_case = Some(id);
    }
    input("guidelines-read").set_checked(false);
    input("content-read").set_checked(false);
    input("case-id").set_value(&id.to_decimal());
    element("content-link").remove_attribute("href").unwrap();
    position::Position::default().expand();
    let _ = element("review-documents").set_attribute("open", "");
    element("guidelines").set_scroll_top(0);
    element("removal-topics").set_scroll_top(0);
    text("metadata", "Loading this case's description…");
    text("guidelines", "Loading verified guidelines…");
    text("metadata-summary", "");
    reset_backup_picker();
    journey::show(app, journey::View::Case, true);
    for id in ["workspace-alert", "workspace-return"] {
        journey::hidden(id, true);
        text(id, "");
    }
    app.borrow().controls.restore.begin();
    text("case-note", "Checking this case…");
}
fn launch_public_case(app: Rc<RefCell<App>>, id: Uint256) {
    begin_lookup(&app, id);
    read_public(app, id);
}

fn read_public(app: Rc<RefCell<App>>, id: Uint256) {
    let token = app.borrow().controls.case_epoch.clone();
    let generation = token.get();
    spawn_local(async move {
        let result = open_public(&app, id).await;
        if token.get() != generation {
            return;
        }
        finish_public_read(&app, result, id);
    });
}

fn finish_public_read(app: &Rc<RefCell<App>>, result: Result<String>, id: Uint256) {
        app.borrow_mut().controls.case_loading = false;
        match result {
            Ok(message) => text("case-note", &message),
            Err(_) if app.borrow().controls.reading.is_some() => text(
                "case-note",
                "Could not refresh this case. The previous public material is still readable. Retry when ready.",
            ),
            Err("VERIFIED_CASE_NOT_FOUND") => text(
                "case-note",
                &format!(
                    "Case {id} was not found in the selected deployment at this check. Retry or return to change the case number."
                ),
            ),
            Err(_) => text("case-note", "Could not verify this case. Retry the lookup. A failed check does not mean the case is missing."),
        }
        render(&app.borrow());
}

// Review material is independent of opening a verified case. It never supplies
// signing authority, and an old read cannot attach to a different case opening.
fn load_case_material(app: &Rc<RefCell<App>>, session: Option<Session>) {
    {
        let a = app.borrow();
        if let Some(url) = a.controls.reading.as_ref().and_then(|reading| {
            evidence::content_url(&reading.profile, &reading.case.case.content_hash).ok()
        }) {
            let _ = element("content-link").set_attribute("href", &url);
        }
    }
    let (reading, token, generation) = {
        let mut a = app.borrow_mut();
        let Some(reading) = a.controls.reading.clone() else {
            return;
        };
        if a.controls.review_loading {
            return;
        }
        a.controls.review_loading = true;
        (
            reading,
            a.controls.case_epoch.clone(),
            a.controls.case_epoch.get(),
        )
    };
    text(
        "review-note",
        "Loading description and verified guidelines…",
    );
    render(&app.borrow());
    let app = app.clone();
    spawn_local(async move {
        let result = if let Some(session) = session {
            load_review(&app, &session).await
        } else {
            let live = token.clone();
            let status = token.clone();
            match evidence::load_review(
                &reading.profile,
                &reading.case.case.meta_hash,
                &reading.case.topics,
                evidence::guidelines(&reading.profile).await,
                move || live.get() == generation,
                move |message| {
                    if status.get() == generation {
                        text("metadata-summary", &message);
                    }
                },
            )
            .await
            {
                Ok(review) if token.get() == generation => {
                    let message = if review.metadata.is_some() && review.guidelines_text.is_some() {
                        "Description and guidelines verified."
                    } else {
                        "Some review material could not be verified. Retry its read before deciding."
                    };
                    app.borrow_mut().controls.replace_material(review);
                    Ok(message.into())
                }
                Ok(_) => Err("CANCELLED"),
                Err(e) => Err(e),
            }
        };
        if token.get() != generation {
            return;
        }
        app.borrow_mut().controls.review_loading = false;
        text("review-note", &result.unwrap_or_else(view::error));
        app.borrow_mut().controls.home_dirty = true;
        render(&app.borrow());
        position::adjust(&app.borrow());
        flush_home(&app);
    });
}
pub(super) fn resume_public_browse(app: &Rc<RefCell<App>>) {
    let a = app.borrow();
    if a.wallet.connected || a.controls.journey.view != journey::View::Home {
        return;
    }
    if a.controls.home_paused {
        text("discovery-note", "Public case discovery is paused. Resume it in Discovery settings.");
        return;
    }
    drop(a);
    text("discovery-note", "Finding public cases…");
    discover(app, false);
}

pub(super) fn start_home(app: &Rc<RefCell<App>>) {
    app.borrow_mut().controls.home_dirty = true;
    flush_home(app);
    discover(app, false);
    if !app.borrow().controls.work_loading {
        refresh_work(app, true);
    }
}
fn remember_case(app: &Rc<RefCell<App>>, id: Uint256) {
    let profile = app.borrow().profile.clone();
    if let Some(profile) = profile {
        let route = format!("#case={}/{}", profile.deployment.moderation.address, id);
        if web_sys::window()
            .unwrap()
            .location()
            .hash()
            .unwrap_or_default()
            != route
        {
            if let Ok(history) = web_sys::window().unwrap().history() {
                let _ = history.push_state_with_url(&JsValue::NULL, "", Some(&route));
            }
        }
        app.borrow_mut().controls.resume = Some(KnownCase {
            profile: Rc::new(profile),
            id,
        });
    }
}
fn restore_current_url(app: &Rc<RefCell<App>>) {
    let a = app.borrow();
    let route = a
        .controls
        .resume
        .as_ref()
        .filter(|_| a.controls.journey.view == journey::View::Case)
        .map(|r| format!("#case={}/{}", r.profile.deployment.moderation.address, r.id))
        .unwrap_or_else(|| "#home".into());
    if let Ok(history) = web_sys::window().unwrap().history() {
        let _ = history.replace_state_with_url(&JsValue::NULL, "", Some(&route));
    }
}

pub(super) fn restore_route(app: &Rc<RefCell<App>>) {
    if app.borrow().controls.journey.view == journey::View::Home
        && web_sys::window()
            .unwrap()
            .location()
            .hash()
            .is_ok_and(|h| h.is_empty())
    {
        return;
    }
    let hash = web_sys::window()
        .unwrap()
        .location()
        .hash()
        .unwrap_or_default();
    if let Some(raw) = hash.strip_prefix("#case=") {
        if app.borrow().busy {
            restore_current_url(app);
            text(
                "activity",
                "The current request is still running. Its case remains selected.",
            );
            return;
        }
        {
            let mut a = app.borrow_mut();
            a.controls.pending = None;
            a.controls.journey.operation = None;
        clear_action_review();
        }
        let result = case_link(&format!("#case={raw}"))
            .and_then(|(contract, id)| open_known(app, &contract, id));
        if let Err(code) = result {
            journey::show(app, journey::View::Home, false);
            lookup_error(code);
        }
        return;
    }
    journey::show(app, journey::View::Home, false);
}
pub(super) fn source_changed(app: &Rc<RefCell<App>>) {
    let mut a = app.borrow_mut();
    a.controls.resume = None;
    a.controls.reading = None;
    a.controls
        .case_epoch
        .set(a.controls.case_epoch.get().wrapping_add(1));
    a.controls.journey.reviewed = false;
}
// Retire pre-hide work and discovery callbacks, leaving case review, the
// transaction journal and private recovery untouched.
pub(super) fn visibility_changed(app: &Rc<RefCell<App>>) {
    let hidden = document().hidden();
    {
        let mut a = app.borrow_mut();
        let c = &mut a.controls;
        c.visibility.changed();
        c.interrupt_monitoring(false);
        c.discovery_epoch
            .set(c.discovery_epoch.get().wrapping_add(1));
        c.discovery_loading = false;
        c.title_loading = false;
        if c.selected.is_some() {
            c.case_current = false;
        }
        c.work_pass = 0;
        c.poll_turn = 1;
    }
    journey::elapsed(&app.borrow());
    if !hidden {
        if !app.borrow().busy && app.borrow().controls.pending.is_none() {
            render(&app.borrow());
        }
        poll_visible(app);
    }
}
fn flush_home(app: &Rc<RefCell<App>>) {
    let (revision, interaction, dirty) = {
        let a = app.borrow();
        (
            a.controls.journey.revision,
            a.controls.journey.interaction.get(),
            // Recommendations can expire between reads, even when no new
            // discovery page has arrived. Keep the existing interaction guard.
            a.controls.home_dirty || a.controls.journey.view == journey::View::Case,
        )
    };
    let card_focused = document().active_element().is_some_and(|e| {
        e.closest("#waiting-list, #work-list, #browse-list, #completed-list, #later-list, #workspace-return, #workspace-alert")
            .ok()
            .flatten()
            .is_some()
    });
    let hovering = document()
        .query_selector(
            ".work-card:hover, #workspace-return button:hover, #workspace-alert button:hover",
        )
        .ok()
        .flatten()
        .is_some();
    if dirty && !hovering && !card_focused && poll_owns_ui(app, revision, interaction) {
        if app.borrow().controls.journey.view == journey::View::Home {
            let _ = journey::work_rows(&app.borrow());
            journey::browse_rows(&app.borrow());
        }
        journey::continuation(&app.borrow());
        app.borrow_mut().controls.home_dirty = false;
        if app.borrow().controls.journey.view == journey::View::Home {
            render(&app.borrow());
        }
    } else {
        journey::urgent(&app.borrow());
    }
}
// Advance only from an authenticated page. Keep failed and displaced IDs
// in service order, independent of case number. No cached row grants access.
fn accept_discovery(
    c: &mut State,
    profile: &ModeratorProfile,
    who: Option<&str>,
    page: evidence::CasePage,
    progress: evidence::Arrivals,
    manual: bool,
    cursor: Option<Uint256>,
    now: u64,
) -> bool {
    let mut new_vote = false;
    if manual {
        c.page_start = cursor;
        c.next = page.next_cursor;
        c.browse.clear();
    }
    if !manual || !c.discovery_checked {
        c.scan_cursor = page.next_cursor;
        c.arrivals = progress;
    }
    c.discovery_checked = true;
    // A lower authenticated head must not leave nonexistent IDs at the
    // front of the schedule. A failed whole batch never reaches this point.
    c.opportunities.retain(|r| r.public.id <= progress.newest);
    c.browse.retain(|r| r.public.id <= progress.newest);
    c.rechecks.retain(|job| job.id <= progress.newest);
    let mut failures = page.failed.clone();
    failures.extend(
        page.cases
            .iter()
            .filter(|r| r.personal.as_ref().is_some_and(|p| p.uncertain))
            .map(|r| r.public.id),
    );
    let mut repeat = Vec::new();
    c.rechecks.retain(|job| {
        if job.failed() && page.checked.contains(&job.id) {
            if failures.remove(&job.id) {
                repeat.push(*job);
            }
            return false;
        }
        !failures.contains(&job.id)
    });
    for mut job in repeat {
        job.failures = job.failures.saturating_add(1);
        job.at = now.saturating_add(15 << (job.failures - 1).min(3));
        c.rechecks.push_back(job);
    }
    // Allow one newcomer per saturated pass. Only a case that already
    // received a retry can yield its slot. Prefer the most retried case.
    if !failures.is_empty() && c.rechecks.iter().filter(|r| r.failed()).count() == journey::POOL {
        let victim = c
            .rechecks
            .iter()
            .enumerate()
            .filter(|(_, r)| r.failures > 1)
            .max_by_key(|(_, r)| (r.failures, r.at))
            .map(|(i, _)| i);
        if let Some(old) = victim.and_then(|i| c.rechecks.remove(i)) {
            // Losing the failure marker must never revive cached eligibility.
            c.browse.retain(|r| r.public.id != old.id);
            c.opportunities.retain(|r| r.public.id != old.id);
            c.scan_limited = true;
        }
    }
    for id in failures.into_iter().rev() {
        let deadline = c
            .opportunities
            .iter()
            .chain(&c.browse)
            .chain(&page.cases)
            .find(|r| r.public.id == id)
            .map_or(0, |r| r.public.case.phase_deadline);
        c.schedule(Recheck {
            id,
            at: now.saturating_add(15),
            deadline,
            failures: 1,
        });
    }
    let mut visible = Vec::new();
    c.browse.retain(|r| {
        if !page.checked.contains(&r.public.id) {
            return true;
        }
        if page.failed.contains(&r.public.id) {
            return c
                .rechecks
                .iter()
                .any(|job| job.failed() && job.id == r.public.id);
        }
        visible.push(r.public.id);
        false
    });
    // Expiry makes a suggestion ineligible for display as current,
    // but it may still need a read (especially at a widening boundary).
    c.opportunities
        .retain(|r| !page.checked.contains(&r.public.id));
    for row in page.cases {
        let id = row.public.id;
        if matches!(row.public.case.phase, 3 | 5 | 6)
            || row.personal.as_ref().is_some_and(|e| review_finished(&e.snapshot))
        {
            c.retire_place(&format!("{}-{}", profile.deployment.moderation.address, id), row.public.source.number, row.public.case.phase);
        }
        if let Some(e) = row.personal.as_ref().filter(|e| {
            !e.snapshot.vote.settled
                && Uint256::hex(&e.snapshot.vote.commitment).is_ok_and(|v| v != Uint256::ZERO)
        }) {
            new_vote |= c.observed_votes.insert(id);
            let key = KnownCase {
                profile: Rc::new(profile.clone()),
                id,
            };
            c.record_work(key, Ok(e.clone()));
        }
        if matches!(row.public.case.phase, 1 | 2 | 4)
            && row.public.source.timestamp < row.public.case.phase_deadline
        {
            c.opportunities.push(row.clone());
        }
        if manual || visible.contains(&id) || c.page_start.is_none() && c.browse.len() < 24 {
            c.browse.push(row);
        }
    }
    journey::retain_opportunities(c, who, now, &page.checked);
    new_vote
}

// Only IDs and scheduling hints survive displacement. A zero count is
// ordinary reconsideration. A positive count also blocks cached eligibility.
#[derive(Clone, Copy)]
struct Recheck {
    id: Uint256,
    at: u64,
    deadline: u64,
    failures: u8,
}

impl Recheck {
    fn failed(&self) -> bool {
        self.failures != 0
    }

    fn row(r: &evidence::Opportunity, refresh: bool) -> Self {
        let checked = r.public.source.timestamp;
        let deadline = r.public.case.phase_deadline;
        let age = checked.saturating_add(30);
        // A boundary already covered by this evidence is not a new event.
        let widen = r
            .personal
            .as_ref()
            .and_then(|p| p.next_widen)
            .filter(|t| *t > checked);
        let at = if deadline <= checked {
            age
        } else if refresh {
            age.min(widen.unwrap_or(deadline)).min(deadline)
        } else {
            widen.unwrap_or(0).min(deadline)
        };
        Self {
            id: r.public.id,
            at,
            deadline,
            failures: 0,
        }
    }
}

impl State {
    fn failed(&self, id: Uint256) -> bool {
        self.rechecks.iter().any(|r| r.id == id && r.failed())
    }

    fn schedule(&mut self, job: Recheck) {
        if self.rechecks.iter().any(|r| r.id == job.id) {
            return;
        }
        if self
            .rechecks
            .iter()
            .filter(|r| r.failed() == job.failed())
            .count()
            >= journey::POOL
        {
            self.scan_limited = true;
            return;
        }
        self.rechecks.push_back(job);
    }
}

fn discovery_watch(c: &State, now: u64) -> Vec<Uint256> {
    let mut seen = BTreeSet::new();
    let mut waiting = Vec::new();
    let mut retries = Vec::new();
    for job in &c.rechecks {
        // A future widening must not mask an earlier visible-card refresh.
        // A failed read, however, must respect its retry delay.
        if job.failed() || job.at <= now {
            seen.insert(job.id);
        }
        if job.at <= now {
            if job.failed() {
                retries.push(*job);
            } else {
                waiting.push(*job);
            }
        }
    }
    let mut refresh = c
        .browse
        .iter()
        .chain(&c.opportunities)
        .filter(|r| matches!(r.public.case.phase, 1..=4) && seen.insert(r.public.id))
        .map(|r| Recheck::row(r, true))
        .filter(|r| r.at <= now)
        .collect::<Vec<_>>();
    refresh.sort_by_key(|r| (r.at, r.deadline));
    // Give imminent windows early service, while retaining turns for older
    // reads in every group. Repeated failures cannot consume all spare reads.
    let mut urgent = waiting
        .iter()
        .chain(&refresh)
        .chain(&retries)
        .filter(|r| r.deadline > now && r.deadline - now <= 300)
        .copied()
        .collect::<Vec<_>>();
    // A deadline from a failed read is historical. It cannot take the
    // urgent slots ahead of a verified window that is ready to recheck.
    urgent.sort_by_key(|r| (r.failed(), r.deadline));
    urgent.truncate(4);
    // Expedite one first retry. The other turns stay in service order.
    if let Some(i) = retries.iter().rposition(|r| r.failures == 1) {
        retries[..=i].rotate_right(1);
    }
    retries.truncate(4);
    let mut lanes = [
        urgent.iter(),
        refresh.iter(),
        waiting.iter(),
        retries.iter(),
    ];
    let mut watch = Vec::new();
    loop {
        let before = watch.len();
        for lane in [0, 1, 2, 1, 3] {
            if let Some(r) = lanes[lane].find(|r| !watch.contains(&r.id)) {
                watch.push(r.id);
                if watch.len() == evidence::WATCH_LIMIT {
                    return watch;
                }
            }
        }
        if watch.len() == before {
            return watch;
        }
    }
}

fn discover(app: &Rc<RefCell<App>>, more: bool) {
    let Ok(profile) = crate::browser::official::current() else {
        text(
            "discovery-note",
            "Official case list unavailable. Reload to retry.",
        );
        return;
    };
    let (token, generation, who, cursor, watch, manual, arrivals) = {
        let mut a = app.borrow_mut();
        let who = a.wallet.account.clone().filter(|_| a.wallet.connected);
        let c = &mut a.controls;
        if c.home_paused || c.discovery_loading {
            return;
        }
        let manual = more || !c.discovery_checked;
        let cursor = if more {
            c.next
        } else if manual {
            None
        } else {
            c.scan_cursor
        };
        let watch = if manual {
            Vec::new()
        } else {
            discovery_watch(c, journey::wall())
        };
        c.discovery_loading = true;
        (
            c.discovery_epoch.clone(),
            c.discovery_epoch.get(),
            who,
            cursor,
            watch,
            manual,
            c.arrivals,
        )
    };
    if manual {
        text("discovery-note", "Finding cases…");
    }
    let closed = input("include-closed-cases").checked();
    let app = app.clone();
    spawn_local(async move {
        let result = evidence::list_cases(
            &profile,
            who.as_deref(),
            cursor,
            &watch,
            closed,
            manual,
            arrivals,
        )
        .await;
        if token.get() != generation {
            return;
        }
        let mut a = app.borrow_mut();
        let c = &mut a.controls;
        c.discovery_loading = false;
        c.discovery_error = result.is_err();
        let new_vote = result.is_ok_and(|(page, progress)| {
            accept_discovery(
                c,
                &profile,
                who.as_deref(),
                page,
                progress,
                manual,
                cursor,
                journey::wall(),
            )
        });
        c.home_dirty = true;
        drop(a);
        if new_vote {
            refresh_work(&app, true);
        }
        flush_home(&app);
        load_titles(&app);
    });
}

// Only verified summaries are retained. A title never grants review or vote permission.
fn load_titles(app: &Rc<RefCell<App>>) {
    let (todo, token, generation) = {
        let a = app.borrow();
        let c = &a.controls;
        if c.title_loading || c.home_paused || document().hidden() {
            return;
        }
        let Ok(profile) = crate::browser::official::current() else {
            return;
        };
        let profile = Rc::new(profile);
        let mut seen = BTreeSet::new();
        let mut personal = c
            .work
            .iter()
            .filter_map(|(key, r)| {
                let e = r.value.as_ref().ok()?;
                if e.snapshot.vote.settled {
                    return None;
                }
                Some((
                    view::work_order(&e.snapshot, e.eligibility),
                    key.profile.clone(),
                    e.snapshot.case.meta_hash.clone(),
                    e.topics.clone(),
                ))
            })
            .collect::<Vec<_>>();
        personal.sort_by_key(|(order, ..)| *order);
        let cards = journey::rank(&a, c.journey.view == journey::View::Case)
            .into_iter()
            .map(|r| {
                (
                    profile.clone(),
                    r.public.case.meta_hash.clone(),
                    r.public.topics.clone(),
                )
            });
        let current = c.reading.as_ref().map(|r| &r.case.case.meta_hash);
        let mut personal = personal.into_iter().map(|(_, p, h, t)| (p, h, t));
        let first = personal.by_ref().take(4).collect::<Vec<_>>();
        let todo = first
            .into_iter()
            .chain(cards)
            .chain(personal)
            .filter(|(_, h, _)| {
                Some(h) != current
                    && !c.titles.contains_key(h)
                    && c.title_retry
                        .get(h)
                        .is_none_or(|until| *until <= clock_ms())
                    && seen.insert(h.clone())
            })
            .take(8)
            .collect::<Vec<_>>();
        (todo, c.discovery_epoch.clone(), c.discovery_epoch.get())
    };
    if todo.is_empty() {
        return;
    }
    app.borrow_mut().controls.title_loading = true;
    let app = app.clone();
    spawn_local(async move {
        for group in todo.chunks(2) {
            if token.get() != generation || document().hidden() {
                break;
            }
            let reads = group.iter().map(|(profile, hash, topics)| {
                let live = token.clone();
                let weak = Rc::downgrade(&app);
                let identity = hash.clone();
                async move {
                    let bytes = crate::browser::transport::read_swarm_resource(
                        profile,
                        hash,
                        move || {
                            live.get() == generation
                                && !document().hidden()
                                && weak.upgrade().is_some_and(|a| {
                                    let a = a.borrow();
                                    !a.controls.home_paused
                                        && a.controls
                                            .reading
                                            .as_ref()
                                            .is_none_or(|r| r.case.case.meta_hash != identity)
                                })
                        },
                        |_| {},
                    )
                    .await
                    .ok()?;
                    let m = swarm_core::review::parse_metadata(&bytes, hash, topics).ok()?;
                    Some((
                        hash.clone(),
                        (
                            m.title,
                            format!("{} · {}", m.entry_type, m.topics.join(" · ")),
                            topics.clone(),
                        ),
                    ))
                }
            });
            let results = futures_util::future::join_all(reads).await;
            if token.get() != generation {
                return;
            }
            for ((_, key, _), result) in group.iter().zip(results) {
                let Some((hash, value)) = result else {
                    let mut a = app.borrow_mut();
                    let retries = &mut a.controls.title_retry;
                    retries.retain(|_, until| *until > clock_ms());
                    if retries.len() < 64 {
                        retries.insert(key.clone(), clock_ms() + 60000.0);
                    }
                    continue;
                };
                let mut a = app.borrow_mut();
                let c = &mut a.controls;
                if c.titles.len() >= 64 {
                    c.titles.pop_first();
                }
                c.title_retry.remove(&hash);
                c.titles.insert(hash, value);
                c.home_dirty = true;
            }
            flush_home(&app);
        }
        if token.get() == generation {
            app.borrow_mut().controls.title_loading = false;
        }
    });
}
fn refresh_work(app: &Rc<RefCell<App>>, reset: bool) {
    if document().hidden() {
        return;
    }
    if reset {
        let mut a = app.borrow_mut();
        a.controls
            .work_epoch
            .set(a.controls.work_epoch.get().wrapping_add(1));
        a.controls.work_loading = false;
    }
    if !app.borrow().wallet.connected || app.borrow().controls.work_loading {
        return;
    }
    let (who, wallet_epoch, vault, token) = {
        let a = app.borrow();
        (
            a.wallet.account.clone().unwrap(),
            a.wallet.epoch,
            a.vault.clone(),
            a.controls.work_epoch.clone(),
        )
    };
    let generation = token.get();
    let vault_generation = vault.generation();
    let prepare = || -> Result<(Vec<KnownCase>, usize, bool)> {
        let mut incomplete = false;
        let votes = if vault.is_unlocked() {
            vault.list_votes().unwrap_or_else(|_| {
                incomplete = true;
                Vec::new()
            })
        } else {
            Vec::new()
        };
        let mut known = Vec::new();
        let sources = official_sources()?;
        let unknown = votes
            .iter()
            .filter(|v| {
                v.voter.eq_ignore_ascii_case(&who)
                    && !sources.iter().any(|p| {
                        v.chain_id == p.deployment.chain_id.to_string()
                            && v.contract
                                .eq_ignore_ascii_case(&p.deployment.moderation.address)
                    })
            })
            .count();
        for profile in sources {
            let mut ids = BTreeSet::new();
            for v in &votes {
                if v.voter.eq_ignore_ascii_case(&who)
                    && v.chain_id == profile.deployment.chain_id.to_string()
                    && v.contract
                        .eq_ignore_ascii_case(&profile.deployment.moderation.address)
                {
                    match Uint256::decimal(&v.case_id) {
                        Ok(id) if id != Uint256::ZERO => {
                            ids.insert(id);
                        }
                        _ => incomplete = true,
                    }
                }
            }
            match workflow::public_case_ids(&profile, &who) {
                Ok(public) => ids.extend(public),
                Err(_) => incomplete = true,
            }
            if profile.purpose.is_standard() {
                ids.extend(app.borrow().controls.observed_votes.iter().copied());
            }
            known.extend(ids.into_iter().map(|id| KnownCase {
                profile: profile.clone(),
                id,
            }));
        }
        Ok((known, unknown, incomplete))
    };
    if reset || app.borrow().controls.work_ids.is_empty() {
        match prepare() {
            Ok((mut known, unknown, incomplete)) => {
                let mut a = app.borrow_mut();
                let c = &mut a.controls;
                c.incomplete_sources = incomplete;
                // A temporary vault or journal failure cannot establish that a
                // previously known vote disappeared. Keep its independent RPC check.
                known.reverse();
                monitor::merge_queue(
                    &mut c.work_ids,
                    known
                        .into_iter()
                        .chain(c.work.iter().map(|(k, _)| k.clone())),
                    KnownCase::key,
                );
                c.unknown_work = unknown;
                c.work_error = incomplete || c.work.iter().any(|(_, d)| d.failed());
                c.home_dirty = true;
            }
            Err(_) => {
                app.borrow_mut().controls.incomplete_sources = true;
                app.borrow_mut().controls.work_error = true;
                text(
                    "work-note",
                    "Saved records unavailable. Keep your backups and retry.",
                );
                render(&app.borrow());
                return;
            }
        }
    }
    let (jobs, who) = {
        let mut a = app.borrow_mut();
        let c = &mut a.controls;
        let n = c.work_ids.len();
        if n == 0 {
            text(
                "work-note",
                if c.incomplete_sources {
                    "Some saved records could not be read. Retry or reconnect. Keep your backups."
                } else if c.unknown_work != 0 || !vault.is_unlocked() {
                    "No votes found in the records checked. Unlock or restore missing votes."
                } else {
                    "No votes found in the records checked. Restore a backup if a vote is missing."
                },
            );
            drop(a);
            flush_home(app);
            return;
        }
        let mut deadlines = c
            .work
            .iter()
            .filter_map(|(key, r)| {
                let e = r.value.as_ref().ok()?;
                let s = &e.snapshot;
                if !view::can_return_to_reveal(s) {
                    return None;
                }
                let at = e
                    .reveal_schedule
                    .as_ref()
                    .map_or(s.case.phase_deadline, |t| journey::earliest_reveal(s, t));
                Some(((s.case.phase != 3, at), key))
            })
            .collect::<Vec<_>>();
        deadlines.sort_by_key(|(when, _)| *when);
        let priority = deadlines
            .into_iter()
            .take(4)
            .map(|(_, k)| k.clone())
            .collect();
        let now = journey::wall();
        let positions = c
            .work
            .iter()
            .map(|(k, r)| (k.key(), r))
            .collect::<std::collections::BTreeMap<_, _>>();
        let jobs = monitor::next_batch(
            &c.work_ids,
            &mut c.work_next,
            priority,
            |k| {
                !positions.get(&k.key()).is_some_and(|r| {
                    !r.needs_check()
                        && r.value.as_ref().is_ok_and(|e| {
                            let s = &e.snapshot;
                            let age = now.saturating_sub(s.source.timestamp);
                            if s.vote.settled {
                                return age < 900;
                            }
                            !reset
                                && age < 45
                                && now < s.case.phase_deadline
                                && !view::can_return_to_reveal(s)
                        })
                })
            },
            KnownCase::key,
        );
        if jobs.is_empty() {
            drop(a);
            flush_home(app);
            return;
        }
        c.work_loading = true;
        if c.work.is_empty() {
            text("work-note", "Checking saved votes…");
        }
        (jobs, who)
    };
    let app = app.clone();
    spawn_local(async move {
        let mut jobs = jobs;
        while !jobs.is_empty() {
            if token.get() != generation
                || app.borrow().wallet.epoch != wallet_epoch
                || vault.generation() != vault_generation
                || document().hidden()
            {
                break;
            }
            let profile = jobs[0].profile.clone();
            let mut batch = Vec::new();
            jobs.retain(|k| {
                if k.profile.deployment.moderation.address == profile.deployment.moderation.address
                {
                    batch.push(k.clone());
                    false
                } else {
                    true
                }
            });
            let ids = batch.iter().map(|k| k.id).collect::<Vec<_>>();
            let result = evidence::work_page(&profile, &who, &ids).await;
            if token.get() != generation
                || app.borrow().wallet.epoch != wallet_epoch
                || vault.generation() != vault_generation
            {
                break;
            }
            let mut a = app.borrow_mut();
            let c = &mut a.controls;
            for k in batch {
                let row = result.as_ref().map_err(|e| *e).and_then(|page| {
                    page.cases
                        .iter()
                        .find(|r| r.public.id == k.id)
                        .and_then(|r| r.personal.clone())
                        .ok_or("INVALID_RPC_RESPONSE")
                });
                c.record_work(k, row);
            }
            c.home_dirty = true;
            c.work_error = c.incomplete_sources || c.work.iter().any(|(_, r)| r.failed());
            let mut status = Vec::new();
            if c.work.len() < c.work_ids.len() {
                status.push(format!(
                    "Checked part of your saved work ({} of {}).",
                    c.work.len(),
                    c.work_ids.len()
                ));
            }
            if c.incomplete_sources {
                status.push("Some saved records are unavailable. Keep your backups.".to_owned());
            }
            if c.work.iter().any(|(_, r)| r.failed()) {
                status.push(
                    "Some vote checks failed. Last verified times are historical. Retrying."
                        .to_owned(),
                );
            }
            if !vault.is_unlocked() {
                status.push("Locked votes may be missing.".to_owned());
            }
            if c.unknown_work > 0 {
                status.push("Some saved versions are unavailable.".to_owned());
            }
            if status.is_empty()
                && c.work
                    .iter()
                    .all(|(_, r)| r.value.as_ref().is_ok_and(|e| e.snapshot.vote.settled))
            {
                status.push("Nothing due among saved votes on this device.".to_owned());
            }
            text("work-note", &status.join(" "));
            drop(a);
            flush_home(&app);
        }
        if token.get() == generation {
            app.borrow_mut().controls.work_loading = false;
            flush_home(&app);
            load_titles(&app);
        }
    });
}
#[cfg(feature = "isolated-moderator")]
pub(super) fn journal_changed(app: &Rc<RefCell<App>>) {
    if !app.borrow().wallet.connected {
        return;
    }
    let mut a = app.borrow_mut();
    a.controls.staking.invalidate_history();
    a.controls.staking.invalidate();
    a.controls.moderator = None;
    a.controls
        .work_epoch
        .set(a.controls.work_epoch.get().wrapping_add(1));
    a.controls.work_loading = false;
    a.controls.work_ids.clear();
    a.controls.home_dirty = true;
    let revision = a.controls.journey.revision;
    let interaction = a.controls.journey.interaction.get();
    drop(a);
    stake::discover(app);
    if poll_owns_ui(app, revision, interaction) {
        render(&app.borrow());
        refresh_work(app, true);
    }
}
fn bind_place_limit(app: Rc<RefCell<App>>) {
    let keep = Closure::<dyn FnMut()>::new(move || {
        element("place-limit")
            .unchecked_into::<web_sys::HtmlDialogElement>()
            .close();
    });
    element("keep-place")
        .add_event_listener_with_callback("click", keep.as_ref().unchecked_ref())
        .unwrap();
    keep.forget();
    let copy = app.clone();
    let discard = Closure::<dyn FnMut()>::new(move || {
        let destination = {
            let mut a = copy.borrow_mut();
            if a.busy
                || a.controls.pending.is_some()
                || !element("place-limit").has_attribute("open")
            {
                return;
            }
            let Some(destination) = a.controls.discard_place() else {
                return;
            };
            destination
        };
        element("place-limit")
            .unchecked_into::<web_sys::HtmlDialogElement>()
            .close();
        let _ = open_destination(&copy, (*destination.profile).clone(), destination.id);
    });
    element("discard-place")
        .add_event_listener_with_callback("click", discard.as_ref().unchecked_ref())
        .unwrap();
    discard.forget();
}

fn bind_home(app: Rc<RefCell<App>>) {
    bind_place_limit(app.clone());
    for (id, work, more) in [
        ("my-work", true, false),
        ("load-cases", false, false),
        ("next-cases", false, true),
        ("latest-cases", false, false),
    ] {
        let a = app.clone();
        let handler = Closure::<dyn FnMut()>::new(move || {
            if work {
                refresh_work(&a, true);
            } else {
                a.borrow_mut().controls.home_paused = false;
                if id == "latest-cases" {
                    a.borrow_mut().controls.reset_discovery();
                }
                discover(&a, more);
            }
        });
        element(id)
            .add_event_listener_with_callback("click", handler.as_ref().unchecked_ref())
            .unwrap();
        handler.forget();
    }
    let a = app.clone();
    let cancel = Closure::<dyn FnMut()>::new(move || {
        if a.borrow().controls.home_paused {
            a.borrow_mut().controls.home_paused = false;
            a.borrow_mut().controls.discovery_error = false;
            start_home(&a);
            return;
        }
        let mut state = a.borrow_mut();
        state
            .controls
            .discovery_epoch
            .set(state.controls.discovery_epoch.get().wrapping_add(1));
        state.controls.title_loading = false;
        state.controls.discovery_loading = false;
        state.controls.home_paused = true;
        state.controls.home_dirty = true;
        drop(state);
        text(
            "discovery-note",
            "Discovery paused. Known votes are checked while connected and visible.",
        );
        render(&a.borrow());
    });
    element("cancel-home-read")
        .add_event_listener_with_callback("click", cancel.as_ref().unchecked_ref())
        .unwrap();
    cancel.forget();
}

pub(super) fn mount(app: Rc<RefCell<App>>) {
    position::install(&app);
    inline_image::install(&app);
    stake::mount_history(&app);
    let confirm_app = app.clone();
    let confirm = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
        if (cfg!(feature = "isolated-moderator") && !event.is_trusted())
            || confirm_app.borrow().busy
        {
            return;
        }
        let pending = confirm_app.borrow_mut().controls.pending.take();
        confirm_app.borrow_mut().controls.journey.operation = None;
        let Some(pending) = pending else {
            return;
        };
        clear_action_review();
        let valid = {
            let a = confirm_app.borrow();
            let history_ok = !matches!(pending.command, Command::Reveal)
                || (!a.controls.history_unavailable(a.profile.as_ref())
                    && stake::journal(&a).is_ok_and(|j| j.pending.is_none() && !j.finalized_reveal));
            history_ok && participant_ready(&a,pending.command)
                && a.wallet.epoch == pending.wallet_epoch
                && a.vault.generation() == pending.vault_generation
                && a.controls.selected.as_ref().map(|e| e.snapshot.case_id) == pending.case_id
                && pending.challenge_intent.is_none_or(|intent| {
                    a.controls.selected.as_ref().is_some_and(|e| {
                        (e.snapshot.case.challenges, e.snapshot.case.preliminary) == intent
                    })
                })
        };
        busy(&confirm_app, false);
        if valid {
            perform(confirm_app.clone(), pending.command);
        } else {
            notice(
                    "The account, case, private storage or request history changed. Check the current status before continuing. No wallet request was made by this confirmation.",
            );
        }
    });
    element("confirm-action")
        .add_event_listener_with_callback("click", confirm.as_ref().unchecked_ref())
        .unwrap();
    confirm.forget();
    let cancel_app = app.clone();
    let cancel = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        if cancel_app.borrow().busy {
            return;
        }
        let pending = cancel_app.borrow_mut().controls.pending.take();
        cancel_app.borrow_mut().controls.journey.operation = None;
        if let Some(pending) = pending {
            clear_action_review();
            text(
                feedback_id(pending.command),
                "Action cancelled. No wallet request was made.",
            );
            busy(&cancel_app, false);
            let owner = element(feedback_id(pending.command))
                .closest("[data-view]")
                .ok()
                .flatten()
                .and_then(|e| e.get_attribute("data-view"));
            if owner.as_deref() == Some(cancel_app.borrow().controls.journey.view.name()) {
                focus_note(feedback_id(pending.command));
            } else {
                journey::focus_current(&cancel_app.borrow());
            }
        } else {
            busy(&cancel_app, false);
        }
    });
    element("cancel-action")
        .add_event_listener_with_callback("click", cancel.as_ref().unchecked_ref())
        .unwrap();
    cancel.forget();
    bind_home(app.clone());
    let filtered = app.clone();
    let filter = Closure::<dyn FnMut()>::new(move || {
        filtered.borrow_mut().controls.reset_discovery();
        filtered.borrow_mut().controls.home_paused = false;
        discover(&filtered, false);
    });
    element("include-closed-cases")
        .add_event_listener_with_callback("change", filter.as_ref().unchecked_ref())
        .unwrap();
    filter.forget();
    bind(app.clone(), "read-case", Command::Read);
    bind(app.clone(), "refresh-vote-time", Command::RefreshSelected);
    bind(app.clone(), "refresh-stale-case", Command::RefreshSelected);
    bind(app.clone(), "refresh-action-time", Command::RefreshSelected);
    bind(app.clone(), "refresh-stake", Command::CheckStake);
    bind(app.clone(), "load-review", Command::Review);
    bind(
        app.clone(),
        "refresh-removal-status",
        Command::RemovalStatus,
    );
    bind(app.clone(), "unlock-vault", Command::Unlock);
    let reveal_check = app.clone();
    let check_reveal = Closure::<dyn FnMut()>::new(move || {
        poll_selected(&reveal_check, None);
    });
    element("retry-reveal-status")
        .add_event_listener_with_callback("click", check_reveal.as_ref().unchecked_ref())
        .unwrap();
    check_reveal.forget();
    bind(app.clone(), "export-vault", Command::Export);
    bind(app.clone(), "verify-backup", Command::Verify);
    for id in ["backup-file", "backup-password"] {
        let checking = app.clone();
        let selected_backup = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            if id == "backup-file"
                && checking
                    .borrow_mut()
                    .controls
                    .pending_import
                    .take()
                    .is_some()
            {
                text(
                    "vault-note",
                    "Selected recovery file changed. Choose Restore backup to start this import.",
                );
            }
            let eligible = {
                let a = checking.borrow();
                !a.busy && a.vault.is_unlocked() && backup_is_vote_step(&a)
            };
            if id == "backup-file" {
                text("backup-note", "");
            }
            if eligible && backup_selected() {
                dispatch(checking.clone(), Command::Verify);
            } else if !checking.borrow().busy {
                render(&checking.borrow());
            }
        });
        element(id)
            .add_event_listener_with_callback("change", selected_backup.as_ref().unchecked_ref())
            .unwrap();
        selected_backup.forget();
    }
    bind(app.clone(), "import-backup", Command::Import);
    bind(app.clone(), "draft-approve", Command::Draft(1));
    bind(app.clone(), "draft-reject", Command::Draft(2));
    for (id, editing) in [("change-choice", true), ("cancel-change", false)] {
        let a = app.clone();
        let handler = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            if a.borrow().busy || a.borrow().controls.pending.is_some() {
                return;
            }
            let record = if editing {
                selected(&a.borrow())
                    .and_then(|e| local_record(&a.borrow(), e))
                    .ok()
            } else {
                None
            };
            if record
                .as_ref()
                .is_some_and(|v| !a.borrow().vault.can_correct(v))
            {
                return;
            }
            if let Some(v) = &record {
                input("change-approve").set_checked(v.vote == 1);
                input("change-reject").set_checked(v.vote == 2);
            }
            a.borrow_mut().controls.changing = record;
            text(
                "vote-note",
                if editing {
                    ""
                } else {
                    "Change cancelled. Your saved choice is unchanged."
                },
            );
            render(&a.borrow());
            journey::focus(if editing {
                "change-approve"
            } else {
                "choice-heading"
            });
        });
        element(id)
            .add_event_listener_with_callback("click", handler.as_ref().unchecked_ref())
            .unwrap();
        handler.forget();
    }
    let a = app.clone();
    let save = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        dispatch(
            a.clone(),
            Command::Change(if input("change-approve").checked() {
                1
            } else {
                2
            }),
        );
    });
    element("save-change")
        .add_event_listener_with_callback("click", save.as_ref().unchecked_ref())
        .unwrap();
    save.forget();
    for id in ["change-approve", "change-reject"] {
        let a = app.clone();
        let handler = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| render(&a.borrow()));
        element(id)
            .add_event_listener_with_callback("change", handler.as_ref().unchecked_ref())
            .unwrap();
        handler.forget();
    }
    bind(app.clone(), "commit-vote", Command::Commit);
    let checking_commit = app.clone();
    let check_commit =
        Closure::<dyn FnMut()>::new(move || check_submission(&checking_commit, Trigger::Case));
    element("commit-status-check")
        .add_event_listener_with_callback("click", check_commit.as_ref().unchecked_ref())
        .unwrap();
    element("settlement-status-check")
        .add_event_listener_with_callback("click", check_commit.as_ref().unchecked_ref())
        .unwrap();
    check_commit.forget();
    bind(app.clone(), "reveal-vote", Command::Reveal);
    let work_app = app.clone();
    let open_work = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
        let Some(target) = event
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        else {
            return;
        };
        let Ok(Some(target)) = target.closest("[data-work-case]") else {
            return;
        };
        let Some(id) = target.get_attribute("data-work-case") else {
            return;
        };
        if let Ok(id) = Uint256::decimal(&id) {
            let contract = target
                .get_attribute("data-case-contract")
                .unwrap_or_else(|| {
                    crate::browser::official::current()
                        .unwrap()
                        .deployment
                        .moderation
                        .address
                });
            let in_browse = target.closest("#browse-list").ok().flatten().is_some();
            if let Err(e) = open_known(&work_app, &contract, id) {
                let message = if e == "REQUEST_BUSY" {
                    "Another request is still running. Wait for it to finish, then open the case again.".to_owned()
                } else {
                    view::error(e)
                };
                text(
                    if in_browse {
                        "browse-open-note"
                    } else {
                        "work-note"
                    },
                    &message,
                );
            }
        }
    });
    for id in [
        "work-list",
        "completed-list",
        "waiting-list",
        "browse-list",
        "later-list",
        "workspace-return",
        "workspace-alert",
    ] {
        element(id)
            .add_event_listener_with_callback("click", open_work.as_ref().unchecked_ref())
            .unwrap();
    }
    open_work.forget();
    for (id, action) in ACTIONS {
        bind(app.clone(), id, Command::Action(*action));
    }
    for (id, action) in [
        ("approve-stake", "approveStake"),
        ("stake", "stake"),
        ("withdraw-stake", "withdraw"),
    ] {
        bind(app.clone(), id, Command::Stake(action, None));
    }
    bind(app.clone(), "receipt", Command::Receipt);
    let case_receipt = app.clone();
    let check = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        if case_receipt.borrow().busy || element("case-check-receipt").has_attribute("aria-disabled") {
            return;
        }
        let hash = case_receipt
            .borrow()
            .controls
            .last_transaction
            .as_ref()
            .map(|tx| tx.hash.clone())
            .unwrap_or_default();
        if hash.is_empty() {
            dispatch(case_receipt.clone(), Command::ResumeRequest);
        } else {
            input("receipt-hash").set_value(&hash);
            dispatch(case_receipt.clone(), Command::Receipt);
        }
    });
    element("case-check-receipt")
        .add_event_listener_with_callback("click", check.as_ref().unchecked_ref())
        .unwrap();
    check.forget();

    let retry = app.clone();
    let check_request =
        Closure::<dyn FnMut()>::new(move || check_submission(&retry, Trigger::Blocker));
    let state = app.clone();
    let recover = Closure::<dyn FnMut()>::new(move || retry_journal(&state));
    element("retry-journal")
        .add_event_listener_with_callback("click", recover.as_ref().unchecked_ref())
        .unwrap();
    recover.forget();
    element("resume-request")
        .add_event_listener_with_callback("click", check_request.as_ref().unchecked_ref())
        .unwrap();
    check_request.forget();
    bind(app.clone(), "stake-blocker", Command::ResumeRequest);
    let copy = app.clone();
    let lock = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        copy.borrow_mut().controls.pending_import = None;
        copy.borrow().vault.lock();
        copy.borrow_mut().controls.pending = None;
        if !copy.borrow().busy {
            copy.borrow_mut().controls.journey.operation = None;
        }
        clear_action_review();
        copy.borrow_mut().controls.work.clear();
        copy.borrow_mut().controls.observed_votes.clear();
        copy.borrow_mut().controls.incomplete_sources = false;
        text("waiting-list", "");
        text("workspace-alert", "");
        journey::hidden("waiting-work", true);
        journey::hidden("workspace-alert", true);
        copy.borrow_mut().controls.work_ids.clear();
        copy.borrow_mut().controls.work_next = 0;
        element("work-list").set_text_content(None);
        #[cfg(feature = "isolated-moderator")]
        {
            element("completed-list").set_text_content(None);
            journey::hidden("completed-work", true);
        }
        text(
            "work-note",
            "Private votes are locked. Unlock or restore them to check what is due.",
        );
        text("vault-password", "");
        input("vault-password").set_value("");
        reset_backup_picker();
        let was_busy = copy.borrow().busy;
        if !was_busy {
            busy(&copy, false);
        }
        render(&copy.borrow());
        notice("Private storage locked. Pending secret operations are cancelled.");
    });
    element("lock-vault")
        .add_event_listener_with_callback("click", lock.as_ref().unchecked_ref())
        .unwrap();
    lock.forget();
    for id in ["guidelines-read", "content-read"] {
        let copy = app.clone();
        let handler = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            copy.borrow_mut().controls.record_choice(id);
            render(&copy.borrow());
        });
        element(id)
            .add_event_listener_with_callback("change", handler.as_ref().unchecked_ref())
            .unwrap();
        handler.forget();
    }
    let changed = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        // Editing a lookup is not selecting a different case.
        text("lookup-note", "");
    });
    element("case-id")
        .add_event_listener_with_callback("input", changed.as_ref().unchecked_ref())
        .unwrap();
    changed.forget();
    let copy = app.clone();
    let enter =
        Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(move |event: web_sys::KeyboardEvent| {
            if event.key() == "Enter" {
                event.prevent_default();
                dispatch(copy.clone(), Command::Read);
            }
        });
    element("case-id")
        .add_event_listener_with_callback("keydown", enter.as_ref().unchecked_ref())
        .unwrap();
    enter.forget();
    render(&app.borrow());
}
fn clear_transaction() {
    input("receipt-hash").set_value("");
    input("stake-hash").set_value("");
    journey::hidden("stake-recovery", true);
    let _ = element("stake-recovery").remove_attribute("open");
    for id in [
        "transaction",
        "transaction-note",
        "stake-note",
        "stake-receipt",
        "stake-checked",
        "stake-warning",
        "stake-status",
        "stake-owner",
        "stake-state",
        "stake-next",
        "notice-stake",
        "notice-records",
    ] {
        text(id, "");
    }
}
fn backup_selected() -> bool {
    input("backup-file").files().is_some_and(|files| files.length() > 0)
}

fn reset_backup_picker() {
    input("backup-file").set_value("");
    input("backup-password").set_value("");
    text("backup-note", "");
    text("choice-progress", "");
}

fn clear_action_review() {
    journey::hidden("action-review", true);
    text("action-review-text", "");
}
pub(super) fn clear_dom() {
    inline_image::clear();
    element("place-limit").unchecked_into::<web_sys::HtmlDialogElement>().close();
    clear_transaction();
    clear_action_review();
    for (id, message) in [
        ("metadata", "Not loaded."),
        ("metadata-summary", "No review metadata loaded."),
        ("guidelines", "Not loaded."),
        (
            "saved-vote",
            "Open a case to see its matching private choice.",
        ),
        ("stake-status", "Not checked for this wallet."),
        ("public-history", "Connect to load public history."),
        ("next-step", "Connect your account to continue."),
        ("work-note", "Reconnect to check saved votes."),
    ] {
        text(id, message);
    }
    for id in [
        "work-list",
        "completed-list",
        "waiting-list",
        "later-list",
        "browse-list",
        "workspace-return",
        "workspace-alert",
    ] {
        text(id, "");
    }
    for id in [
        "completed-work",
        "waiting-work",
        "later-cases",
        "workspace-return",
        "workspace-alert",
    ] {
        journey::hidden(id, true);
    }
    for id in [
        "case-note",
        "review-note",
        "removal-note",
        "vault-note",
        "backup-note",
        "vote-note",
        "stake-note",
        "actions-note",
    ] {
        text(id, "");
    }
    input("guidelines-read").set_checked(false);
    input("content-read").set_checked(false);
    element("content-link").remove_attribute("href").unwrap();
    input("vault-password").set_value("");
    input("backup-password").set_value("");
}
pub(super) fn clear_wallet_view() {
    clear_dom();
    reset_backup_picker();
    for id in [
        "case-send-summary", "commit-status-text",
        "commit-status-identity", "commit-status-hash", "settlement-status-text",
        "settlement-status-identity", "settlement-status-hash", "settlement-note",
        "reveal-hold-text", "unfinished-request-text", "pending-context",
        "operator-refund-summary", "cta-help-refund", "notice-operator", "challenge-note",
    ] {
        text(id, "");
    }
    for id in ["operator-route", "operator-section", "reveal-hold", "commit-status",
        "settlement-status", "case-send-status", "unfinished-request"] {
        journey::hidden(id, true);
    }
    let _ = element("operator-section").remove_attribute("open");
    for id in ["change-approve", "change-reject"] {
        input(id).set_checked(false);
    }
    for id in ["load-cases", "next-cases", "latest-cases", "home-stake", "return-note"] {
        journey::hidden(id, true);
    }
    text("discovery-note", "Finding public cases…");
    for id in [
        "case-timing",
        "eligibility-timing",
        "reveal-result",
        "settlement-summary",
        "notice-home",
        "notice-case",
        "notice-stake",
        "notice-records",
        "notice-recovery",
        "notice-source",
        "wallet-guidance",
        "return-note",
        "browse-open-note",
        "home-stake-note",
        "evidence-age",
    ] {
        text(id, "");
    }
    input("backup-file").set_value("");
    input("receipt-hash").set_value("");
    text(
        "transaction",
        "Check a saved request or paste a transaction hash from your wallet.",
    );
    text("transaction-note", "");
}
fn input(id: &str) -> HtmlInputElement {
    element(id).dyn_into().unwrap()
}
fn disabled(id: &str, value: bool) {
    if value {
        element(id).set_attribute("disabled", "").unwrap();
    } else {
        element(id).remove_attribute("disabled").unwrap();
    }
}
pub(super) fn set_busy(value: bool) {
    for id in IDS {
        // Stake actions get their enabled state only from the authenticated account read.
        if value || !matches!(*id, "approve-stake" | "stake" | "withdraw-stake") {
            disabled(id, value);
        }
    }
    for list in ["work-list", "browse-list"] {
        let buttons = element(list).get_elements_by_tag_name("button");
        for i in 0..buttons.length() {
            if let Some(button) = buttons.item(i) {
                if value {
                    button.set_attribute("disabled", "").unwrap();
                } else {
                    button.remove_attribute("disabled").unwrap();
                }
            }
        }
    }
}
fn session(app: &Rc<RefCell<App>>) -> Result<Session> {
    let s = app.borrow();
    if !s.wallet.connected {
        return Err("WALLET_NOT_CONNECTED");
    }
    let epoch = s.wallet.epoch;
    let weak = Rc::downgrade(app);
    Ok(Session {
        request_boundary: None,
        profile: s.profile.clone().ok_or("PROFILE_REQUIRED")?,
        voter: s.wallet.account.clone().ok_or("WALLET_NOT_CONNECTED")?,
        vault: s.vault.clone(),
        active: Rc::new(move || {
            weak.upgrade().is_some_and(|a| {
                let s = a.borrow();
                s.wallet.connected && s.wallet.epoch == epoch
            })
        }),
    })
}
fn selected(app: &App) -> Result<&CaseEvidence> {
    if !app.controls.case_current {
        return Err("CASE_EVIDENCE_REQUIRED: refresh the case before continuing.");
    }
    app.controls.selected.as_ref().ok_or("SELECT_CASE_FIRST")
}
fn local_record(app: &App, e: &CaseEvidence) -> Result<VoteRecord> {
    let p = app.profile.as_ref().ok_or("PROFILE_REQUIRED")?;
    let committed = [1, 2].contains(&e.snapshot.vote.committee);
    let committee = if committed {
        e.snapshot.vote.committee
    } else {
        case_actions(&e.snapshot, e.eligibility)
            .committee
            .ok_or("COMMIT_WINDOW_CLOSED")?
    };
    let context = VoteContext {
        chain_id: p.deployment.chain_id.to_string(),
        contract: p.deployment.moderation.address.clone(),
        voter: app.wallet.account.clone().ok_or("WALLET_NOT_CONNECTED")?,
        case_id: e.snapshot.case_id.to_decimal(),
        round: e.snapshot.case.challenges,
        committee,
    };
    if committed {
        return crate::moderator::saved_vote::matching_record(
            &context,
            &e.snapshot.vote.commitment,
            &app.vault.list_votes()?,
        );
    }
    app.vault.get_vote(&context)?.ok_or("SECRET_NOT_FOUND")
}
fn review_allowed(app: &App, e: &CaseEvidence, vote: u8) -> bool {
    if !app.controls.case_current || app.controls.journey.returned || !review_opportunity(e) {
        return false;
    }
    let Some(r) = app.controls.review.as_ref() else {
        return false;
    };
    r.case_id == e.snapshot.case_id
        && r.meta_hash == e.snapshot.case.meta_hash
        && r.content_hash == e.snapshot.case.content_hash
        && r.round == e.snapshot.case.challenges
        && app
            .profile
            .as_ref()
            .is_some_and(|p| r.guidelines_hash == p.deployment.guidelines.hash)
        && r.guidelines_valid
        && input("guidelines-read").checked()
        && input("content-read").checked()
        && e.snapshot.case.action_type <= 1
        && (vote == 2 || e.snapshot.case.action_type == 1 || r.metadata_valid)
}
// This preflight only limits the existing consent path. The workflow still
// reads the case and reserves the exact request under the transaction lock.
fn participant_ready(app: &App, command: Command) -> bool {
    let action = match command {
        Command::Commit => Action::Commit,
        Command::Action(action @ (Action::Challenge | Action::Claim | Action::WithdrawRefund)) => action,
        _ => return true,
    };
    let Ok(e) = selected(app) else { return false };
    let c = &app.controls;
    if !app.wallet.connected
        || c.journey.returned
        || c.history_unavailable(app.profile.as_ref())
        || !stake::journal(app).is_ok_and(|j| j.pending.is_none()
            && (action != Action::WithdrawRefund || !j.finalized_refund))
        || !case_actions(&e.snapshot, e.eligibility).allowed(action)
    {
        return false;
    }
    match action {
        Action::Claim => {
            monitor::freshness(e.snapshot.source.timestamp, journey::wall(), None)
                == monitor::Status::Verified
                && case_submission_request(app).is_ok_and(|row| {
                    row.as_ref().and_then(ClaimCheck::receipt).is_none()
                })
        }
        Action::WithdrawRefund => monitor::freshness(e.snapshot.source.timestamp, journey::wall(), None)
            == monitor::Status::Verified,
        Action::Challenge => review_opportunity(e) && e.challenge_bound,
        Action::Commit => {
            review_opportunity(e)
                && local_record(app, e).is_ok_and(|v| {
                    review_allowed(app, e, v.vote)
                        && app.vault.is_backed_up(&v.context()) == Ok(true)
                })
        }
        _ => false,
    }
}

pub(super) fn wallet_selection_locked(app: &App) -> bool {
    app.busy || app.controls.pending.is_some()
}
pub(super) fn render(app: &App) {
    let journal = stake::journal(app);
    render_controls(app, &journal);
    render_submission_status(app);
    render_closed_reveal(app);
    render_reveal_status(app, &journal);
    presentation_state(app);
    if app.controls.selected.as_ref().is_some_and(|e| {
        app.controls.case_current
            && e.snapshot.case.phase == 4
            && Uint256::hex(&e.snapshot.vote.commitment).is_ok_and(|h| h == Uint256::ZERO)
    }) {
        text("next-step", "You have no vote to reveal or settle in this case. Challenging the preliminary decision is optional; review its risk and deadline below.");
    }
    if app.controls.case_current && app.controls.selected.as_ref()
        .is_some_and(|e| matches!(e.snapshot.case.phase, 5 | 6) && e.snapshot.vote.settled)
    {
        if let (Some(profile), Some(voter), Some(tx)) = (
            &app.profile,
            &app.wallet.account,
            &app.controls.last_transaction,
        ) {
            if crate::moderator::requests::load(profile, voter).is_ok_and(|rows| {
                rows.iter().any(|r| {
                    r.settled
                        && matches!(
                            r.action.as_str(),
                            "commit" | "reveal" | "claim(uint256,address)"
                        )
                        && (r.hash.as_deref() == Some(tx.hash.as_str())
                            || r.resolved_hash.as_deref() == Some(tx.hash.as_str()))
                })
            }) {
                journey::hidden("case-send-status", true);
            }
        }
    }
}
fn render_controls(app: &App, journal: &Result<crate::moderator::requests::Family>) {
    #[cfg(not(feature = "isolated-moderator"))]
    crate::browser::wallet::render_picker("wallet-picker", wallet_selection_locked(app));
    journey::render_with(app, journal);
    journal_notice(app);
    disabled("resume-case", app.busy);
    let purpose = app.profile.as_ref().map(|p| p.purpose);
    crate::browser::versions::purpose(purpose);

    crate::browser::versions::locked(app.busy || wallet_selection_locked(app));
    disabled("connect", app.busy || app.profile.is_none());

    text(
        "vault-status",
        if app.vault.is_unlocked() {
            "Unlocked. Passwords are held only for this operation; the derived key stays in memory until locked."
        } else {
            "Locked."
        },
    );
    if app.busy {
        set_busy(true);
        return;
    }
    set_busy(false);
    if app.controls.pending.is_some() {
        set_busy(true);
        return;
    }
    let current = app.wallet.connected;
    disabled("refresh-stake", !current || app.controls.staking.reading);
    disabled("load-cases", app.controls.discovery_loading);
    disabled("include-closed-cases", app.controls.discovery_loading);
    disabled(
        "next-cases",
        app.controls.discovery_loading || app.controls.next.is_none(),
    );
    disabled("read-case", false);
    disabled(
        "load-review",
        app.controls.review_loading
            || app.controls.selected.is_none() && app.controls.reading.is_none(),
    );
    disabled("my-work", !current);
    disabled("receipt", app.profile.is_none() || !current);
    render_pending(app, journal);
    let pending = match journal {
        Ok(family) => family.pending.as_ref().map(|_| ()),
        Err(_) => Some(()),
    };

    if let (Some(profile), Some(voter)) = (&app.profile, &app.wallet.account) {
        if current {
            text(
                "public-history",
                &workflow::public_history(profile, voter)
                    .map(|rows| {
                        if rows.is_empty() {
                            "No saved transactions for this context.".into()
                        } else {
                            rows.join("\n")
                        }
                    })
                    .unwrap_or_else(|e| e.into()),
            );
        }
    }
    journey::hidden("change-choice", true);
    journey::hidden("change-editor", true);
    disabled("export-vault", !app.vault.is_unlocked());
    disabled("verify-backup", !app.vault.is_unlocked() || !backup_selected());
    for id in [
        "draft-approve",
        "draft-reject",
        "commit-vote",
        "reveal-vote",
    ] {
        disabled(id, true);
    }
    for (id, _) in ACTIONS {
        disabled(id, true);
    }
    disabled(
        "refresh-vote-time",
        !current || app.controls.selected.is_none(),
    );
    disabled(
        "refresh-action-time",
        !current || app.controls.selected.is_none(),
    );
    disabled(
        "refresh-removal-status",
        !current
            || app
                .controls
                .selected
                .as_ref()
                .is_none_or(|e| e.snapshot.case.action_type != 1 || e.target_moderation.is_none()),
    );
    if !current {
        return;
    }

    disabled(
        "load-review",
        app.controls.review_loading
            || !app.controls.case_current
            || app.controls.selected.is_none(),
    );
    disabled(
        "guidelines-read",
        !app.controls.case_current
            || !app.controls.reading.as_ref().is_some_and(|r| {
                r.review
                    .as_ref()
                    .is_some_and(|v| v.guidelines_text.is_some())
            }),
    );
    disabled("content-read", !app.controls.case_current);
    disabled(
        "refresh-stale-case",
        !current || app.controls.selected.is_none(),
    );
    let Ok(e) = selected(app) else {
        return;
    };
    let actions = case_actions(&e.snapshot, e.eligibility);
    let c = &e.snapshot.case;
    text("draft-approve", view::choice(c.action_type, 1));
    text("draft-reject", view::choice(c.action_type, 2));

    for (id, action) in ACTIONS {
        disabled(
            id,
            pending.is_some()
                || !actions.allowed(*action)
                || matches!(*action, Action::Claim | Action::Challenge | Action::WithdrawRefund)
                    && app.controls.history_unavailable(app.profile.as_ref())
                || *action == Action::Claim
                    && monitor::freshness(e.snapshot.source.timestamp, journey::wall(), None)
                        != monitor::Status::Verified
                || *action == Action::Challenge && !review_opportunity(e)
                || [Action::Draw, Action::CacheOutcome].contains(action)
                    && view::draw_request_hold(&e.snapshot).is_some(),
        );
    }
    journey::hidden(
        "cache-outcome",
        !actions.allowed(Action::CacheOutcome) || view::draw_request_hold(&e.snapshot).is_some(),
    );
    journey::hidden("expire-outcome", !actions.allowed(Action::ExpireOutcome));
    let unlocked = app.vault.is_unlocked();
    disabled(
        "draft-approve",
        !unlocked || !actions.allowed(Action::Commit) || !review_allowed(app, e, 1),
    );
    disabled(
        "draft-reject",
        !unlocked || !actions.allowed(Action::Commit) || !review_allowed(app, e, 2),
    );
    let saved = local_record(app, e);
    let correctable = pending.is_none()
        && actions.allowed(Action::Commit)
        && saved.as_ref().is_ok_and(|v| app.vault.can_correct(v));
    let editing = correctable
        && app
            .controls
            .changing
            .as_ref()
            .is_some_and(|v| saved.as_ref().is_ok_and(|current| current == v));
    let participation_note = view::participation_block(&e.snapshot, e.eligibility)
        .map(|block| view::participation_note(block, &moment(e.snapshot.moderator.frozen_until)));
    text(
        "next-step",
        if pending.is_some() {
            "Check the unfinished transaction before another send."
        } else if editing {
            "Choose the correction, then Save change. Cancel keeps your saved choice."
        } else if actions.allowed(Action::Commit) {
            view::preparation_step(
                review_allowed(app, e, 2),
                unlocked,
                saved.is_ok(),
                saved
                    .as_ref()
                    .is_ok_and(|v| app.vault.is_backed_up(&v.context()).unwrap_or(false)),
            )
        } else if [
            Action::CloseCommitA,
            Action::CloseCommitB,
            Action::CloseReveal,
            Action::Draw,
            Action::ExpireOutcome,
            Action::CloseChallenge,
        ]
        .iter()
        .any(|action| actions.allowed(*action))
        {
            "Waiting for review completion. A permissionless operator transaction is still needed; Advanced case operations shows it."
        } else if actions.allowed(Action::Challenge) && e.challenge_bound {
            "You can contest this outcome. A challenge records an opposing public vote and can freeze your stake if the outcome stands."
        } else if let Some(note) = participation_note.as_deref() {
            note
        } else {
            view::own_duty(&e.snapshot, e.eligibility)
        },
    );
    journey::hidden("change-choice", !correctable || editing);
    journey::hidden("change-editor", !editing);

    disabled("change-choice", !correctable);
    disabled(
        "save-change",
        !editing
            || saved
                .as_ref()
                .is_ok_and(|v| (v.vote == 1) == input("change-approve").checked())
            || !review_allowed(
                app,
                e,
                if input("change-approve").checked() {
                    1
                } else {
                    2
                },
            ),
    );
    text("change-approve-label", view::choice(c.action_type, 1));
    text("change-reject-label", view::choice(c.action_type, 2));
    if saved.is_ok() {
        disabled("draft-approve", true);
        disabled("draft-reject", true);
    }
    if e.snapshot.vote.settled {
        text(
            "saved-vote",
            "Your vote is settled. No further vote transaction is required for this case.",
        );
        return;
    }
    if !unlocked {
        text(
            "saved-vote",
            "Private storage is locked. Unlock the existing vault to find this vote. For a recovery file, read the safe restoration instructions in Private vote storage and recovery.",
        );
        return;
    }
    if let Ok(v) = &saved {
        let covered = app.vault.is_backed_up(&v.context()).unwrap_or(false);
        text(
            "saved-vote",
            &if [1, 2].contains(&e.snapshot.vote.committee) {
                format!(
                    "Saved choice: {}. Keep recovery until settlement.",
                    view::choice(c.action_type, v.vote)
                )
            } else {
                format!(
                    "Private choice: {}.\n{}",
                    view::choice(c.action_type, v.vote),
                    if covered {
                        "Recovery verified."
                    } else {
                        "Save and verify recovery before committing."
                    }
                )
            },
        );
        disabled(
            "commit-vote",
            pending.is_some()
                || app.controls.history_unavailable(app.profile.as_ref())
                || !actions.allowed(Action::Commit)
                || !covered
                || !review_allowed(app, e, v.vote),
        );
    } else {
        text(
            "saved-vote",
            if saved.as_ref().err() == Some(&"SECRET_MISMATCH") {
                "The saved vote does not match your on-chain commitment. Import the matching recovery file."
            } else if [1, 2].contains(&e.snapshot.vote.committee) {
                "No saved secret matches your committed vote. Import the recovery file made for this vote."
            } else {
                "No saved draft for this case, round and committee. Prepare a vote when commit is available, or import an existing recovery file."
            },
        );
    }
}
fn render_refund(app: &App, journal: &Result<crate::moderator::requests::Family>) {
    let Some(e) = app.controls.selected.as_ref() else { return };
    if !app.controls.case_current || e.snapshot.refund_owed == Uint256::ZERO {
        return;
    }
    let confirmed = journal.as_ref().is_ok_and(|j| j.finalized_refund);
    let button = element("refund");
    let focused = document().active_element().is_some_and(|el| el == button);
    let blocked = confirmed || app.busy || app.controls.pending.is_some()
        || !app.wallet.connected || app.controls.history_unavailable(app.profile.as_ref())
        || !journal.as_ref().is_ok_and(|j| j.pending.is_none())
        || monitor::freshness(e.snapshot.source.timestamp, journey::wall(), None) != monitor::Status::Verified;
    journey::hidden("refund", confirmed && !focused);
    // confirmation gates independently refuse a repeat send.
    journey::hidden("refund", confirmed && !focused);
    if blocked && focused {
        let _ = button.set_attribute("aria-disabled", "true");
    } else {
        let _ = button.remove_attribute("aria-disabled");
        disabled("refund", blocked);
    }
    text("refund", if confirmed { "Refund confirmed" } else { "Refund the case requester" });
    text("refresh-action-time", if confirmed { "Check refund status" } else { "Refresh case evidence" });
    if confirmed {
        text("operator-refund-summary", &format!(
            "Refund transaction confirmed and final. The last case read still shows a refund for {}. Check the status without paying again.",
            e.snapshot.case.submitter));
    }
    journey::hidden("cta-help-refund", confirmed || !blocked);
    if blocked && !confirmed {
        text("cta-help-refund", &refund_blocker(app, journal));
    } else {
        text("cta-help-refund", "");
    }
}

fn refund_blocker(app: &App, journal: &Result<crate::moderator::requests::Family>) -> String {
    if app.busy {
        return "Wait for the current operation to finish.".into();
    }
    if !app.wallet.connected {
        return "Connect your wallet to send the optional refund.".into();
    }
    if app.controls.pending.is_some() {
        return "Review or cancel the open confirmation first.".into();
    }
    match journal {
        Ok(family) if family.pending.is_some() => {
            let (_, request) = family.pending.as_ref().unwrap();
            app.controls.request_message(request)
        }
        Err(_) => "Retry saved requests before sending a refund.".into(),
        _ if app.controls.history_unavailable(app.profile.as_ref()) =>
            "Retry saved requests before sending a refund.".into(),
        _ => "Refresh case evidence to check whether the refund is still available.".into(),
    }
}

fn presentation_state(app: &App) {
    let _ = element("app").set_attribute("aria-busy", if app.busy { "true" } else { "false" });
    let ids = [
        "reveal-vote",
        "commit-vote",
        "claim",
        "draw",
        "expire-outcome",
        "close-reveal",
        "close-b",
        "close-a",
        "finalize",
        "challenge",
        "stake",
        "approve-stake",
        "withdraw-stake",
    ];
    let visible = |id: &str| {
        let mut node = Some(element(id));
        while let Some(e) = node {
            if e.has_attribute("hidden")
                || e.get_attribute("data-view")
                    .is_some_and(|v| v != app.controls.journey.view.name())
                || (e.tag_name() == "DETAILS" && !e.has_attribute("open"))
            {
                return false;
            }
            node = e.parent_element();
        }
        true
    };
    let chosen = ids
        .iter()
        .filter(|id| visible(id))
        .find(|id| !element(id).has_attribute("disabled"))
        .or_else(|| ids.iter().find(|id| visible(id)));
    if !element("operator-section").has_attribute("hidden") {
        render_refund(app, &stake::journal(app));
    }
    for id in ids {
        let primary = chosen.is_some_and(|c| *c == id);
        let _ = element(id).set_attribute("data-primary", if primary { "true" } else { "false" });
        if let Some(help) = document().get_element_by_id(&format!("cta-help-{id}")) {
            let show = primary && element(id).has_attribute("disabled");
            help.set_text_content(Some(if !show {
                ""
            } else if app.busy {
                "Wait for the current operation to finish."
            } else if !app.wallet.connected {
                "Connect your wallet to continue."
            } else if app.controls.pending.is_some() {
                "Review or cancel the current confirmation first."
            } else if id == "commit-vote" && !participant_ready(app, Command::Commit) {
                if app.controls.history_unavailable(app.profile.as_ref()) || !stake::journal(app).is_ok_and(|j| j.pending.is_none()) {
                    "Check saved requests before continuing."
                } else if selected(app).and_then(|e| local_record(app,e))
                    .and_then(|v| app.vault.is_backed_up(&v.context())) != Ok(true) {
                    "Verify a saved copy of this vote first."
                } else {
                    "Check the case and your review acknowledgments."
                }
            } else if matches!(id, "reveal-vote" | "commit-vote") && !app.vault.is_unlocked() {
                "Unlock your saved vote to continue."
            } else if id == "reveal-vote"
                && app
                    .controls
                    .selected
                    .as_ref()
                    .is_some_and(|e| local_record(app, e).is_err())
            {
                "Import the recovery file for this vote."
            } else if matches!(id, "stake" | "approve-stake" | "withdraw-stake") {
                "Check the account and current stake status above."
            } else {
                "Refresh the case and complete the Next step shown above."
            }));
            if show {
                let _ = help.remove_attribute("hidden");
            } else {
                let _ = help.set_attribute("hidden", "");
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Command {
    Open(Uint256),
    Read,
    RefreshSelected,
    ReadStake,
    CheckStake,
    Review,
    RemovalStatus,
    Unlock,
    Export,
    Verify,
    Import,
    Draft(u8),
    Change(u8),
    Commit,
    Reveal,
    Action(Action),
    Stake(&'static str, Option<usize>),
    Receipt,
    ResumeRequest,
}
fn confirmation(app: &App, command: Command) -> Option<String> {
    if matches!(command, Command::Stake(..)) {
        return Some(format!(
            "{}\nReview the separate network gas fee in your wallet before confirming.",
            action_context(app, command)
        ));
    }
    let context = app.controls.selected.as_ref();
    let identity = format!(
        "Account: {}\nChain: {}\nModeration contract: {}",
        app.wallet.account.as_deref().unwrap_or("not connected"),
        app.profile
            .as_ref()
            .map(|p| p.deployment.chain_id.to_string())
            .unwrap_or_default(),
        app.profile.as_ref().map(|p| p.deployment.moderation.address.as_str()).unwrap_or("unavailable")
    );
    let case = context
        .map(|e| {
            format!(
                "Case {} · round {}\n{}",
                e.snapshot.case_id,
                e.snapshot.case.challenges,
                view::question(&e.snapshot.case)
            )
        })
        .unwrap_or_default();
    let message = match command {
        Command::Draft(_) => return None,
        Command::Change(vote) => format!("Change the saved choice to: {}?\nNo transaction is sent. Save and verify new recovery before committing.", context.map(|e|view::choice(e.snapshot.case.action_type,vote)).unwrap_or("No case selected")),
        Command::Commit => format!(
            "Your private choice: {}. This records a hidden commitment. Your decision stays private.\nReturn to reveal in a separate wallet transaction with its own gas fee. Missing the reveal can freeze your stake or extend an existing freeze. Keep the recovery file and password until settlement.",
            context.and_then(|e| local_record(app, e).ok().map(|v| view::choice(e.snapshot.case.action_type, v.vote))).unwrap_or("No matching choice")
        ),
        Command::Reveal => "This publishes your saved decision and its secret salt to prove it matches the commitment. Moderator rechecks finality and time remaining before sharing it with the wallet. Settle after the case ends.".into(),
        Command::Action(Action::Challenge) => {
            let choice = context.map(|e| view::choice(e.snapshot.case.action_type, match e.snapshot.case.preliminary { 1 => 2, 2 => 1, _ => 0 })).unwrap_or("No outcome selected");
            let risk = if app.profile.as_ref().is_some_and(|p| swarm_core::versioning::is_chiado_dec18(&p.deployment)) {
                "If either new group has fewer than three reveals, the previous decision stands. A loss adds eight frozen days at settlement."
            } else {
                "A loss can freeze your stake or extend an existing freeze."
            };
            format!("Record a public vote for {choice} and start a new round. No separate reveal is needed. You must settle this vote. {risk}")
        }
        Command::Action(Action::CacheOutcome) => "Save the original draw hash on chain. This does not draw an outcome or move the fee.".into(),
        Command::Action(Action::ExpireOutcome) => {
            match app.controls.selected.as_ref().map(|e| e.snapshot.case.challenges) {
                Some(0) => "End this expired initial draw as unresolved. The account that opened the case can recover the fee. revealers get no reward or outcome freeze. Non-reveal penalties remain.".into(),
                _ => app.controls.selected.as_ref().map(|e| format!(
                    "Finalize the last completed outcome: {}. Ordinary rewards and freezes apply to all votes, including the challenger. This fallback does not prove responsibility for the failed draw.",
                    view::choice(e.snapshot.case.action_type, e.snapshot.case.preliminary)
                )).unwrap_or_else(|| "Refresh the selected case first.".into()),
            }
        }
        Command::Action(Action::Claim) => context.map(|e| view::settlement_summary(&e.snapshot)).unwrap_or_else(|| "Refresh this case before settlement.".into()),
        Command::Action(Action::CloseCommitA) => "Complete the first committee's elapsed commit period under this deployment's rules. This may open the next stage or resolve an initial shortfall. It is not a vote.".into(),
        Command::Action(Action::CloseCommitB) => "Complete the second committee's elapsed commit period. This is phase completion, not a vote.".into(),
        Command::Action(Action::CloseReveal) => "Complete the elapsed reveal period. The rules either schedule an outcome draw or handle the reveal shortfall. This is not a vote.".into(),
        Command::Action(Action::Draw) => "Draw the outcome using the scheduled original randomness and recorded votes. The result may open a challenge period or finalize the case. This does not cast another vote.".into(),
        Command::Action(Action::CloseChallenge) => "Finalize the preliminary decision after the challenge deadline. The contract applies its index outcome; this challenge window cannot be reopened.".into(),
        Command::Action(Action::WithdrawRefund) => context.map(|e| refund_summary(app, &e.snapshot)).unwrap_or_default(),
        Command::Action(_) | Command::Stake(..) => "Prepare this contract transaction for explicit confirmation in wallet? Read its destination and amounts in the wallet.".into(),
        _ => return None,
    };
    if matches!(command, Command::Change(_)) {
        return Some(format!("{case}\n{message}"));
    }
    let timing = context
        .and_then(|e| {
            view::draw_phase_note(&e.snapshot).or_else(|| {
                view::deadline(&e.snapshot).map(|(label, at)| format!("{label}: {}", moment(at)))
            })
        })
        .map(|note| format!("\n{note}"))
        .unwrap_or_default();
    let cost = if matches!(command, Command::Action(Action::WithdrawRefund)) {
        "Check the gas estimate in your wallet. The contract pays the refund."
    } else {
        "You pay network gas only. No token approval or new stake deposit. Check the fee in your wallet."
    };
    Some(format!("{case}\n{message}{timing}\n{cost}\n\n{identity}"))
}
fn bind(app: Rc<RefCell<App>>, id: &str, command: Command) {
    let handler = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        dispatch(app.clone(), command);
    });
    element(id)
        .add_event_listener_with_callback("click", handler.as_ref().unchecked_ref())
        .unwrap();
    handler.forget();
}
fn feedback_id(command: Command) -> &'static str {
    match command {
        Command::Read | Command::RefreshSelected | Command::Open(_) => "case-note",
        Command::Review => "review-note",
        Command::RemovalStatus => "removal-note",
        Command::Unlock | Command::Import => "vault-note",
        Command::Export | Command::Verify => "backup-note",
        Command::Reveal => "reveal-result",
        Command::Draft(_) => "choice-progress",
        Command::Change(_) | Command::Commit => "vote-note",
        Command::CheckStake | Command::ReadStake | Command::Stake(..) => "stake-note",
        Command::Action(Action::Challenge) => "challenge-note",
        Command::Action(Action::Claim) => "settlement-note",
        Command::Action(_) => "actions-note",
        Command::Receipt | Command::ResumeRequest => "transaction-note",
    }
}
fn backup_verification_error(code: &str) -> String {
    let explanation = match code {
        "SELECT_RECOVERY_FILE" => "Choose the recovery file you saved, then check it here.",
        "BACKUP_READ_FAILED" => "The browser could not read this file. Select it again, or choose another saved copy, then retry.",
        "BACKUP_TOO_LARGE" => "This file exceeds the recovery size limit. Choose a supported Swarm Review recovery file.",
        "INVALID_BACKUP" => "This is not a supported vote recovery file, or its format is damaged. Choose another saved recovery file.",
        "BACKUP_PASSWORD_REQUIRED" => "This file uses a different storage key. Enter the password used for this recovery file, then retry. It has not been checked yet.",
        "INVALID_PASSWORD" => "Enter a valid recovery-file password, then retry.",
        "BACKUP_AUTHENTICATION_FAILED" => "This file could not be authenticated. Its password may be incorrect, or the file may be damaged. Check the password or choose another saved copy. We could not check which votes it contains.",
        "BACKUP_VOTE_MISSING" => "This file opened, but does not contain your exact current vote. Choose the recovery file downloaded for this saved decision, or download a fresh copy and select it. Any earlier verified backup remains valid.",
        _ => return view::error(code),
    };
    format!("{explanation} Your saved decision has not been replaced or removed.")
}
fn focus_note(id: &str) {
    journey::focus(id);
}

fn dispatch(app: Rc<RefCell<App>>, command: Command) {
    if matches!(command, Command::Reveal) {
        let a = app.borrow();
        let journal = stake::journal(&a);
        render_reveal_status(&a, &journal);
        if a.controls.history_unavailable(a.profile.as_ref())
            || !journal.is_ok_and(|j| j.pending.is_none() && !j.finalized_reveal)
            || element("reveal-vote").has_attribute("disabled")
        {
            return;
        }
    }
    if matches!(command, Command::Read) {
        if let Err(code) = lookup_case(&app) {
            lookup_error(code);
        }
        return;
    }
    if matches!(command, Command::Action(Action::Challenge))
        && !selected(&app.borrow()).is_ok_and(|e| e.challenge_bound)
    {
        notice(
            "Bound challenges are unavailable for this deployment. Refresh the case to check support.",
        );
        return;
    }
    if app.borrow().busy || app.borrow().controls.pending.is_some() {
        return;
    }
    if !participant_ready(&app.borrow(), command) {
        render(&app.borrow());
        text(
            feedback_id(command),
            "Check current eligibility and saved requests before continuing. Nothing was sent.",
        );
        return;
    }
    if let Command::Stake("withdraw", Some(i)) = command {
        if stake::withdrawal_profile(&app.borrow(), i).is_err() {
            text(
                "stake-note",
                "Previous stake unavailable. Refresh stake before trying again.",
            );
            return;
        }
    }
    if matches!(command, Command::CheckStake) && stake::panel_journal(&app.borrow()).is_err() {
        retry_journal(&app);
        return;
    }
    if matches!(command, Command::ReadStake)
        || (matches!(command, Command::CheckStake)
            && !stake::panel_journal(&app.borrow())
                .ok()
                .and_then(|j| j.pending)
                .is_some_and(|(_, r)| r.staking()))
    {
        stake::discover(&app);
        stake::refresh(app);
        return;
    }
    if matches!(command, Command::CheckStake)
        && !element("stake-recovery").has_attribute("hidden")
        && (!element("stake-recovery").has_attribute("open")
            || input("stake-hash").value().trim().is_empty())
        && stake::needs_hash(&app.borrow())
    {
        journey::focus("stake-hash");
        return;
    }
    if matches!(command, Command::Review) {
        let participant =
            if app.borrow().wallet.connected && app.borrow().controls.selected.is_some() {
                match session(&app) {
                    Ok(s) => Some(s),
                    Err(code) => {
                        text("review-note", &view::error(code));
                        return;
                    }
                }
            } else {
                None
            };
        load_case_material(&app, participant);
        return;
    }
    if let Command::Open(id) = command {
        text("lookup-note", "");
        remember_case(&app, id);
    }
    if !app.borrow().wallet.connected
        && matches!(
            command,
            Command::Open(_) | Command::Read | Command::RefreshSelected | Command::Review
        )
    {
        let id = match command {
            Command::Open(id) => Ok(id),
            _ => Uint256::decimal(&input("case-id").value()).map_err(|e| e.0),
        };
        match id {
            Ok(id) if id != Uint256::ZERO => launch_public_case(app, id),
            _ => text("case-note", "Enter a valid case number."),
        };
        return;
    }
    {
        let mut a = app.borrow_mut();
        a.controls.journey.revision = a.controls.journey.revision.wrapping_add(1);
    }
    if let Command::Open(id) = command {
        begin_lookup(&app, id);
    }
    let message = confirmation(&app.borrow(), command);
    if let Some(message) = message {
        let host = element(if matches!(command, Command::Stake(..)) {
            "stake-section"
        } else if app.borrow().controls.journey.maintenance {
            "maintenance-body"
        } else if app.borrow().controls.journey.view == journey::View::Case {
            "case-confirmation-slot"
        } else {
            "work-support"
        });
        let _ = host.append_child(&element("action-review"));
        let name = command_name(command);
        text("action-review-heading", name);
        if matches!(command, Command::Change(_)) {
            text("confirm-action", "Save changed choice locally");
        } else {
            text("confirm-action", &format!("Review in wallet · {name}"));
        }
        text("action-review-text", &message);
        element("action-review").remove_attribute("hidden").unwrap();
        let mut a = app.borrow_mut();
        a.controls.journey.operation = Some(action_context(&a, command));
        a.controls.pending = Some(PendingReview {
            command,
            wallet_epoch: a.wallet.epoch,
            vault_generation: a.vault.generation(),
            case_id: a.controls.selected.as_ref().map(|e| e.snapshot.case_id),
            challenge_intent: if matches!(command, Command::Action(Action::Challenge)) {
                a.controls
                    .selected
                    .as_ref()
                    .map(|e| (e.snapshot.case.challenges, e.snapshot.case.preliminary))
            } else {
                None
            },
        });
        render(&a);
        drop(a);
        let _ = element("action-review")
            .dyn_into::<web_sys::HtmlElement>()
            .unwrap()
            .focus();
        return;
    }
    perform(app, command);
}

fn command_name(command: Command) -> &'static str {
    match command {
        Command::Draft(_) => "Save private choice",
        Command::Change(_) => "Change private choice",
        Command::Commit => "Commit private vote",
        Command::Reveal => "Reveal saved vote",
        Command::Action(Action::Challenge) => "Challenge outcome",
        Command::Action(Action::Claim) => "Settle vote",
        Command::Action(Action::WithdrawRefund) => "Refund the case requester",
        Command::Action(Action::CacheOutcome) => "Save original draw hash",
        Command::Action(Action::ExpireOutcome) => "Complete expired draw",
        Command::Action(Action::CloseCommitA) => "Close first voting window",
        Command::Action(Action::CloseCommitB) => "Close second voting window",
        Command::Action(Action::CloseReveal) => "Close reveal period",
        Command::Action(Action::Draw) => "Draw outcome",
        Command::Action(Action::CloseChallenge) => "Finalize case",
        Command::Action(_) => "Advance case",
        Command::Stake("approveStake", _) => "Approve stake allowance",
        Command::Stake("stake", _) => "Deposit stake",
        Command::Stake("withdraw", _) => "Withdraw stake",
        Command::Stake(..) => "Stake action",
        _ => "Read or update local evidence",
    }
}
fn action_context(app: &App, command: Command) -> String {
    if let Command::Stake(action, earlier) = command {
        let Some((p, evidence)) = stake::target(app, earlier) else {
            return "The official configuration is unavailable. Reload the application.".into();
        };
        let d = &p.deployment;
        let amount = evidence
            .map(|e| {
                crate::browser::token_amounts::describe(e.funds.stake_amount, p.display.as_ref())
            })
            .unwrap_or_else(|| "Refresh Stake to read the amount.".into());
        let destination = if action == "approveStake" {
            format!(
                "Token contract: {}\nSpender: {}",
                d.token.address, d.stakes.address
            )
        } else {
            format!(
                "Stake registry: {}\nToken: {}",
                d.stakes.address, d.token.address
            )
        };
        let effect = match action {
            "approveStake" => "Allow the registry to take this amount. No tokens move yet. Staking requires a separate deposit transaction and gas fee.",
            "stake" => "Deposit this amount from your wallet using the allowance. You can reuse the stake across cases. Open votes and freezes block withdrawal.",
            "withdraw" if earlier.is_some() => "Withdraws only this earlier deposit to your account. It does not move it to the current registry.",
            "withdraw" => "Returns the stake to your account; ends eligibility for new votes.",
            _ => "",
        };
        return format!(
            "{} · {}\n{}\nAccount: {}\nChain: {}\n{}\nNavigation does not cancel a wallet request.",
            command_name(command),
            amount,
            effect,
            app.wallet.account.as_deref().unwrap_or("not connected"),
            d.chain_id,
            destination
        );
    }

    let name = if matches!(command, Command::Action(Action::Challenge)) {
        app.controls
            .selected
            .as_ref()
            .map(|e| {
                format!(
                    "Challenge outcome: {}",
                    view::choice(
                        e.snapshot.case.action_type,
                        if e.snapshot.case.preliminary == 1 {
                            2
                        } else {
                            1
                        }
                    )
                )
            })
            .unwrap_or_else(|| "Challenge outcome".into())
    } else {
        command_name(command).into()
    };
    format!(
        "{} · {}\nAccount: {}\nChain: {} · Moderation: {}\nNavigation does not cancel a wallet request.",
        name,
        app.controls
            .selected
            .as_ref()
            .map(|e| format!(
                "Case {} · round {}",
                e.snapshot.case_id, e.snapshot.case.challenges
            ))
            .unwrap_or_else(|| "Stake / account action".into()),
        app.wallet.account.as_deref().unwrap_or("not connected"),
        app.profile
            .as_ref()
            .map(|p| p.deployment.chain_id.to_string())
            .unwrap_or_default(),
        app.profile
            .as_ref()
            .map(|p| p.deployment.moderation.address.as_str())
            .unwrap_or("not configured")
    )
}
// Progress describes work in this tab. Only the vault can establish backup coverage.
fn private_progress(command: Command) -> Option<(&'static str, &'static str)> {
    Some(match command {
        Command::Unlock => ("unlock-vault", "Opening encrypted vote storage with your local password…"),
        Command::Draft(v) => (if v == 1 { "draft-approve" } else { "draft-reject" },
            "Checking eligibility and saving your private vote… Keep this page open. No transaction is being sent."),
        Command::Change(_) => ("save-change", "Checking the case and saving your updated private choice…"),
        Command::Export => ("export-vault", "Preparing the encrypted recovery file… Keep this page open until the browser starts the download."),
        Command::Verify => ("verify-backup", "Opening and verifying the selected recovery file…"),
        Command::Import => ("import-backup", "Checking and restoring encrypted votes…"),
        _ => return None,
    })
}

fn perform(app: Rc<RefCell<App>>, command: Command) {
    let commit_context = {
        let a = app.borrow();
        (
            a.wallet.epoch,
            a.controls.case_epoch.get(),
            a.controls.journey.revision,
        )
    };
    let (revision, owner) = {
        let a = app.borrow();
        (a.controls.journey.revision, a.controls.journey.view)
    };
    let is_send = matches!(
        command,
        Command::Commit | Command::Reveal | Command::Action(_) | Command::Stake(..)
    );
    if is_send {
        let context = action_context(&app.borrow(), command);
        let id = app
            .borrow()
            .controls
            .selected
            .as_ref()
            .map(|e| e.snapshot.case_id);
        app.borrow_mut().controls.journey.operation_case = if matches!(command, Command::Stake(..))
        {
            None
        } else {
            id
        };
        app.borrow_mut().controls.journey.operation = Some(context);
    }
    let local = private_progress(command);
    if let Some((id, _)) = local {
        let _ = element(id).set_attribute("aria-busy", "true");
    }
    text(
        feedback_id(command),
        if let Some((_, progress)) = local {
            progress
        } else if matches!(command, Command::CheckStake) {
            "Checking this account’s current status…"
        } else if matches!(command, Command::ReadStake) {
            "Checking this account’s stake, balance and allowance…"
        } else if matches!(command, Command::Commit) {
            "Checking this vote, its verified backup and current eligibility before wallet approval…"
        } else if matches!(command, Command::Reveal) {
            "Checking the saved vote, finality and deadline before asking your wallet to reveal."
        } else if is_send {
            "Checking this action before wallet approval. Nothing is retried automatically."
        } else {
            "Working…"
        },
    );
    text("notice", "Action finished. Read its result below.");
    text(&format!("notice-{}", owner.name()), "");
    let home_open = matches!(command, Command::Open(_)) && owner == journey::View::Home;
    if home_open {
        text(
            "browse-open-note",
            "Opening case. Checking the current case data…",
        );
    }
    busy(&app, true);
    spawn_local(async move {
        let result = coordinated(&app, command).await;
        if let Some((id, _)) = local {
            let _ = element(id).remove_attribute("aria-busy");
        }
        if (cfg!(feature = "isolated-moderator")
            || local.is_some()
            || matches!(
                command,
                Command::Stake(..)
                    | Command::CheckStake
                    | Command::Receipt
                    | Command::ReadStake
                    | Command::ResumeRequest
            ))
            && app.borrow().wallet.epoch != commit_context.0
        {
            busy(&app, false);
            return;
        }
        if matches!(command, Command::Commit | Command::Reveal | Command::Action(Action::Claim)) {
            let changed = {
                let a = app.borrow();
                commit_context
                    != (
                        a.wallet.epoch,
                        a.controls.case_epoch.get(),
                        a.controls.journey.revision,
                    )
            };
            app.borrow_mut().controls.awaiting_wallet = None;
            if changed {
                app.borrow_mut().controls.journey.operation = None;
                app.borrow_mut().controls.journey.operation_case = None;
                busy(&app, false);
                return;
            }
        }
        if matches!(command, Command::Open(_)) {
            app.borrow_mut().controls.case_loading = false;
        }
        if let Command::Open(id) = command {
            if result.is_err() && app.borrow().controls.journey.revision == revision {
                // A wallet-specific read must not block public inspection.
                // The public path clears selected voting evidence and never sends.
                busy(&app, false);
                if home_open {
                    text("browse-open-note", "");
                }
                app.borrow_mut().controls.case_loading = true;
                read_public(app, id);
                return;
            }
        }
        let succeeded = result.is_ok();
        let message = match result {
            Ok(message) => message,
            Err(code) => {
                let message = notice(
                    &if matches!(command, Command::ReadStake | Command::CheckStake) {
                        stake::problem(code)
                    } else if let Command::Stake(action, _) = command {
                        let label = stake::name(action);
                        match code {
                        "WALLET_REJECTED"=>format!("{label} declined. No transaction was sent."),
                        "WALLET_NOT_DISPATCHED"=>format!("{label} did not reach MetaMask. Check this account before trying again."),
                        "REQUEST_UNRESOLVED"=>String::new(),
                        "ACTION_UNAVAILABLE"=>format!("{label} is no longer available. Rechecking the registry…"),
                        _=>view::error(code),
                    }
                } else if is_send && code == "WALLET_REJECTED" {
                    format!("{} declined. This request sent nothing. Check the current case before continuing.", command_name(command))
                } else if is_send && code == "REQUEST_UNRESOLVED" {
                    format!("{} is unresolved. Check the saved request and wallet activity. Do not send again.", command_name(command))
                } else if matches!(command, Command::Reveal)
                        && view::reveal_finality_issue(code).is_some()
                    {
                        "This attempt stopped before sending the reveal. Your saved vote is unchanged.".into()
                    } else if matches!(command, Command::Verify) {
                        backup_verification_error(code)
                    } else if matches!(command, Command::Import) && code == "VAULT_LOCKED" {
                        "This browser already holds encrypted votes. Unlock those existing votes before merging this backup. Do not clear them; recovery instructions below cover a missing local password.".into()
                    } else {
                        view::error(code)
                    },
                );
                if matches!(command, Command::Import) && code == "VAULT_LOCKED" {
                    app.borrow_mut().controls.journey.recovery_needs_unlock = true;
                }
                if matches!(command, Command::Reveal) {
                    if matches!(
                        code,
                        "FINALIZED_TAG_CHANGED"
                            | "FINALIZED_HEADER_UNAVAILABLE"
                            | "FINALIZED_REVEAL_REQUIRED"
                            | "LATEST_REVEAL_REQUIRED"
                            | "WINDOW_EXPIRED"
                            | "INCLUSION_BUDGET"
                            | "HEAD_STALE"
                            | "EVIDENCE_STALE"
                            | "HEAD_CLOCK_AHEAD"
                            | "CLOCK_INVALID"
                            | "DEADLINE_CHANGED"
                            | "ROUND_CHANGED"
                    ) && app.borrow().controls.journey.revision == revision
                    {
                        let mut a = app.borrow_mut();
                        let App { profile, controls, .. } = &mut *a;
                        if let (Some(p), Some(s)) = (profile.as_ref(), controls.selected.as_ref().map(|e| e.snapshot.clone())) {
                            controls.set_hold(p, &s, Some(code));
                        }
                    }
                }
                message
            }
        };
        let feedback = if succeeded && matches!(command, Command::Draft(_)) {
            "vote-note"
        } else if matches!(command, Command::Receipt | Command::ResumeRequest)
            && app.borrow().controls.journey.support == Some(journey::Support::Stake)
        {
            "stake-note"
        } else {
            feedback_id(command)
        };
        if matches!(command, Command::Stake(..)) && !succeeded {
            let mut a = app.borrow_mut();
            if matches!(command, Command::Stake(_, Some(_))) {
                a.controls.staking.invalidate_history();
            }
            a.controls.staking.invalidate();
            a.controls.moderator = None;
        }
        text(
            feedback,
            if feedback == "stake-note" && matches!(command, Command::Receipt) && succeeded {
                ""
            } else {
                &message
            },
        );
        if home_open {
            text("browse-open-note", if succeeded { "" } else { &message });
        }
        let feedback_owner = element(feedback)
            .closest("[data-view]")
            .ok()
            .flatten()
            .and_then(|e| e.get_attribute("data-view"));
        text(
            &format!("notice-{}", owner.name()),
            if feedback_owner.as_deref() == Some(owner.name())
                && element(feedback)
                    .closest("[hidden]")
                    .ok()
                    .flatten()
                    .is_none()
            {
                ""
            } else {
                &message
            },
        );
        if is_send {
            app.borrow_mut().controls.journey.operation = None;
            app.borrow_mut().controls.journey.operation_case = None;
        }
        busy(&app, false);
        if succeeded
            && matches!(command, Command::Unlock)
            && app.borrow().controls.journey.revision == revision
        {
            let pending = app.borrow_mut().controls.pending_import.take();
            if let Some(pending) = pending {
                let valid = {
                    let a = app.borrow();
                    a.wallet.epoch == pending.wallet_epoch
                        && a.controls.case_epoch.get() == pending.case_epoch
                        && a.controls.journey.support == Some(journey::Support::Recovery)
                        && a.controls.journey.restore_backup
                        && input("backup-file").files().and_then(|f| f.get(0)).as_ref()
                            == Some(&pending.file)
                };
                if valid {
                    app.borrow_mut().controls.journey.recovery_needs_unlock = false;
                    dispatch(app.clone(), Command::Import);
                    return;
                }
                text("vault-note", "Existing votes unlocked. The pending import's context changed; choose Restore backup again for the intended file. Nothing was imported automatically.");
                render(&app.borrow());
                return;
            }
            if app.borrow().controls.journey.restore_backup
                && app.borrow().controls.journey.support == Some(journey::Support::Recovery)
            {
                text(
                    "vault-note",
                    "Existing votes unlocked. Choose Restore backup to import the selected file.",
                );
                render(&app.borrow());
                journey::focus("import-backup");
                return;
            }
        }
        if succeeded
            && matches!(command, Command::Unlock | Command::Import)
            && app.borrow().wallet.connected
        {
            refresh_work(&app, true);
        }
        if succeeded
            && matches!(
                command,
                Command::Commit
                    | Command::Reveal
                    | Command::Action(_)
                    | Command::Open(_)
                    | Command::Receipt
            )
        {
            app.borrow_mut().controls.home_dirty = true;
            refresh_work(&app, true);
            if !matches!(command, Command::Open(_)) {
                discover(&app, false);
            }
        }
        let unchanged = app.borrow().controls.journey.revision == revision;
        if unchanged {
            if succeeded && matches!(command, Command::Open(_) | Command::Read) {
                if app.borrow().controls.journey.view != journey::View::Case {
                    journey::show(&app, journey::View::Case, false);
                }
            } else if succeeded && matches!(command, Command::Draft(_) | Command::Change(_)) {
                reset_backup_picker();
                journey::show(&app, journey::View::Case, false);
                journey::focus("export-vault");
            } else if succeeded
                && matches!(command, Command::Unlock | Command::Import)
                && app.borrow().controls.journey.return_to_vote.is_some()
            {
                let target = app.borrow().controls.journey.return_to_vote;
                if app
                    .borrow()
                    .controls
                    .selected
                    .as_ref()
                    .is_some_and(|e| Some(e.snapshot.case_id) == target)
                {
                    let e = app.borrow().controls.selected.clone().unwrap();
                    let recorded = Uint256::hex(&e.snapshot.vote.commitment)
                        .is_ok_and(|v| v != Uint256::ZERO)
                        && [1, 2].contains(&e.snapshot.vote.committee);
                    if recorded && !app.borrow().controls.case_current {
                        text("vault-note", "Saved votes are available, but current case evidence must be refreshed before matching this vote or revealing.");
                        journey::focus("refresh-stale-case");
                        return;
                    }
                    if recorded
                        && view::can_return_to_reveal(&e.snapshot)
                        && local_record(&app.borrow(), &e).is_err()
                    {
                        app.borrow_mut().controls.journey.restore_backup = true;
                        app.borrow_mut().controls.journey.recovery_needs_unlock = false;
                        text("vault-note", "No saved vote matches this account, case and on-chain commitment. Choose its matching recovery file. Existing and imported records are kept; no reveal is enabled.");
                        render(&app.borrow());
                        journey::focus("backup-file");
                        return;
                    }
                    app.borrow_mut().controls.journey.return_to_vote = None;
                    journey::show(&app, journey::View::Case, false);
                    if !element("reveal-vote").has_attribute("disabled") {
                        journey::focus("reveal-vote");
                    } else {
                        journey::focus("next-heading");
                    }
                }
            } else if succeeded
                && matches!(command, Command::Unlock | Command::Import)
                && app.borrow().wallet.connected
                && app.borrow().controls.journey.view == journey::View::Home
                && !app.borrow().controls.journey.maintenance
            {
                journey::show(&app, journey::View::Home, false);
            } else if succeeded && matches!(command, Command::Export) {
                journey::focus("backup-file");
            } else if succeeded
                && matches!(command, Command::Verify)
                && app.borrow().controls.journey.view == journey::View::Case
                && !element("commit-vote").has_attribute("disabled")
            {
                journey::focus("commit-vote");
            } else if succeeded && is_send {
                if matches!(command, Command::Stake(..)) {
                    journey::focus("stake-heading");
                } else {
                    journey::show(&app, journey::View::Case, false);
                }
            } else if feedback == "stake-note"
                && app.borrow().controls.journey.support == Some(journey::Support::Stake)
            {
                if !succeeded {
                    journey::focus("stake-note");
                }
            } else if feedback_owner.as_deref() == Some(owner.name())
                && element(feedback_id(command))
                    .closest("[hidden]")
                    .ok()
                    .flatten()
                    .is_none()
            {
                focus_note(feedback_id(command));
            } else {
                focus_note(&format!("notice-{}", owner.name()));
            }
        }
        // This explicit return action targets an enabled input, after generic
        // result focus has run, including when already in Transactions.
        if matches!(command, Command::ResumeRequest)
            && unchanged
            && app.borrow().controls.journey.support == Some(journey::Support::Records)
        {
            journey::focus("receipt-hash");
        }
        if matches!(
            command,
            Command::Stake(..)
                | Command::Receipt
                | Command::Open(_)
                | Command::RefreshSelected
                | Command::ResumeRequest
                | Command::ReadStake
                | Command::CheckStake
        ) {
            let a = app.borrow();
            let need = a.controls.staking.refresh
                || (matches!(
                    command,
                    Command::ReadStake | Command::ResumeRequest | Command::Stake(..)
                ) && stake::pending(&a)
                    .ok()
                    .flatten()
                    .is_some_and(|(_, r)| r.staking()));
            drop(a);
            if matches!(command, Command::Stake(_, Some(_)))
                || (need && matches!(command, Command::CheckStake | Command::Receipt))
            {
                stake::discover(&app);
            }
            if need || matches!(command, Command::Stake(_, Some(_))) {
                poll_visible(&app);
            }
        }
    });
}

async fn backup_text() -> Result<String> {
    let f = input("backup-file")
        .files()
        .and_then(|v| v.get(0))
        .ok_or("SELECT_RECOVERY_FILE")?;
    if f.size() > swarm_core::recovery::MAX_FILE_BYTES as f64 {
        return Err("BACKUP_TOO_LARGE");
    }
    JsFuture::from(f.text())
        .await
        .map_err(|_| "BACKUP_READ_FAILED")?
        .as_string()
        .ok_or("BACKUP_READ_FAILED")
}
fn take_password(id: &str) -> String {
    let f = input(id);
    let p = f.value();
    f.set_value("");
    p
}
fn download(text: &str) -> Result<String> {
    let parts = Array::of1(&text.into());
    let options = web_sys::BlobPropertyBag::new();
    options.set_type("application/json");
    let blob = web_sys::Blob::new_with_str_sequence_and_options(&parts, &options)
        .map_err(|_| "DOWNLOAD_FAILED")?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(|_| "DOWNLOAD_FAILED")?;
    let anchor = document()
        .create_element("a")
        .map_err(|_| "DOWNLOAD_FAILED")?
        .dyn_into::<HtmlAnchorElement>()
        .map_err(|_| "DOWNLOAD_FAILED")?;
    anchor.set_href(&url);
    let filename = format!("swarm-review-recovery-{}.json", js_sys::Date::now() as u64);
    anchor.set_download(&filename);
    anchor.click();
    // Keep the URL alive until the browser has started the asynchronous save.
    let cleanup = Closure::once_into_js(move || {
        let _ = web_sys::Url::revoke_object_url(&url);
    });
    web_sys::window()
        .unwrap()
        .set_timeout_with_callback_and_timeout_and_arguments_0(cleanup.unchecked_ref(), 1000)
        .map_err(|_| "DOWNLOAD_FAILED")?;
    Ok(filename)
}
fn choose(app: &Rc<RefCell<App>>, e: CaseEvidence, ticket: u64) {
    let same_task = {
        let mut a = app.borrow_mut();
        let profile = a.profile.as_ref().unwrap().clone();
        let case = evidence::PublicCase {
            id: e.snapshot.case_id,
            case: e.snapshot.case.clone(),
            topics: e.topics.clone(),
            source: e.snapshot.source.clone(),
            target_moderation: e.target_moderation.clone(),
        };
        let same = a
            .controls
            .reading
            .as_ref()
            .is_some_and(|r| r.same_review(&profile, &case));
        if !same && a.controls.reading.is_some() {
            a.controls.restore.invalidate();
        }
        let review = a
            .controls
            .reading
            .take()
            .filter(|r| r.same_material(&profile, &case))
            .and_then(|r| r.review);
        a.controls.reading = Some(Reading {
            profile,
            case,
            review,
        });
        same
    };
    let keep = same_task
        && app.borrow().controls.review.as_ref().is_some_and(|r| {
            r.case_id == e.snapshot.case_id
                && r.meta_hash == e.snapshot.case.meta_hash
                && r.content_hash == e.snapshot.case.content_hash
                && r.round == e.snapshot.case.challenges
                && app
                    .borrow()
                    .profile
                    .as_ref()
                    .is_some_and(|p| p.deployment.guidelines.hash == r.guidelines_hash)
        });
    let changed = app
        .borrow()
        .controls
        .selected
        .as_ref()
        .is_none_or(|old| old.snapshot.case_id != e.snapshot.case_id);
    let preparing = case_actions(&e.snapshot, e.eligibility).allowed(Action::Commit);
    {
        let mut a = app.borrow_mut();
        let current = a.controls.visibility.accepts(ticket, document().hidden())
            && stake::accepts(&a.controls, &e.snapshot.source);

        if current {
            a.controls.moderator = Some(ModeratorEvidence {
                source: e.snapshot.source.clone(),
                moderator: e.snapshot.moderator.clone(),
                funds: e.funds.clone(),
            });
        }
        a.controls.journey.observed_at = journey::now();
        if current && !document().hidden() {
            if let Some(p) = a.profile.clone() {
                a.controls.remember_duty(&p, &e);
            }
            a.controls.journey.returned = false;
        }
        a.controls.journey.follow_case = Some(e.snapshot.case_id);
        a.controls.selected = Some(e);
        a.controls.case_current = current;
        a.controls.public_stale = false;
        a.controls.reading_only = false;
        a.controls.case_needs_review = false;
        if !keep {
            a.controls.journey.reviewed = false;
            a.controls.review = None;
            a.controls.changing = None;
        }
    }
    if !keep {
        input("guidelines-read").set_checked(false);
        input("content-read").set_checked(false);
    }
    if !keep && !same_task {
        text(
            "metadata",
            "Load the authenticated review documents for this case.",
        );
        text("guidelines", "Not loaded for this case.");
        text(
            "metadata-summary",
            "Load the review documents for this case.",
        );
        element("content-link").remove_attribute("href").unwrap();
    }
    if changed {
        if preparing {
            element("review-documents")
                .set_attribute("open", "")
                .unwrap();
        } else {
            element("review-documents")
                .remove_attribute("open")
                .unwrap();
        }
    }
    for id in ["vote-note", "actions-note", "challenge-note", "review-note"] {
        text(id, "");
    }
    text(
        "reveal-result",
        "Current evidence will be checked again when you reveal.",
    );
}

async fn removal_case(s: &Session, id: Uint256) -> Result<CaseEvidence> {
    let mut e = s.read(id, "latest").await?;
    if e.snapshot.case.action_type == 1 && e.target_moderation.is_some() {
        let status = evidence::read_removal_status(&s.profile, &e).await;
        s.current()?;
        if matches!(
            status,
            Err("SOURCE_BLOCK_CHANGED" | "SOURCE_CHAIN_CHANGED" | "CONTEXT_CHANGED")
        ) {
            return Err(status.unwrap_err());
        }
        e.removal_status = Some(status);
    }
    s.current()?;
    Ok(e)
}

async fn load_review(app: &Rc<RefCell<App>>, s: &Session) -> Result<String> {
    let token = app.borrow().controls.case_epoch.clone();
    let generation = token.get();
    let mut e = selected(&app.borrow())?.clone();
    if e.snapshot.case.action_type == 1 {
        app.borrow_mut().controls.case_current = false;
        let ticket = app.borrow().controls.visibility.ticket();
        e = removal_case(&s, e.snapshot.case_id).await?;
        if token.get() != generation {
            return Err("CANCELLED");
        }
        choose(app, e.clone(), ticket);
    }
    app.borrow_mut().controls.review = None;
    let weak = Rc::downgrade(app);
    let active = s.active.clone();
    let case_id = e.snapshot.case_id;
    let round = e.snapshot.case.challenges;
    let meta_hash = e.snapshot.case.meta_hash.clone();
    let current = Rc::new(move || {
        token.get() == generation
            && active()
            && weak.upgrade().is_some_and(|app| {
                app.borrow()
                    .controls
                    .selected
                    .as_ref()
                    .is_some_and(|selected| {
                        selected.snapshot.case_id == case_id
                            && selected.snapshot.case.challenges == round
                            && selected.snapshot.case.meta_hash == meta_hash
                    })
            })
    });
    let verified = app
        .borrow()
        .controls
        .reading
        .as_ref()
        .and_then(|r| r.review.as_ref()?.guidelines_text.clone());
    let guidelines = match verified {
        Some(g) => Ok(g),
        None => evidence::guidelines(&s.profile).await,
    };
    if !current() {
        return Err("CANCELLED");
    }
    if let Ok(g) = &guidelines {
        text("guidelines", g);
        if let Some(r) = app.borrow_mut().controls.reading.as_mut() {
            r.review = Some(evidence::VerifiedReview {
                guidelines_text: Some(g.clone()),
                guidelines_error: None,
                metadata: r.review.as_ref().and_then(|old| old.metadata.clone()),
                metadata_error: None,
            });
        }
    }
    let live = current.clone();
    let status = current.clone();
    let r = evidence::load_review(
        &s.profile,
        &e.snapshot.case.meta_hash,
        &e.topics,
        guidelines,
        move || live(),
        move |message| {
            if status() {
                text("metadata-summary", &message);
            }
        },
    )
    .await?;
    if !current() {
        return Err("CANCELLED");
    }
    s.current()?;
    let valid = r.metadata.is_some();
    if let Some(meta) = r.metadata.as_ref() {
        let mut a = app.borrow_mut();
        let titles = &mut a.controls.titles;
        if titles.len() < 64 {
            titles.insert(
                e.snapshot.case.meta_hash.clone(),
                (
                    meta.title.clone(),
                    format!("{} · {}", meta.entry_type, meta.topics.join(" · ")),
                    e.topics.clone(),
                ),
            );
        }
    }
    app.borrow_mut().controls.replace_material(r.clone());
    text(
        "metadata-summary",
        &r.metadata
            .as_ref()
            .map(|m| format!("{} · {} topic(s)", m.title, m.topics.len()))
            .unwrap_or_else(|| "Metadata could not be verified. See its details below.".into()),
    );
    let guidelines = r.guidelines_text.is_some();
    text(
        "metadata",
        &r.metadata.as_ref().map(view::metadata).unwrap_or_else(|| {
            format!(
                "Metadata is invalid or unavailable: {}",
                r.metadata_error.unwrap_or("UNKNOWN")
            )
        }),
    );
    text(
        "guidelines",
        &r.guidelines_text.clone().unwrap_or_else(|| {
            format!(
                "Pinned guideline content could not be verified: {}",
                r.guidelines_error.unwrap_or("UNKNOWN")
            )
        }),
    );
    if let Ok(url) = evidence::content_url(&s.profile, &e.snapshot.case.content_hash) {
        element("content-link")
            .set_attribute("href", &url)
            .map_err(|_| "INVALID_CONTENT_URL")?;
    }
    app.borrow_mut().controls.review = Some(ReviewBinding {
        case_id: e.snapshot.case_id,
        meta_hash: e.snapshot.case.meta_hash,
        content_hash: e.snapshot.case.content_hash,
        round: e.snapshot.case.challenges,
        guidelines_hash: s.profile.deployment.guidelines.hash.clone(),
        metadata_valid: valid,
        guidelines_valid: guidelines,
    });
    Ok(notice(if guidelines {
        "Review documents loaded. Read the guidelines and content before preparing a vote."
    } else {
        "Guidelines could not be authenticated. Vote preparation is blocked."
    }))
}

async fn show_case(app: &Rc<RefCell<App>>, s: &Session, id: Uint256) -> Result<()> {
    app.borrow_mut().controls.case_current = false;
    text(
        "reveal-result",
        "Refreshing case evidence. Previous readiness must not be reused.",
    );
    let ticket = app.borrow().controls.visibility.ticket();
    let e = s.read(id, "latest").await?;
    s.current()?;
    choose(app, e, ticket);
    render(&app.borrow());
    Ok(())
}
fn broadcast_result(app: &Rc<RefCell<App>>, s: &Session, result: Broadcast, stake: bool) -> String {
    let follow = app.borrow().controls.journey.operation_case;
    let original = app
        .borrow()
        .controls
        .journey
        .operation
        .clone()
        .unwrap_or_default();
    if stake {
        stake::broadcast(
            &mut app.borrow_mut(),
            s,
            &result.hash,
            result.warning.is_some(),
        );
    } else {
        let mut a = app.borrow_mut();
        a.controls.case_current = false;
        a.controls.moderator = None;
        a.controls.changing = None;
        a.controls.journey.follow_case = follow;
        drop(a);
        clear_dom();
    }

    text(
        "transaction-note",
        if result.warning.is_some() {
            "The wallet returned a hash. Keep it and check its receipt before another send."
        } else {
            "Submitted. Check the saved receipt for final confirmation. Do not send again."
        },
    );
    input("receipt-hash").set_value(&result.hash);
    text(
        "transaction",
        &format!(
            "Broadcast hash: {}\n{}\n{}\nCheck the saved receipt for the final result.",
            result.hash,
            original,
            result
                .warning
                .unwrap_or("Wallet returned a broadcast hash; confirmation is not yet checked.")
        ),
    );
    app.borrow_mut().controls.last_transaction = Some(TransactionReturn {
        hash: result.hash,
        voter: s.voter.clone(),
        profile: s.profile.clone(),
        context: original,
        stake,
        case_id: follow,
    });
    notice(if stake {
        ""
    } else if result.warning.is_some() {
        "Wallet returned a hash. Keep it and verify this request before sending again."
    } else {
        "Hash saved. Submission alone does not confirm success. Follow the saved receipt and current case."
    })
}
fn receipt_message(result: workflow::ReceiptResult) -> &'static str {
    if let Some(message) = result.journal_message {
        return message;
    }
    match result.status {
        workflow::ReceiptStatus::Unavailable => {
            "Receipt unavailable. Check this saved request again later. Do not resend."
        }
        workflow::ReceiptStatus::Confirmed => {
            "Included in a canonical block. No matching saved request was resolved by this lookup."
        }
        workflow::ReceiptStatus::Reverted => {
            "Revert observed. Verify the saved request before another action."
        }
    }
}

async fn execute(app: &Rc<RefCell<App>>, command: Command) -> Result<String> {
    // Vault operations do not require wallet access and never call a provider.
    let vault = app.borrow().vault.clone();
    match command {
        Command::Unlock => {
            let p = take_password("vault-password");
            let n = vault.unlock(&p).await?;
            return Ok(notice(&format!(
                "Private storage unlocked. Saved votes: {n}. Visible-page checks cover the connected account only."
            )));
        }
        Command::Export => {
            let raw = vault.export_backup().await?;
            let filename = download(&raw)?;
            return Ok(format!("Download requested: {filename}. If prompted, choose Save. Once saved, select that file below to verify it. Moderator cannot tell whether the browser saved it."));
        }
        Command::Import | Command::Verify => {
            if matches!(command, Command::Import)
                && !vault.is_unlocked()
                && vault.has_saved_data()?
            {
                let file = input("backup-file")
                    .files()
                    .and_then(|f| f.get(0))
                    .ok_or("SELECT_RECOVERY_FILE")?;
                let mut a = app.borrow_mut();
                a.controls.pending_import = Some(PendingImport {
                    file,
                    wallet_epoch: a.wallet.epoch,
                    case_epoch: a.controls.case_epoch.get(),
                });
                // Keep the selected file and its password in the existing form.
                // Only an explicit successful local unlock resumes this import.
                return Err("VAULT_LOCKED");
            }
            let epoch = app.borrow().wallet.epoch;
            let vault_generation = vault.generation();
            let expected = if matches!(command, Command::Verify) {
                let a = app.borrow();
                if a.controls.journey.view == journey::View::Case
                    && !a.controls.journey.maintenance
                    && a.controls.journey.support != Some(journey::Support::Recovery)
                {
                    Some(local_record(&a, selected(&a)?)?)
                } else {
                    None
                }
            } else {
                None
            };
            let p = take_password("backup-password");
            let raw = backup_text().await?;
            if app.borrow().wallet.epoch != epoch || vault.generation() != vault_generation {
                return Err("CONTEXT_CHANGED");
            }
            let p = if p.is_empty() { None } else { Some(p.as_str()) };
            let (n, skipped) = if matches!(command, Command::Import) {
                vault.import_backup(&raw, p).await?
            } else {
                vault.verify_backup(&raw, p, expected.as_ref()).await?
            };
            if skipped > 0 {
                return Ok(format!("Verified {n} matching records. Skipped {skipped} records whose secrets did not match. Keep the original file and check your saved votes."));
            }
            if let Some(vote) = expected {
            return Ok(format!("This file contains your exact vote for Case {}. Keep the file and password until settlement. Review the vote here before wallet approval.", vote.case_id));
        }
        if matches!(command, Command::Verify) {
            return Ok(format!("File checked. It covers {n} matching saved vote records."));
        }
            let current_covered = {
                let a = app.borrow();
                selected(&a)
                    .ok()
                    .filter(|e| case_actions(&e.snapshot, e.eligibility).allowed(Action::Commit))
                    .and_then(|e| local_record(&a, e).ok())
                    .map(|v| vault.is_backed_up(&v.context()).unwrap_or(false))
            };
            return Ok(notice(&match current_covered {
                Some(true) => "Recovery for your current saved choice is verified.".into(),
                Some(false) => {
                    "This file does not cover your current choice. Export and verify new recovery."
                        .into()
                }
                None => format!("Recovery checked: {n} exact choice records covered."),
            }));
        }
        Command::ResumeRequest => {
            #[cfg(feature = "isolated-moderator")]
            session(app)?.current()?;
            let (profile, voter) = {
                let a = app.borrow();
                (
                    a.profile.clone().ok_or("PROFILE_REQUIRED")?,
                    a.wallet.account.clone().ok_or("WALLET_NOT_CONNECTED")?,
                )
            };
            let (profile, row) = crate::moderator::requests::blocking(&profile, &voter)?
                .ok_or("REQUEST_NOT_FOUND")?;
            if row.staking() {
                app.borrow_mut().controls.staking.invalidate();
                if let Some(h) = &row.hash {
                    input("receipt-hash").set_value(h);
                }
                journey::open_support(app, journey::Support::Stake);
                return Ok(String::new());
            }
            let context = format!(
                "{} · {}\nAccount: {}\nChain: {} · Moderation: {}\nDestination: {}",
                crate::moderator::requests::label(&row.action),
                row.case_id
                    .as_ref()
                    .map(|id| format!("Case {id}"))
                    .unwrap_or_else(|| "Stake / account action".into()),
                row.voter,
                row.chain,
                row.contract,
                row.to
            );
            let hash = row.hash.unwrap_or_default();
            input("receipt-hash").set_value(&hash);
            text("transaction", &context);
            app.borrow_mut().controls.last_transaction = Some(TransactionReturn {
                hash,
                voter: row.voter.clone(),
                profile,
                context,
                stake: row.case_id.is_none(),
                case_id: row
                    .case_id
                    .as_deref()
                    .and_then(|id| Uint256::decimal(id).ok()),
            });
            journey::open_support(app, journey::Support::Records);
            let message = notice(
                "Check this saved request. If its hash is missing, copy it from your wallet activity. Nothing will be resent.",
            );
            journey::focus("receipt-hash");
            return Ok(message);
        }
        Command::Receipt => {
            let current = session(app)?;
            let hash = input("receipt-hash").value();
            let blocking = stake::pending(&app.borrow())?;
            if blocking.as_ref().is_some_and(|(_, r)| r.staking()) {
                return Err("REQUEST_HISTORY_CONFLICT");
            }
            let pending_row = blocking.as_ref().map(|(_, r)| r.clone());
            let profile = if let Some((p, _)) = blocking {
                p
            } else {
                let state = app.borrow();
                match state.controls.last_transaction.as_ref() {
                    Some(tx) if tx.hash.eq_ignore_ascii_case(&hash) => tx.profile.clone(),
                    _ => state.profile.clone().ok_or("PROFILE_REQUIRED")?,
                }
            };
            let status = if let Some(row) = pending_row.as_ref() {
                if !app.borrow_mut().controls.start_check(row, &hash) {
                    return Err("REQUEST_BUSY_IN_ANOTHER_TAB");
                }
                let active = || current.current().is_ok() && input("receipt-hash").value() == hash;
                let checked = workflow::check_receipt(&profile, &hash, Some((row, &active))).await;
                current.current()?;
                let phase = app.borrow_mut().controls.finish_check(row, &hash, &checked);
                if !active() {
                    return Err("CONTEXT_CHANGED");
                }
                if phase != Check::Final {
                    if phase == Check::Mismatch {
                        return Err("REQUEST_TRANSACTION_MISMATCH");
                    }
                    let message = app.borrow().controls.request_message(row);
                    return Ok(notice(&message));
                }
                checked?
            } else {
                workflow::receipt(&profile, &hash).await?
            };

            {
                current.current()?;
                if input("receipt-hash").value() != hash {
                    return Err("CONTEXT_CHANGED");
                }
            }
            let hash = status.hash.clone();
            if let Some(tx) = app.borrow_mut().controls.last_transaction.as_mut() {
                if crate::moderator::requests::load(&tx.profile, &tx.voter)?
                    .iter()
                    .any(|r| {
                        r.settled
                            && r.resolved_hash.as_deref() == Some(&hash)
                            && r.case_id.as_deref()
                                == tx.case_id.map(|id| id.to_decimal()).as_deref()
                            && (r.hash.as_deref() == Some(tx.hash.as_str())
                                || tx.hash.is_empty() && r.hash.is_none())
                    })
                {
                    tx.hash = hash.clone();
                }
            }
            let context = app
                .borrow()
                .controls
                .last_transaction
                .as_ref()
                .filter(|tx| tx.hash.eq_ignore_ascii_case(&hash))
                .map(|tx| tx.context.clone())
                .unwrap_or_default();
            let saved = crate::moderator::requests::load(&profile, &current.voter)?;
            let status = match saved.iter().find(|r| {
                r.settled
                    && r.resolved_hash
                        .as_deref()
                        .is_some_and(|v| v.eq_ignore_ascii_case(&hash))
            }) {
                Some(row) if row.staking() => stake::result(row),
                Some(row) => format!(
                    "{} · {} and final.",
                    crate::moderator::requests::label(&row.action),
                    row.resolved_outcome().unwrap_or("unverified")
                ),
                _ => receipt_message(status).to_owned(),
            };
            text("transaction", &format!("{hash}\n{context}\n{status}"));
            return Ok(notice(&status));
        }
        _ => {}
    }
    if !app.borrow().wallet.connected
        && matches!(
            command,
            Command::Open(_) | Command::Read | Command::RefreshSelected | Command::Review
        )
    {
        let id = match command {
            Command::Open(id) => id,
            _ => Uint256::decimal(&input("case-id").value()).map_err(|e| e.0)?,
        };
        return open_public(app, id).await;
    }
    let mut s = session(app)?;
    if let Command::Stake(action, earlier) = command {
        if let Some(i) = earlier {
            s.profile = stake::withdrawal_profile(&app.borrow(), i)?;
        }
        s.profile.purpose.check_staking(action).map_err(|e| e.0)?;
    }
    if matches!(
        command,
        Command::Commit | Command::Reveal | Command::Action(_) | Command::Stake(..)
    ) {
        s.request_boundary =
            Some(crate::moderator::requests::boundary(&s.profile, &s.voter).await?);
        s.current()?;
    }
    let message = match command {
        Command::CheckStake => {
            let pending = stake::panel_journal(&app.borrow())?.pending;
            let (p, row) = pending
                .filter(|(_, r)| r.staking())
                .ok_or("REQUEST_NOT_FOUND")?;
            let supplied = element("stake-recovery")
                .has_attribute("open")
                .then(|| input("stake-hash").value().trim().to_owned());
            stake::check(app, &s, &p, &row, supplied).await?;
            String::new()
        }
        Command::Read | Command::RefreshSelected | Command::Open(_) => {
            let revision = app.borrow().controls.journey.revision;
            let id = match command {
                Command::Open(id) => id,
                Command::RefreshSelected => {
                    app.borrow()
                        .controls
                        .selected
                        .as_ref()
                        .ok_or("SELECT_CASE_FIRST")?
                        .snapshot
                        .case_id
                }
                _ => Uint256::decimal(&input("case-id").value()).map_err(|e| e.0)?,
            };
            input("case-id").set_value(&id.to_decimal());
            show_case(app, &s, id).await?;
            if app.borrow().controls.journey.revision==revision {
                resume_review(app);
            }
            let may_show = {
                let a = app.borrow();
                a.controls.journey.revision == revision
                    && a.controls.journey.view != journey::View::Case
            };
            if may_show {
                journey::show(app, journey::View::Case, false);
            }
            let prepare_review = {
                let a = app.borrow();
                a.controls.journey.revision == revision
                    && a.controls.selected.as_ref().is_some_and(|e| {
                        Uint256::hex(&e.snapshot.vote.commitment) == Ok(Uint256::ZERO)
                            && (1..=4).contains(&e.snapshot.case.phase)
                    })
                    && a.controls
                        .review
                        .as_ref()
                        .is_none_or(|r| !r.metadata_valid || !r.guidelines_valid)
            };
            if prepare_review {
                // Return the verified case immediately. Document retrieval must
                // not hold the foreground operation or delay a returning duty.
                load_case_material(app, Some(s));
            }
            notice("Selected case refreshed from verified evidence.")
        }
        Command::RemovalStatus => {
            let id = app
                .borrow()
                .controls
                .selected
                .as_ref()
                .ok_or("SELECT_CASE_FIRST")?
                .snapshot
                .case_id;
            app.borrow_mut().controls.case_current = false;
            let ticket = app.borrow().controls.visibility.ticket();
            let e = removal_case(&s, id).await?;
            let checked = e.removal_status.as_ref().is_some_and(|r| r.is_ok());
            choose(app, e, ticket);
            notice(if checked {
                "Current topic ownership checked. The case decision and your vote duties are unchanged."
            } else {
                "Listing status could not be checked. Case and vote actions still use their own fresh evidence."
            })
        }
        Command::Review => load_review(app, &s).await?,
        Command::Draft(vote) => {
            let e = selected(&app.borrow())?.clone();
            if !review_allowed(&app.borrow(), &e, vote) {
                return Err("REVIEW_REQUIRED");
            }
            s.draft(e.snapshot.case_id, vote).await?;
            notice("Private vote saved locally. No transaction was sent.")
        }
        Command::Change(vote) => {
            let e = selected(&app.borrow())?.clone();
            let original = app
                .borrow()
                .controls
                .changing
                .clone()
                .ok_or("CHOICE_PROTECTED")?;
            if local_record(&app.borrow(), &e)? != original
                || !review_allowed(&app.borrow(), &e, vote)
            {
                return Err("REVIEW_REQUIRED");
            }
            s.change_choice(&original, vote).await?;
            app.borrow_mut().controls.changing = None;
            notice("Private choice updated locally. No transaction was sent.")
        }
        Command::Commit => {
            let e = selected(&app.borrow())?.clone();
            let v = local_record(&app.borrow(), &e)?;
            if !review_allowed(&app.borrow(), &e, v.vote) {
                return Err("REVIEW_REQUIRED");
            }
            let context = (
                app.borrow().wallet.epoch,
                app.borrow().controls.case_epoch.get(),
                app.borrow().controls.journey.revision,
            );
            let result = s
                .commit(&v, || {
                    let request = case_submission_request(&app.borrow()).ok().flatten();
                    if let Some(request) = request {
                        app.borrow_mut().controls.awaiting_wallet = Some(request);
                        render_submission_status(&app.borrow());
                    }
                })
                .await?;
            if context
                != (
                    app.borrow().wallet.epoch,
                    app.borrow().controls.case_epoch.get(),
                    app.borrow().controls.journey.revision,
                )
            {
                return Err("CONTEXT_CHANGED_AFTER_SEND");
            }
            broadcast_result(app, &s, result, false)
        }
        Command::Reveal => {
            let id = selected(&app.borrow())?.snapshot.case_id;
            let result = s.reveal(id).await?;
            broadcast_result(app, &s, result, false)
        }
        Command::Action(action) => {
            let e = selected(&app.borrow())?.clone();
            let c = &e.snapshot.case;
            let context = (
                app.borrow().wallet.epoch,
                app.borrow().controls.case_epoch.get(),
                app.borrow().controls.journey.revision,
            );
            let result = s
                .action(
                    e.snapshot.case_id,
                    action,
                    c.challenges,
                    c.preliminary,
                    || {
                        let request = case_submission_request(&app.borrow()).ok().flatten();
                        if let Some(request) = request {
                            app.borrow_mut().controls.awaiting_wallet = Some(request);
                            render_submission_status(&app.borrow());
                        }
                    },
                )
                .await?;
            if action == Action::Claim
                && context
                    != (
                        app.borrow().wallet.epoch,
                        app.borrow().controls.case_epoch.get(),
                        app.borrow().controls.journey.revision,
                    )
            {
                return Err("CONTEXT_CHANGED_AFTER_SEND");
            }
            broadcast_result(app, &s, result, false)
        }
        Command::Stake(action, _) => {
            input("receipt-hash").set_value("");
            text("transaction-note", "");
            input("stake-hash").set_value("");
            let result = s.stake_action(action).await?;
            s.current()?;
            broadcast_result(app, &s, result, true)
        }
        _ => return Err("INVALID_ACTION"),
    };
    Ok(message)
}

// Refuse simultaneous sends across tabs instead of queuing a stale action.
async fn coordinated(a: &Rc<RefCell<App>>, command: Command) -> Result<String> {
    if matches!(command, Command::Receipt) {
        let s = session(a)?;
        let pending = stake::pending(&a.borrow())?;
        if let Some((p, row)) = pending.filter(|(_, r)| r.staking()) {
            let hash = input("receipt-hash").value();
            return stake::check(a, &s, &p, &row, Some(hash)).await;
        }
    }
    if !matches!(
        command,
        Command::Draft(_)
            | Command::Change(_)
            | Command::Commit
            | Command::Reveal
            | Command::Action(_)
            | Command::Stake(..)
            | Command::Receipt
    ) {
        return execute(a, command).await;
    }
    let epoch = a.borrow().wallet.epoch;
    let state = a.clone();
    crate::moderator::requests::locked(move || {
        let state = state.clone();
        async move {
            if state.borrow().wallet.epoch != epoch {
                Err("CONTEXT_CHANGED")
            } else {
                execute(&state, command).await
            }
        }
    })
    .await
}

fn editing_control() -> bool {
    document().active_element().is_some_and(|e| e.matches("textarea,select,input:not([type=checkbox]):not([type=radio]):not([type=button]):not([type=submit]),[contenteditable=true]").unwrap_or(true))
}
fn poll_owns_ui(app: &Rc<RefCell<App>>, revision: u64, interaction: u64) -> bool {
    let a = app.borrow();
    !document().hidden()
        && !a.busy
        && a.controls.pending.is_none()
        && a.controls.changing.is_none()
        && a.controls.journey.revision == revision
        && a.controls.journey.interaction.get() == interaction
        && !a.controls.journey.pointer_down.get()
        && !a.controls.journey.key_down.get()
        && !document()
            .get_selection()
            .ok()
            .flatten()
            .is_some_and(|selection| !selection.is_collapsed())
        && !editing_control()
}

pub(super) fn poll_visible(app: &Rc<RefCell<App>>) {
    if document().hidden() {
        return;
    }
    flush_home(app);
    if app.borrow().controls.staking.dirty {
        let (rev, interaction) = {
            let a = app.borrow();
            (
                a.controls.journey.revision,
                a.controls.journey.interaction.get(),
            )
        };
        if poll_owns_ui(app, rev, interaction) {
            app.borrow_mut().controls.staking.dirty = false;
            render(&app.borrow());
        }
    }
    check_submission(app, Trigger::Auto);
    // Personal deadlines remain live even while the case view is busy or
    // discovery is paused. These reads never inspect private vote contents.
    let check_work = {
        let a = app.borrow();
        a.wallet.connected && !document().hidden() && !a.controls.work_loading
    };
    if check_work {
        let mut a = app.borrow_mut();
        a.controls.work_pass = a.controls.work_pass.wrapping_add(1);
        let reload = a.controls.work_pass == 1
            || a.controls.work_pass % 4 == 0
            || a.controls.incomplete_sources;
        drop(a);
        refresh_work(app, reload);
    }
    // Discovery has its own in-flight and epoch guards. Foreground operations
    // defer rendering and case changes, not the independent read queue.
    if document().hidden() {
        return;
    }
    let turn = {
        let mut a = app.borrow_mut();
        a.controls.poll_turn = a.controls.poll_turn.wrapping_add(1);
        a.controls.poll_turn
    };
    let due = app
        .borrow()
        .controls
        .opportunities
        .iter()
        .any(journey::transition_due);
    let now = journey::wall();
    let widening_due = app.borrow().controls.rechecks.iter()
        .any(|r| !r.failed() && r.at != 0 && r.at <= now && r.at <= r.deadline);
    if turn % 2 == 0 || due || widening_due || !app.borrow().controls.discovery_checked {
        discover(app, false);
    }
    poll_selected(app, Some(turn));
}

// Identity controls which evidence can be retained. Pointer and keyboard
// activity control only when the rest of the page may be redrawn.
struct CasePoll {
    epoch: u64,
    wallet: u64,
    visibility: u64,
    case: Option<Uint256>,
    account: String,
    contract: String,
    chain: u64,
    manual: Cell<bool>,
}
impl CasePoll {
    fn new(a: &App, s: &Session, manual: bool) -> Self {
        Self {
            epoch: a.controls.case_epoch.get(),
            wallet: a.wallet.epoch,
            visibility: a.controls.visibility.ticket(),
            case: a.controls.selected.as_ref().map(|e| e.snapshot.case_id),
            account: s.voter.clone(),
            contract: s.profile.deployment.moderation.address.clone(),
            chain: s.profile.deployment.chain_id,
            manual: Cell::new(manual),
        }
    }
    fn current(&self, a: &App) -> bool {
        let c = &a.controls;
        self.epoch == c.case_epoch.get()
            && self.wallet == a.wallet.epoch
            && a.wallet.connected
            && a.wallet.account.as_deref() == Some(&self.account)
            && a.wallet.chain == Some(self.chain)
            && a.profile.as_ref().is_some_and(|p| {
                p.deployment.chain_id == self.chain
                    && p.deployment
                        .moderation
                        .address
                        .eq_ignore_ascii_case(&self.contract)
            })
            && c.visibility.accepts(self.visibility, document().hidden())
            && self.case == c.selected.as_ref().map(|e| e.snapshot.case_id)
    }
    fn owns_reveal(&self, a: &App) -> bool {
        self.current(a)
            && a.controls.journey.view == journey::View::Case
            && !a.controls.case_needs_review
            && !a.busy
            && a.controls.pending.is_none()
            && a.controls.changing.is_none()
            && a.controls
                .polling
                .as_ref()
                .is_some_and(|p| std::ptr::eq(self, p.as_ref()))
    }
}
fn apply_readiness(
    a: &mut App,
    poll: &CasePoll,
    due: &CaseSnapshot,
    checked: Result<(CaseEvidence, Option<&'static str>)>,
) {
    if !poll.owns_reveal(a) {
        return;
    }
    let Some(current) = a.controls.selected.as_ref().map(|e| &e.snapshot) else {
        return;
    };
    if current.case_id != due.case_id
        || current.source != due.source
        || current.vote.commitment != due.vote.commitment
        || current.vote.round != due.vote.round
        || current.vote.committee != due.vote.committee
        || current.case.challenges != due.case.challenges
        || current.case.phase != due.case.phase
        || current.case.phase_deadline != due.case.phase_deadline
        || current.vote.revealed != due.vote.revealed
        || current.vote.settled != due.vote.settled
    {
        return;
    }
    match checked {
        Ok((latest, reason))
            if stake::accepts(&a.controls, &latest.snapshot.source)
                && latest.snapshot.source.number >= current.source.number
                && latest.snapshot.case_id == due.case_id
                && latest.snapshot.vote.round == due.vote.round
                && latest.snapshot.vote.committee == due.vote.committee
                && latest.snapshot.case.content_hash == due.case.content_hash
                && latest.snapshot.case.meta_hash == due.case.meta_hash
                && latest.snapshot.vote.commitment == due.vote.commitment =>
        {
            let s = &latest.snapshot;
            let profile = a.profile.as_ref().unwrap();
            a.controls.set_hold(profile, s, reason);
            a.controls.remember_duty(profile, &latest);
            a.controls.selected = Some(latest);
            a.controls.case_current = true;
            a.controls.journey.observed_at = journey::now();
            a.controls.journey.returned = false;
        }
        result => {
            a.controls.set_hold(
                a.profile.as_ref().unwrap(),
                due,
                Some(result.err().unwrap_or("CONTEXT_CHANGED")),
            );
        }
    }
}

// The manual path may join this case's check but never initiates a send.

fn poll_selected(app: &Rc<RefCell<App>>, turn: Option<usize>) {
    let readiness_only = turn.is_none();
    let Ok(session) = session(app) else { return };
    let (revision, interaction, previous, stake) = {
        let a = app.borrow();
        let c = &a.controls;
        if a.busy || document().hidden() || c.pending.is_some() || c.changing.is_some() {
            return;
        }
        let previous = if c.journey.view == journey::View::Case && !c.case_needs_review {
            c.selected.clone()
        } else {
            None
        };
        if readiness_only && (current_reveal_hold(&a).is_none() || previous.is_none()) {
            return;
        }
        if let Some(poll) = c.polling.as_ref().filter(|p| p.current(&a)) {
            if readiness_only && poll.owns_reveal(&a) {
                poll.manual.set(true);
                render_reveal_status(&a, &stake::journal(&a));
            }
            return;
        }
        let stake = !readiness_only
            && !c.staking.reading
            && (c.staking.refresh
                || (c.journey.support == Some(journey::Support::Stake)
                    && turn.is_some_and(|n| n % 4 == 0)));
        (
            c.journey.revision,
            c.journey.interaction.get(),
            previous,
            stake,
        )
    };
    if previous.is_none() && !stake {
        return;
    }
    let poll = Rc::new(CasePoll::new(&app.borrow(), &session, readiness_only));
    app.borrow_mut().controls.polling = Some(poll.clone());
    if readiness_only {
        let a = app.borrow();
        render_reveal_status(&a, &stake::journal(&a));
    }
    let app = app.clone();
    spawn_local(async move {
        if session.current().is_ok() && stake {
            let _ = stake::read(&app, &session).await;
            if session.current().is_ok() && poll_owns_ui(&app, revision, interaction) {
                render(&app.borrow());
            }
        }
        if let Some(old) = previous.filter(|_| !readiness_only) {
            if poll_owns_ui(&app, revision, interaction) && session.current().is_ok() {
                let changed = if app.borrow().controls.journey.returned
                    || !app.borrow().controls.case_current
                    || monitor::freshness(old.snapshot.source.timestamp, journey::wall(), None)
                        != monitor::Status::Verified
                {
                    Ok(true)
                } else {
                    evidence::case_changed(&session.profile, &session.voter, &old).await
                };
                if (changed != Ok(false) || !app.borrow().controls.case_current)
                    && poll_owns_ui(&app, revision, interaction)
                    && session.current().is_ok()
                {
                    let updated = removal_case(&session, old.snapshot.case_id).await;
                    if poll_owns_ui(&app, revision, interaction)
                        && session.current().is_ok()
                        && poll.current(&app.borrow())
                    {
                        let mut a = app.borrow_mut();
                        match updated {
                            Ok(e)
                                if stake::accepts(&a.controls, &e.snapshot.source)
                                    && e.snapshot.case_id == old.snapshot.case_id
                                    && (e.snapshot.case.challenges
                                        == old.snapshot.case.challenges
                                        || Uint256::hex(&old.snapshot.vote.commitment)
                                            .is_ok_and(|v| v != Uint256::ZERO)
                                            && e.snapshot.vote.commitment
                                                == old.snapshot.vote.commitment)
                                    && e.snapshot.case.content_hash
                                        == old.snapshot.case.content_hash
                                    && e.snapshot.case.meta_hash == old.snapshot.case.meta_hash =>
                            {
                                a.controls.moderator = Some(ModeratorEvidence {
                                    source: e.snapshot.source.clone(),
                                    moderator: e.snapshot.moderator.clone(),
                                    funds: e.funds.clone(),
                                });
                                a.controls.remember_duty(&session.profile, &e);
                                a.controls.selected = Some(e);
                                a.controls.case_current = true;
                                a.controls.case_needs_review = false;
                                a.controls.journey.observed_at = journey::now();
                                a.controls.journey.returned = false;
                            }
                            Ok(_) => {
                                a.controls.case_current = false;
                                a.controls.case_needs_review = true;
                            }
                            Err(_) => {
                                a.controls.case_current = false;
                            }
                        }
                    }
                }
            }
        }
        let due = {
            let a = app.borrow();
            a.controls
                .selected
                .as_ref()
                .filter(|e| {
                    poll.owns_reveal(&a)
                        && view::can_return_to_reveal(&e.snapshot)
                        && e.snapshot.case.phase == 3
                })
                .map(|e| e.snapshot.clone())
        };
        if let Some(due) = due {
            let checked = session.reveal_status(due.case_id).await;
            if session.current().is_ok() {
                apply_readiness(&mut app.borrow_mut(), &poll, &due, checked);
            }
        }
        {
            let mut a = app.borrow_mut();
            if !a
                .controls
                .polling
                .as_ref()
                .is_some_and(|p| Rc::ptr_eq(p, &poll))
            {
                return;
            }
            a.controls.polling = None;
            if !poll.current(&a) {
                return;
            }
            a.controls.home_dirty = true;
        }
        if poll_owns_ui(&app, revision, interaction) {
            render(&app.borrow());
            flush_home(&app);
        } else {
            app.borrow_mut().controls.staking.dirty = true;
            let a = app.borrow();
            if a.controls.journey.view == journey::View::Case && !a.busy {
                render_reveal_status(&a, &stake::journal(&a));
            }
        }
    });
}
