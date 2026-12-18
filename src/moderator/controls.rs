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
#[path = "journey.rs"]
mod journey;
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
    journey::connected(app);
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
    Ok(crate::moderator::requests::load(profile, voter)?
        .into_iter()
        .rev()
        .find(|r| {
            matches!(r.action.as_str(), "commit" | "claim(uint256,address)")
                && r.case_id.as_deref() == Some(id.to_decimal().as_str())
        }))
}

fn render_submission_status(app: &App) {
    let request = case_submission_request(app).ok().flatten();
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
        text("settlement-summary", "This saved settlement request belongs to the displayed case and account. Current vote evidence is unavailable; its obligation and payout have not been verified at this read.");
    }
    if claim && !request.settled {
        text("settlement-note", "");
    }
    let progress = app
        .controls
        .submission_check
        .as_ref()
        .filter(|c| c.request == request);
    let message = if claim && request.unsent() {
        "Settlement was declined or stopped before sending. This vote still needs settlement unless another caller has completed it."
    } else if request.unsent() {
        "The wallet request was declined or stopped before sending. Your saved decision is retained."
    } else if request.settled {
        match request.resolved_outcome() {
            Some("confirmed") if claim => "Settlement transaction confirmed by its finalized receipt. The case's verified vote state shows the completed obligation.",
            Some("confirmed") => "Vote submission transaction confirmed by the saved finalized receipt. The case shows your recorded vote and its reveal timing.",
            Some("cancelled") if claim => "Settlement request cancelled by a verified same-nonce transaction. That cancellation did not settle the vote; follow the current case state.",
            Some("cancelled") => "Vote request cancelled by a verified same-nonce transaction. No vote was sent by that cancellation.",
            _ if claim => "Settlement transaction reverted. This transaction did not settle the vote. Refresh case evidence before another attempt.",
            _ => "Vote transaction reverted. Refresh case evidence before another attempt.",
        }
    } else if let Some(progress) = progress {
        &progress.note
    } else if claim && request.hash.is_some() {
        "Settlement sent. Checking the saved transaction automatically. Another send stays blocked until its outcome is verified."
    } else if request.hash.is_some() {
        "Vote sent. Checking the saved transaction automatically. Another submission stays blocked until its outcome is verified."
    } else if claim {
        "Settlement outcome uncertain: no hash was saved. Another send is blocked because this request may have reached the network. Recover it from wallet activity; do not send again."
    } else {
        "Vote submission is uncertain: no transaction hash was saved. A second send is blocked because the first may have reached the network. Recover this request from wallet activity; do not submit again."
    };
    text(&format!("{prefix}-status-text"), message);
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
            "Check settlement"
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

fn render_reveal_status(app: &App) {
    let e = app.controls.selected.as_ref();
    let hold = app.controls.reveal_hold.as_ref().filter(|h| {
        e.is_some_and(|e| {
            let s = &e.snapshot;
            app.controls.case_current
                && view::can_return_to_reveal(s)
                && s.case.phase == 3
                && h.case_id == s.case_id
                && h.round == s.case.challenges
                && h.commitment == s.vote.commitment
                && h.deadline == s.case.phase_deadline
        })
    });
    journey::hidden("reveal-hold", hold.is_none());
    if let Some(hold) = hold {
        text("reveal-hold-text", &view::reveal_hold_note(hold.reason));
        disabled("reveal-vote", true);
        disabled("retry-reveal-status", app.busy || app.controls.polling);
        if matches!(hold.reason, "WINDOW_EXPIRED" | "INCLUSION_BUDGET") {
            journey::hidden("unlock-saved-vote", true);
        }
    }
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

fn check_submission(app: &Rc<RefCell<App>>, manual: bool) {
    if app.borrow().busy || document().hidden() || app.borrow().controls.pending.is_some() {
        return;
    }
    let request = match case_submission_request(&app.borrow()) {
        Ok(Some(r)) if !r.settled => r,
        _ => return,
    };
    if request.hash.is_none() {
        if manual {
            dispatch(app.clone(), Command::ResumeRequest);
        }
        return;
    }
    let (profile, epoch, case_epoch, revision, attempts) = {
        let a = app.borrow();
        let previous = a
            .controls
            .submission_check
            .as_ref()
            .filter(|c| c.request == request);
        if previous.is_some_and(|c| c.running || !manual && c.attempts >= 8) {
            return;
        }
        (
            a.profile.clone().unwrap(),
            a.wallet.epoch,
            a.controls.case_epoch.get(),
            a.controls.journey.revision,
            if manual {
                0
            } else {
                previous.map_or(0, |c| c.attempts)
            },
        )
    };
    let note = app
        .borrow()
        .controls
        .submission_check
        .as_ref()
        .filter(|c| c.request == request)
        .map(|c| c.note.clone())
        .unwrap_or_else(|| {
            if request.action == "claim(uint256,address)" {
                "Settlement sent. Checking its saved hash…"
            } else {
                "Vote sent. Checking its saved hash…"
            }
            .into()
        });
    app.borrow_mut().controls.submission_check = Some(SubmissionCheck {
        request: request.clone(),
        note,
        attempts: attempts + 1,
        running: true,
    });
    render_submission_status(&app.borrow());
    let app = app.clone();
    spawn_local(async move {
        let weak = Rc::downgrade(&app);
        let current: Rc<dyn Fn() -> bool> = Rc::new(move || {
            weak.upgrade().is_some_and(|a| {
                let a = a.borrow();
                a.wallet.connected
                    && a.wallet.epoch == epoch
                    && a.controls.case_epoch.get() == case_epoch
                    && a.controls.journey.revision == revision
                    && a.controls.journey.view == journey::View::Case
            })
        });
        let p = profile.clone();
        let r = request.clone();
        let live = current.clone();
        let result = crate::browser::coordination::run_if_available(
            "swarm-moderator-requests-v1",
            crate::browser::coordination::Errors {
                unavailable: "REQUEST_COORDINATION_UNAVAILABLE",
                busy: "REQUEST_BUSY_IN_ANOTHER_TAB",
                failed: "REQUEST_COORDINATION_FAILED",
            },
            move || {
                let p = p.clone();
                let r = r.clone();
                let live = live.clone();
                async move { workflow::submission_receipt(&p, &r, live.as_ref()).await }
            },
        )
        .await
        .and_then(|r| r);
        if !current() {
            if app
                .borrow()
                .controls
                .submission_check
                .as_ref()
                .is_some_and(|c| c.request == request)
            {
                app.borrow_mut().controls.submission_check = None;
            }
            return;
        }
        let refreshed = case_submission_request(&app.borrow()).ok().flatten();
        let Some(refreshed) = refreshed.filter(|r| r.same_submission(&request)) else {
            app.borrow_mut().controls.submission_check = None;
            return;
        };
        let mut note = result.map(str::to_owned).unwrap_or_else(|error|
            format!("Could not verify this request. Its outcome remains unresolved; a second send stays blocked. {}", view::error(error)));
        if attempts + 1 >= 8 && !refreshed.settled {
            note.push_str(" Automatic checking is paused after eight attempts. Use the check button beside this request to retry.");
        }
        app.borrow_mut().controls.submission_check = Some(SubmissionCheck {
            request: refreshed,
            note,
            attempts: attempts + 1,
            running: false,
        });
        // Only status text changes here; no case navigation, input, review or focus change.
        render_submission_status(&app.borrow());
    });
}

#[derive(Default)]
pub(super) struct State {
    selected: Option<CaseEvidence>,
    case_current: bool,
    moderator: Option<ModeratorEvidence>,
    next: Option<Uint256>,
    browse: Vec<evidence::PublicCase>,
    reading: Option<Reading>,
    resume: Option<KnownCase>,
    discovery_epoch: Rc<Cell<u64>>,
    case_epoch: Rc<Cell<u64>>,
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
    polling: bool,
    poll_turn: usize,
    case_needs_review: bool,
    review: Option<ReviewBinding>,
    last_transaction: Option<TransactionReturn>,
    submission_check: Option<SubmissionCheck>,
    pending_import: Option<PendingImport>,
    reveal_hold: Option<RevealHold>,
    work_ids: Vec<KnownCase>,
    work_next: usize,
    pending: Option<PendingReview>,
    changing: Option<VoteRecord>,
    journey: journey::State,
    work: Vec<(KnownCase, Result<CaseEvidence>)>,
}
struct SubmissionCheck {
    request: crate::moderator::requests::Request,
    note: String,
    attempts: u8,
    running: bool,
}
struct PendingImport {
    file: web_sys::File,
    wallet_epoch: u64,
    case_epoch: u64,
}
struct RevealHold {
    case_id: Uint256,
    round: u8,
    commitment: String,
    deadline: u64,
    reason: &'static str,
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
    pub(super) fn journey_cancelled(&mut self) {
        self.journey.operation = None;
        self.journey.operation_case = None;
    }
    pub(super) fn clear_context(&mut self) {
        self.submission_check = None;
        self.pending_import = None;
        self.reveal_hold = None;
        self.case_epoch.set(self.case_epoch.get().wrapping_add(1));
        self.case_loading = false;
        self.review_loading = false;
        self.selected = None;
        self.case_current = false;
        self.case_needs_review = false;
        self.poll_turn = 0;
        self.work.clear();
        self.work_epoch.set(self.work_epoch.get().wrapping_add(1));
        self.work_loading = false;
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
fn open_known(app: &Rc<RefCell<App>>, address: &str, id: Uint256) -> Result<()> {
    if app.borrow().busy || app.borrow().controls.pending.is_some() {
        return Err("REQUEST_BUSY");
    }
    let profile = known_profile(address)?;
    {
        let mut a = app.borrow_mut();
        if a.profile.as_ref().is_none_or(|p| {
            p.deployment.moderation.address != profile.deployment.moderation.address
        }) {
            // A new case source invalidates pending evidence, never the encrypted
            // vault. Every vote lookup and send remains bound to chain/contract/voter.
            a.wallet.epoch = a.wallet.epoch.wrapping_add(1);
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
    {
        let mut a = app.borrow_mut();
        a.controls.selected = None;
        a.controls.case_current = false;
        a.controls.review = None;
        a.controls.reading = Some(Reading {
            profile: profile.clone(),
            case: case.clone(),
            review: None,
        });
        a.controls.journey.follow_case = Some(id);
    }
    if app.borrow().controls.journey.revision == revision {
        input("case-id").set_value(&id.to_decimal());
        journey::show(app, journey::View::Case, false);
    }
    load_case_material(app, None);
    Ok(notice(
        "Case verified. Review material loads separately; no wallet is needed to read it.",
    ))
}
fn begin_case(app: &Rc<RefCell<App>>, id: Uint256) {
    let token = app.borrow().controls.case_epoch.clone();
    token.set(token.get().wrapping_add(1));
    {
        let mut a = app.borrow_mut();
        a.controls.submission_check = None;
        a.controls.pending_import = None;
        a.controls.reveal_hold = None;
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
    text("metadata", "Loading this case's description…");
    text("guidelines", "Loading verified guidelines…");
    text("metadata-summary", "");
    text("backup-note", "");
    journey::show(app, journey::View::Case, true);
    text("case-note", "Checking this case…");
}
fn launch_public_case(app: Rc<RefCell<App>>, id: Uint256) {
    begin_case(&app, id);
    let token = app.borrow().controls.case_epoch.clone();
    let generation = token.get();
    spawn_local(async move {
        let result = open_public(&app, id).await;
        if token.get() != generation {
            return;
        }
        app.borrow_mut().controls.case_loading = false;
        match result {
            Ok(message) => text("case-note", &message),
            Err("VERIFIED_CASE_NOT_FOUND") => text(
                "case-note",
                &format!(
                    "Case {id} was not found in the selected deployment at this check. Retry or return to change the case number."
                ),
            ),
            Err(_) => text(
                "case-note",
                if app.borrow().controls.reading.is_some() {
                    "The case is verified, but its review material could not be loaded completely. Retry the lookup."
                } else {
                    "Could not verify this case. Retry the lookup; this does not establish that the case is missing."
                },
            ),
        }
        render(&app.borrow());
    });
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
                    if let Some(r) = app.borrow_mut().controls.reading.as_mut() {
                        r.review = Some(review);
                    }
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
        render(&app.borrow());
    });
}
pub(super) fn start_home(app: &Rc<RefCell<App>>) {
    if app.borrow().controls.home_paused {
        return;
    }
    if !app.borrow().controls.discovery_error {
        discover(app, false);
    }
    refresh_work(app, false);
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
            let route = app
                .borrow()
                .controls
                .resume
                .as_ref()
                .map(|r| format!("#case={}/{}", r.profile.deployment.moderation.address, r.id))
                .unwrap_or_else(|| "#home".into());
            if let Ok(history) = web_sys::window().unwrap().history() {
                let _ = history.replace_state_with_url(&JsValue::NULL, "", Some(&route));
            }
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
            journey::hidden("action-review", true);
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
    a.controls.reading = None;
    a.controls
        .case_epoch
        .set(a.controls.case_epoch.get().wrapping_add(1));
    a.controls.journey.reviewed = false;
}
fn flush_home(app: &Rc<RefCell<App>>) {
    let (revision, interaction, dirty) = {
        let a = app.borrow();
        (
            a.controls.journey.revision,
            a.controls.journey.interaction.get(),
            a.controls.home_dirty,
        )
    };
    let card_focused = document().active_element().is_some_and(|e| {
        e.closest("#work-list, #browse-list")
            .ok()
            .flatten()
            .is_some()
    });
    if dirty && !card_focused && poll_owns_ui(app, revision, interaction) {
        let _ = journey::work_rows(&app.borrow());
        journey::browse_rows(&app.borrow().controls.browse);
        app.borrow_mut().controls.home_dirty = false;
        render(&app.borrow());
    }
}
fn discover(app: &Rc<RefCell<App>>, more: bool) {
    if app.borrow().controls.discovery_loading {
        return;
    }
    let profile = match crate::browser::official::current() {
        Ok(p) => p,
        Err(_) => {
            app.borrow_mut().controls.discovery_error = true;
            text("discovery-note", "Could not load cases. Retry discovery.");
            render(&app.borrow());
            return;
        }
    };
    let (epoch, generation, mut cursor, initial) = {
        let mut a = app.borrow_mut();
        if !more
            && (a.controls.browse.len() >= 10
                || (a.controls.discovery_checked && a.controls.next.is_none()))
        {
            return;
        }
        a.controls.discovery_loading = true;
        a.controls.discovery_error = false;
        let token = a.controls.discovery_epoch.clone();
        (
            token.clone(),
            token.get(),
            a.controls.next,
            if more {
                Vec::new()
            } else {
                a.controls.browse.clone()
            },
        )
    };
    let include_closed = input("include-closed-cases").checked();
    let from_start = cursor.is_none();
    if !app.borrow().controls.discovery_checked {
        text("discovery-note", "Finding cases…");
    }
    let app = app.clone();
    spawn_local(async move {
        let mut found = initial;
        let mut scanned = 0u64;
        loop {
            let result =
                evidence::list_cases(&profile, cursor, (10 - found.len()) as u8, include_closed)
                    .await;
            if epoch.get() != generation {
                return;
            }
            match result {
                Ok(page) => {
                    app.borrow_mut().controls.discovery_checked = true;
                    scanned += u64::from(page.scanned);
                    cursor = page.next_cursor;
                    found.extend(page.cases);
                    app.borrow_mut().controls.next = cursor;
                    {
                        let mut a = app.borrow_mut();
                        a.controls.browse = found.clone();
                        a.controls.home_dirty = true;
                    }
                    flush_home(&app);
                    text(
                        "discovery-note",
                        if cursor.is_some() {
                            "Checking recent cases; older cases remain unchecked."
                        } else if found.is_empty() && scanned == 0 && from_start {
                            "No cases to review on this testnet yet"
                        } else if found.is_empty() {
                            "No open cases found in this search."
                        } else {
                            ""
                        },
                    );
                }
                Err(_) => {
                    app.borrow_mut().controls.discovery_error = true;
                    text(
                        "discovery-note",
                        "Case discovery is incomplete. Retry to check the remaining cases.",
                    );
                    break;
                }
            }
            if found.len() >= 10
                || cursor.is_none()
                || app.borrow().controls.journey.view != journey::View::Home
            {
                break;
            }
        }
        {
            let mut a = app.borrow_mut();
            a.controls.browse = found;
            a.controls.discovery_loading = false;
            a.controls.home_dirty = true;
        }
        flush_home(&app);
    });
}
fn refresh_work(app: &Rc<RefCell<App>>, reset: bool) {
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
    let prepare = || -> Result<(Vec<KnownCase>, usize)> {
        let votes = if vault.is_unlocked() {
            vault.list_votes()?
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
                    ids.insert(Uint256::decimal(&v.case_id).map_err(|e| e.0)?);
                }
            }
            ids.extend(workflow::public_case_ids(&profile, &who)?);
            known.extend(ids.into_iter().map(|id| KnownCase {
                profile: profile.clone(),
                id,
            }));
        }
        Ok((known, unknown))
    };
    if reset || app.borrow().controls.work_ids.is_empty() {
        match prepare() {
            Ok((known, unknown)) => {
                let mut a = app.borrow_mut();
                a.controls.work_ids = known;
                a.controls.work_next = 0;
                a.controls.work.clear();
                a.controls.unknown_work = unknown;
                a.controls.work_error = false;
            }
            Err(_) => {
                app.borrow_mut().controls.work_error = true;
                text(
                    "work-note",
                    "Saved votes could not be checked. Retry the work check; keep your recovery files.",
                );
                render(&app.borrow());
                return;
            }
        }
    }
    let total = app.borrow().controls.work_ids.len();
    if total == 0 {
        text(
            "work-note",
            if !vault.is_unlocked() {
                "Private votes are locked. Unlock or restore them to check what is due."
            } else if app.borrow().controls.unknown_work != 0 {
                "Some saved votes use a contract version unavailable here. This check is incomplete."
            } else {
                "No saved votes found. Restore a backup if a vote is missing."
            },
        );
        app.borrow_mut().controls.home_dirty = true;
        flush_home(app);
        return;
    }
    if app.borrow().controls.journey.view != journey::View::Home {
        app.borrow_mut().controls.home_dirty = true;
        return;
    }
    app.borrow_mut().controls.work_loading = true;
    app.borrow_mut().controls.work_error = false;
    text("work-note", "Checking saved votes…");
    let app = app.clone();
    spawn_local(async move {
        loop {
            let next = app.borrow().controls.work_next;
            if next >= total {
                break;
            }
            let known = app.borrow().controls.work_ids[next].clone();
            let result = evidence::read_case(&known.profile, &who, known.id, "latest").await;
            if token.get() != generation
                || app.borrow().wallet.epoch != wallet_epoch
                || vault.generation() != vault_generation
            {
                if token.get() == generation {
                    app.borrow_mut().controls.work_loading = false;
                }
                return;
            }
            {
                let mut a = app.borrow_mut();
                a.controls.work.push((known, result));
                a.controls.work_next = next + 1;
                a.controls.home_dirty = true;
            }
            let failures = app
                .borrow()
                .controls
                .work
                .iter()
                .filter(|(_, e)| e.is_err())
                .count();
            app.borrow_mut().controls.work_error = failures != 0;
            let a = app.borrow();
            text(
                "work-note",
                if failures != 0 {
                    "Some votes could not be checked. Retry the work check."
                } else if !vault.is_unlocked() {
                    "Private votes are locked. Unlock or restore them to check what is due."
                } else if a.controls.unknown_work != 0 {
                    "Some saved votes use a contract version unavailable here. This check is incomplete."
                } else if next + 1 < total {
                    "Checking saved votes…"
                } else if a.controls.work.iter().any(|(_, result)| {
                    result.as_ref().is_ok_and(|e| {
                        matches!(
                            view::work_kind(&e.snapshot, e.eligibility),
                            view::WorkKind::Required | view::WorkKind::Blocked
                        )
                    })
                }) {
                    ""
                } else {
                    "Nothing due among checked votes"
                },
            );
            drop(a);
            flush_home(&app);
            if app.borrow().controls.journey.view != journey::View::Home {
                break;
            }
        }
        app.borrow_mut().controls.work_loading = false;
        flush_home(&app);
    });
}
fn bind_home(app: Rc<RefCell<App>>) {
    for (id, work, more) in [
        ("my-work", true, false),
        ("load-cases", false, false),
        ("next-cases", false, true),
    ] {
        let a = app.clone();
        let handler = Closure::<dyn FnMut()>::new(move || {
            a.borrow_mut().controls.home_paused = false;
            if work {
                refresh_work(&a, true);
            } else {
                if !more && a.borrow().controls.discovery_error {
                    a.borrow_mut().controls.discovery_checked = false;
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
        let mut state = a.borrow_mut();
        state
            .controls
            .discovery_epoch
            .set(state.controls.discovery_epoch.get().wrapping_add(1));
        state
            .controls
            .work_epoch
            .set(state.controls.work_epoch.get().wrapping_add(1));
        state.controls.discovery_loading = false;
        state.controls.work_loading = false;
        state.controls.discovery_error = true;
        state.controls.work_error = true;
        state.controls.home_paused = true;
        drop(state);
        text(
            "discovery-note",
            "Discovery paused. Retry to continue checking cases.",
        );
        text(
            "work-note",
            "Vote checks paused. Retry to check what is due.",
        );
        render(&a.borrow());
    });
    element("cancel-home-read")
        .add_event_listener_with_callback("click", cancel.as_ref().unchecked_ref())
        .unwrap();
    cancel.forget();
}

pub(super) fn mount(app: Rc<RefCell<App>>) {
    let confirm_app = app.clone();
    let confirm = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        if confirm_app.borrow().busy {
            return;
        }
        let pending = confirm_app.borrow_mut().controls.pending.take();
        confirm_app.borrow_mut().controls.journey.operation = None;
        let Some(pending) = pending else {
            return;
        };
        element("action-review")
            .set_attribute("hidden", "")
            .unwrap();
        let valid = {
            let a = confirm_app.borrow();
            a.wallet.epoch == pending.wallet_epoch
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
                "The account, private storage or case changed. Review the current evidence and choose the action again. No wallet request was made by this confirmation.",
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
            element("action-review")
                .set_attribute("hidden", "")
                .unwrap();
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
        filtered.borrow_mut().controls.browse.clear();
        filtered.borrow_mut().controls.next = None;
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
    bind(app.clone(), "refresh-stake", Command::ReadStake);
    bind(app.clone(), "load-review", Command::Review);
    bind(
        app.clone(),
        "refresh-removal-status",
        Command::RemovalStatus,
    );
    bind(app.clone(), "unlock-vault", Command::Unlock);
    let reveal_check = app.clone();
    let check_reveal = Closure::<dyn FnMut()>::new(move || poll_visible(&reveal_check));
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
            if eligible
                && input("backup-file")
                    .files()
                    .is_some_and(|files| files.length() > 0)
            {
                dispatch(checking.clone(), Command::Verify);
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
        Closure::<dyn FnMut()>::new(move || check_submission(&checking_commit, true));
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
    for id in ["work-list", "browse-list"] {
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
        bind(app.clone(), id, Command::Stake(action));
    }
    bind(app.clone(), "receipt", Command::Receipt);
    let case_receipt = app.clone();
    let check = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        if case_receipt.borrow().busy {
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

    bind(app.clone(), "resume-request", Command::ResumeRequest);
    let copy = app.clone();
    let lock = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        copy.borrow_mut().controls.pending_import = None;
        copy.borrow().vault.lock();
        copy.borrow_mut().controls.pending = None;
        if !copy.borrow().busy {
            copy.borrow_mut().controls.journey.operation = None;
        }
        element("action-review")
            .set_attribute("hidden", "")
            .unwrap();
        copy.borrow_mut().controls.work.clear();
        copy.borrow_mut().controls.work_ids.clear();
        copy.borrow_mut().controls.work_next = 0;
        element("work-list").set_text_content(None);
        text(
            "work-note",
            "Private votes are locked. Unlock or restore them to check what is due.",
        );
        text("vault-password", "");
        input("vault-password").set_value("");
        input("backup-password").set_value("");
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
        let handler = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| render(&copy.borrow()));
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
pub(super) fn clear_dom() {
    element("action-review")
        .set_attribute("hidden", "")
        .unwrap();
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
        (
            "next-step",
            "Connect the intended account, then refresh My work or choose a case.",
        ),
        (
            "work-note",
            "Refresh My work after reconnecting. Unlock storage to include private saved votes.",
        ),
    ] {
        text(id, message);
    }
    element("work-list").set_text_content(None);
    element("browse-list").set_text_content(None);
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
        disabled(id, value);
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
pub(super) fn wallet_selection_locked(app: &App) -> bool {
    app.busy || app.controls.pending.is_some()
}
pub(super) fn render(app: &App) {
    render_controls(app);
    presentation_state(app);
    render_submission_status(app);
    render_reveal_status(app);
    if app.controls.selected.as_ref().is_some_and(|e| {
        app.controls.case_current
            && e.snapshot.case.phase == 4
            && Uint256::hex(&e.snapshot.vote.commitment).is_ok_and(|h| h == Uint256::ZERO)
    }) {
        text("next-step", "You have no vote to reveal or settle in this case. Challenging the preliminary decision is optional; review its risk and deadline below.");
    }
    if let Some(e) = app
        .controls
        .selected
        .as_ref()
        .filter(|e| app.controls.case_current && [5, 6].contains(&e.snapshot.case.phase))
    {
        if e.snapshot.vote.settled {
            text("settlement-note", "");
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
        text(
            "next-step",
            if e.snapshot.vote.settled {
                "Your vote is settled. Other votes or freezes can still prevent stake withdrawal."
            } else if Uint256::hex(&e.snapshot.vote.commitment).is_ok_and(|h| h != Uint256::ZERO) {
                "Your vote still needs settlement. Its consequence and action are shown here."
            } else {
                "No vote is recorded for this account in this case. No personal vote settlement is owed here."
            },
        );
    }
}
fn render_controls(app: &App) {
    crate::browser::wallet::render_picker("wallet-picker", wallet_selection_locked(app));
    journey::render(app);
    disabled("resume-case", app.busy);
    let purpose = app.profile.as_ref().map(|p| p.purpose);
    crate::browser::versions::purpose(purpose);
    let existing_only = app
        .profile
        .as_ref()
        .is_some_and(|p| !p.purpose.is_standard());
    journey::hidden("stake-purpose", !existing_only);
    text(
        "stake-purpose",
        if existing_only {
            "Existing work: new staking is disabled. Withdrawals still require settled votes and no freeze."
        } else {
            ""
        },
    );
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
    for id in ["refresh-stake"] {
        disabled(id, !current);
    }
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
    disabled("receipt", app.profile.is_none());
    let pending = match (&app.profile, &app.wallet.account) {
        (Some(p), Some(v)) => crate::moderator::requests::summary(p, v).unwrap_or_else(|_| {
            Some(
                "Saved requests could not be read. Sending is blocked; keep this site's data."
                    .into(),
            )
        }),
        _ => None,
    };
    text("unfinished-request-text", pending.as_deref().unwrap_or(""));
    journey::hidden("unfinished-request", pending.is_none());
    if pending.is_some() {
        let _ = element("moderator-followup").set_attribute("open", "");
    }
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
    disabled("verify-backup", !app.vault.is_unlocked());
    for id in [
        "draft-approve",
        "draft-reject",
        "commit-vote",
        "reveal-vote",
        "approve-stake",
        "stake",
        "withdraw-stake",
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
    if let Some(e) = &app.controls.moderator {
        let m = &e.moderator;
        let display = app.profile.as_ref().and_then(|p| p.display.as_ref());
        text(
            "stake-status",
            &format!(
                "Checked at block {}\nStaked: {} · open votes: {}\nFrozen until: {}\nStake: {}\nBalance: {}\nAllowance to the pinned stake registry: {}",
                e.source.number,
                m.staked,
                m.open_votes,
                if m.frozen_until == 0 {
                    "No frozen time recorded".into()
                } else {
                    moment(m.frozen_until)
                },
                crate::browser::token_amounts::describe(e.funds.stake_amount, display),
                crate::browser::token_amounts::describe(e.funds.balance, display),
                crate::browser::token_amounts::describe(e.funds.allowance, display)
            ),
        );
        let a = staking_actions(
            m,
            e.source.timestamp,
            e.funds.stake_amount,
            e.funds.balance,
            e.funds.allowance,
        );
        let existing_only = app
            .profile
            .as_ref()
            .is_some_and(|p| !p.purpose.is_standard());
        journey::hidden(
            "approve-stake",
            existing_only || m.staked || e.funds.allowance >= e.funds.stake_amount,
        );
        journey::hidden(
            "stake",
            existing_only || m.staked || e.funds.allowance < e.funds.stake_amount,
        );
        journey::hidden(
            "withdraw-stake",
            !app.controls.journey.maintenance || !m.staked,
        );
        disabled(
            "approve-stake",
            existing_only || pending.is_some() || !a.approve_stake,
        );
        disabled("stake", existing_only || pending.is_some() || !a.stake);
        disabled("withdraw-stake", pending.is_some() || !a.withdraw);
    }
    disabled(
        "load-review",
        app.controls.review_loading
            || !app.controls.case_current
            || app.controls.selected.is_none(),
    );
    disabled("guidelines-read", !app.controls.case_current);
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
                || *action == Action::Challenge && !e.challenge_bound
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
        } else if actions.allowed(Action::Reveal) {
            "Reveal your saved vote before the deadline. Safety checks run when you send."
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
    disabled(
        "reveal-vote",
        pending.is_some() || !unlocked || saved.is_err() || !actions.allowed(Action::Reveal),
    );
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
fn presentation_state(app: &App) {
    let _ = element("app").set_attribute("aria-busy", if app.busy { "true" } else { "false" });
    let ids = [
        "reveal-vote",
        "commit-vote",
        "claim",
        "refund",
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
                "Refresh stake and balance to check this action's requirements."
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
    Stake(&'static str),
    Receipt,
    ResumeRequest,
}
fn confirmation(app: &App, command: Command) -> Option<String> {
    if matches!(command, Command::Stake(_)) {
        return Some(format!(
            "{}\n\nContinue to wallet to review and confirm?",
            action_context(app, command)
        ));
    }
    let context = app.controls.selected.as_ref();
    let identity = format!(
        "Account: {}\nChain: {}",
        app.wallet.account.as_deref().unwrap_or("not connected"),
        app.profile
            .as_ref()
            .map(|p| p.deployment.chain_id.to_string())
            .unwrap_or_default()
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
        Command::Commit => format!("Commit the saved choice: {}?\nYou must return to reveal before the deadline, then settle after the case ends. Missing reveal can add frozen time. Keep your verified recovery file and password.", context.and_then(|e|local_record(app,e).ok().map(|v|view::choice(e.snapshot.case.action_type,v.vote))).unwrap_or("No matching choice")),
        Command::Reveal => "Reveal the saved choice and salt publicly? The full finalized-state and inclusion-time guard must pass before disclosure, even after an earlier readiness check.".into(),
        Command::Action(Action::Challenge) => format!("Challenge this outcome? This records a PUBLIC vote for: {}. It creates a vote you must settle and can add frozen time if incoherent with the final result. Your stake is not slashed.",context.map(|e|view::choice(e.snapshot.case.action_type, match e.snapshot.case.preliminary {1=>2,2=>1,_=>0})).unwrap_or("No outcome selected")),
        Command::Action(Action::CacheOutcome) => "Save the original draw hash on chain. This does not draw an outcome or move the fee.".into(),
        Command::Action(Action::ExpireOutcome) => {
            match app.controls.selected.as_ref().map(|e| e.snapshot.case.challenges) {
                Some(0) => "End this expired initial draw as unresolved. The submitter can recover the fee; revealers get no reward or outcome freeze. Non-reveal penalties remain.".into(),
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
        Command::Action(Action::WithdrawRefund) => context.map(|e| format!("Release the verified submission refund to original submitter {}. The caller does not receive it unless that is the same address.", e.snapshot.case.submitter)).unwrap_or_default(),
        Command::Action(_) | Command::Stake(_) => "Prepare this contract transaction for explicit confirmation in wallet? Read its destination and amounts in the wallet.".into(),
        _ => return None,
    };
    let timing = if matches!(command, Command::Action(_)) {
        context
            .and_then(|e| {
                view::draw_phase_note(&e.snapshot).or_else(|| {
                    view::deadline(&e.snapshot)
                        .map(|(label, at)| format!("{label}: {}", moment(at)))
                })
            })
            .unwrap_or_default()
    } else {
        String::new()
    };
    let consent = if matches!(
        command,
        Command::Commit | Command::Reveal | Command::Action(_)
    ) {
        "A network fee applies; the wallet requires your explicit approval."
    } else {
        ""
    };
    Some(format!(
        "{case}\n{message}\n{timing}\n{consent}\n\n{identity}"
    ))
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
        Command::Draft(_) | Command::Change(_) | Command::Commit => "vote-note",
        Command::ReadStake | Command::Stake(_) => "stake-note",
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
        begin_case(&app, id);
    }
    let message = confirmation(&app.borrow(), command);
    if let Some(message) = message {
        let host = element(if app.borrow().controls.journey.maintenance {
            "maintenance-body"
        } else if app.borrow().controls.journey.view == journey::View::Case {
            "case-confirmation-slot"
        } else {
            "work-support"
        });
        let _ = host.append_child(&element("action-review"));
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
        Command::Commit => "Commit saved vote",
        Command::Reveal => "Reveal saved vote",
        Command::Action(Action::Challenge) => "Challenge outcome",
        Command::Action(Action::Claim) => "Settle vote",
        Command::Action(Action::WithdrawRefund) => "Withdraw refund",
        Command::Action(Action::CacheOutcome) => "Save original draw hash",
        Command::Action(Action::ExpireOutcome) => "Complete expired draw",
        Command::Action(_) => "Advance case",
        Command::Stake("approveStake") => "Approve exact stake amount",
        Command::Stake("stake") => "Stake",
        Command::Stake("withdraw") => "Withdraw stake",
        Command::Stake(_) => "Stake action",
        _ => "Read or update local evidence",
    }
}
fn action_context(app: &App, command: Command) -> String {
    if let Command::Stake(action) = command {
        let Some(p) = &app.profile else {
            return "The official configuration is unavailable. Reload the application.".into();
        };
        let d = &p.deployment;
        let amount = app
            .controls
            .moderator
            .as_ref()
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
            "approveStake" => "Sets the registry's exact token allowance; does not stake yet.",
            "stake" => "Deposits tokens in the stake registry.",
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
        Command::Commit | Command::Reveal | Command::Action(_) | Command::Stake(_)
    );
    if is_send {
        let context = action_context(&app.borrow(), command);
        let id = app
            .borrow()
            .controls
            .selected
            .as_ref()
            .map(|e| e.snapshot.case_id);
        app.borrow_mut().controls.journey.operation_case = if matches!(command, Command::Stake(_)) {
            None
        } else {
            id
        };
        app.borrow_mut().controls.journey.operation = Some(context);
    }
    text(
        feedback_id(command),
        if is_send {
            "Checking current evidence, then waiting for your wallet. No automatic retries."
        } else if matches!(command, Command::Verify) {
            "Opening the selected recovery file and checking its vote…"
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
        if matches!(command, Command::Commit | Command::Action(Action::Claim)) {
            let changed = {
                let a = app.borrow();
                commit_context
                    != (
                        a.wallet.epoch,
                        a.controls.case_epoch.get(),
                        a.controls.journey.revision,
                    )
            };
            app.borrow_mut().controls.submission_check = None;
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
                launch_public_case(app, id);
                return;
            }
        }
        let succeeded = result.is_ok();
        let message = match result {
            Ok(message) => message,
            Err(code) => {
                let message = notice(&if matches!(command, Command::Verify) {
                    backup_verification_error(code)
                } else if matches!(command, Command::Import) && code == "VAULT_LOCKED" {
                    "This browser already holds encrypted votes. Unlock those existing votes before merging this backup. Do not clear them; recovery instructions below cover a missing local password.".into()
                } else {
                    view::error(code)
                });
                if matches!(command, Command::Import) && code == "VAULT_LOCKED" {
                    app.borrow_mut().controls.journey.recovery_needs_unlock = true;
                }
                if matches!(command, Command::Reveal) {
                    if matches!(
                        code,
                        "FINALIZED_REVEAL_REQUIRED"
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
                        let hold = app.borrow().controls.selected.as_ref().map(|e| RevealHold {
                            case_id: e.snapshot.case_id,
                            round: e.snapshot.case.challenges,
                            commitment: e.snapshot.vote.commitment.clone(),
                            deadline: e.snapshot.case.phase_deadline,
                            reason: code,
                        });
                        app.borrow_mut().controls.reveal_hold = hold;
                    }
                    text(
                        "reveal-result",
                        if code == "REQUEST_UNRESOLVED" {
                            "Transaction outcome unknown. Check this transaction before another send."
                        } else {
                            "Reveal not completed. Read the result above before another attempt."
                        },
                    );
                }
                message
            }
        };
        text(feedback_id(command), &message);
        if home_open {
            text("browse-open-note", if succeeded { "" } else { &message });
        }
        let feedback_owner = element(feedback_id(command))
            .closest("[data-view]")
            .ok()
            .flatten()
            .and_then(|e| e.get_attribute("data-view"));
        text(
            &format!("notice-{}", owner.name()),
            if feedback_owner.as_deref() == Some(owner.name())
                && element(feedback_id(command))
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
        let unchanged = app.borrow().controls.journey.revision == revision;
        if unchanged {
            if succeeded && matches!(command, Command::Open(_) | Command::Read) {
                if app.borrow().controls.journey.view != journey::View::Case {
                    journey::show(&app, journey::View::Case, false);
                }
            } else if succeeded && matches!(command, Command::Draft(_) | Command::Change(_)) {
                text("backup-note", "");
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
                if matches!(command, Command::Stake(_)) {
                    journey::focus("stake-note");
                } else {
                    journey::show(&app, journey::View::Case, false);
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
        if matches!(command, Command::ResumeRequest) && unchanged {
            journey::focus("receipt-hash");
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
fn download(text: &str) -> Result<()> {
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
    anchor.set_download(&format!(
        "swarm-review-recovery-{}.json",
        js_sys::Date::now() as u64
    ));
    anchor.click();
    // Keep the URL alive until the browser has started the asynchronous save.
    let cleanup = Closure::once_into_js(move || {
        let _ = web_sys::Url::revoke_object_url(&url);
    });
    web_sys::window()
        .unwrap()
        .set_timeout_with_callback_and_timeout_and_arguments_0(cleanup.unchecked_ref(), 1000)
        .map_err(|_| "DOWNLOAD_FAILED")?;
    Ok(())
}
fn choose(app: &Rc<RefCell<App>>, e: CaseEvidence) {
    {
        let mut a = app.borrow_mut();
        let review = a
            .controls
            .reading
            .as_ref()
            .filter(|r| {
                r.case.id == e.snapshot.case_id
                    && r.case.case.meta_hash == e.snapshot.case.meta_hash
                    && r.profile.deployment.moderation.address
                        == a.profile.as_ref().unwrap().deployment.moderation.address
            })
            .and_then(|r| r.review.clone());
        a.controls.reading = Some(Reading {
            profile: a.profile.clone().unwrap(),
            case: evidence::PublicCase {
                id: e.snapshot.case_id,
                case: e.snapshot.case.clone(),
                topics: e.topics.clone(),
                source: e.snapshot.source.clone(),
                target_moderation: e.target_moderation.clone(),
            },
            review,
        });
    }
    let keep = app.borrow().controls.review.as_ref().is_some_and(|r| {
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
        a.controls.moderator = Some(ModeratorEvidence {
            source: e.snapshot.source.clone(),
            moderator: e.snapshot.moderator.clone(),
            funds: e.funds.clone(),
        });
        a.controls.journey.observed_at = journey::now();
        a.controls.journey.returned = false;
        a.controls.journey.follow_case = Some(e.snapshot.case_id);
        a.controls.selected = Some(e);
        a.controls.case_current = true;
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
        e = removal_case(&s, e.snapshot.case_id).await?;
        if token.get() != generation {
            return Err("CANCELLED");
        }
        choose(app, e.clone());
    }
    app.borrow_mut().controls.review = None;
    input("guidelines-read").set_checked(false);
    input("content-read").set_checked(false);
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
    let live = current.clone();
    let status = current.clone();
    let r = evidence::load_review(
        &s.profile,
        &e.snapshot.case.meta_hash,
        &e.topics,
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
    if let Some(reading) = app.borrow_mut().controls.reading.as_mut() {
        reading.review = Some(r.clone());
    }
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
    let e = s.read(id, "latest").await?;
    s.current()?;
    choose(app, e);
    render(&app.borrow());
    Ok(())
}
fn broadcast_result(app: &Rc<RefCell<App>>, s: &Session, result: Broadcast, stake: bool) -> String {
    // A broadcast is not a receipt. Remove action availability from the old
    // snapshot, forcing an explicit fresh read before another transaction.
    let follow = app.borrow().controls.journey.operation_case;
    let original = app
        .borrow()
        .controls
        .journey
        .operation
        .clone()
        .unwrap_or_default();
    if stake {
        app.borrow_mut().controls.clear_context();
    } else {
        let mut a = app.borrow_mut();
        a.controls.case_current = false;
        a.controls.moderator = None;
        a.controls.changing = None;
    }
    app.borrow_mut().controls.journey.follow_case = follow;
    clear_dom();

    text(
        "transaction-note",
        if result.warning.is_some() {
            "The wallet returned a hash. Keep it and check its receipt before another send."
        } else {
            "Transaction broadcast. Check its receipt before another send."
        },
    );
    input("receipt-hash").set_value(&result.hash);
    text(
        "transaction",
        &format!(
            "Broadcast hash: {}\n{}\n{}\nUse Refresh transaction receipt before any retry.",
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
        "Transaction hash saved. Check its receipt, then refresh Stake before any retry."
    } else {
        "Transaction hash saved. Refresh its receipt and case before any retry."
    })
}
fn receipt_message(
    result: workflow::ReceiptResult,
    stake: bool,
    has_context: bool,
) -> &'static str {
    if let Some(message) = result.journal_message {
        return message;
    }
    match result.status {
        workflow::ReceiptStatus::Unavailable => {
            "Receipt not yet available. Refresh before any retry."
        }
        workflow::ReceiptStatus::Confirmed if stake => {
            "Transaction confirmed. Return to Stake and refresh its balance and allowance."
        }
        workflow::ReceiptStatus::Confirmed if !has_context => {
            "Transaction confirmed. Refresh current evidence before another action."
        }
        workflow::ReceiptStatus::Confirmed => {
            "Transaction confirmed. Refresh the case to read updated state."
        }
        workflow::ReceiptStatus::Reverted => {
            "Transaction reverted. Refresh evidence before trying again."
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
                "Private storage unlocked: {n} saved votes. Connect the intended account, then Refresh my work to find this deployment's cases."
            )));
        }
        Command::Export => {
            let raw = vault.export_backup().await?;
            download(&raw)?;
            return Ok(notice(
                "Recovery export prepared. Select the saved file and verify it before committing.",
            ));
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
            let n = if matches!(command, Command::Import) {
                vault.import_backup(&raw, p).await?
            } else {
                vault.verify_backup(&raw, p, expected.as_ref()).await?
            };
            if let Some(vote) = expected {
                return Ok(format!("Selected file verified for your exact saved decision in Case {}. Keep this file and its password until settlement. Submission still requires your wallet confirmation.", vote.case_id));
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
            let (profile, voter) = {
                let a = app.borrow();
                (
                    a.profile.clone().ok_or("PROFILE_REQUIRED")?,
                    a.wallet.account.clone().ok_or("WALLET_NOT_CONNECTED")?,
                )
            };
            let row = crate::moderator::requests::load(&profile, &voter)?
                .into_iter()
                .find(|r| !r.settled)
                .ok_or("REQUEST_NOT_FOUND")?;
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
            let hash = input("receipt-hash").value();
            let profile = {
                let state = app.borrow();
                match state.controls.last_transaction.as_ref() {
                    Some(tx) if tx.hash.eq_ignore_ascii_case(&hash) => tx.profile.clone(),
                    _ => state.profile.clone().ok_or("PROFILE_REQUIRED")?,
                }
            };
            let status = workflow::receipt(&profile, &hash).await?;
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
            let (context, stake) = app
                .borrow()
                .controls
                .last_transaction
                .as_ref()
                .filter(|tx| tx.hash.eq_ignore_ascii_case(&hash))
                .map(|tx| (tx.context.clone(), tx.stake))
                .unwrap_or_default();
            let status = receipt_message(status, stake, !context.is_empty());
            text("transaction", &format!("{hash}\n{context}\n{status}"));
            return Ok(notice(status));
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
    if let Command::Stake(action) = command {
        s.profile.purpose.check_staking(action).map_err(|e| e.0)?;
    }
    if matches!(
        command,
        Command::Commit | Command::Reveal | Command::Action(_) | Command::Stake(_)
    ) {
        s.request_boundary =
            Some(crate::moderator::requests::boundary(&s.profile, &s.voter).await?);
        s.current()?;
    }
    let message = match command {
        Command::ReadStake => {
            let evidence = evidence::read_moderator(&s.profile, &s.voter).await?;
            s.current()?;
            app.borrow_mut().controls.moderator = Some(evidence);
            notice("Stake and balance refreshed at a verified source block.")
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
            let e = removal_case(&s, id).await?;
            let checked = e.removal_status.as_ref().is_some_and(|r| r.is_ok());
            choose(app, e);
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
            notice(
                "Vote saved in encrypted local storage. Export and verify the recovery file before commit.",
            )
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
            notice("Choice changed. Save and verify new recovery before committing.")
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
            let result = s.commit(&v, || {
                let request = case_submission_request(&app.borrow()).ok().flatten();
                if let Some(request) = request {
                    app.borrow_mut().controls.submission_check = Some(SubmissionCheck {
                        request, note: "Waiting for your wallet to approve the vote submission. Do not send a second request.".into(), attempts: 0, running: false,
                    });
                    render_submission_status(&app.borrow());
                }
            }).await?;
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
                .action(e.snapshot.case_id, action, c.challenges, c.preliminary, || {
                    let request = case_submission_request(&app.borrow()).ok().flatten();
                    if let Some(request) = request {
                        app.borrow_mut().controls.submission_check = Some(SubmissionCheck {
                            request, note: "Waiting for your wallet to approve settlement. Do not send a second request.".into(), attempts: 0, running: false,
                        });
                        render_submission_status(&app.borrow());
                    }
                })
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
        Command::Stake(action) => {
            let result = s.stake_action(action).await?;
            broadcast_result(app, &s, result, true)
        }
        _ => return Err("INVALID_ACTION"),
    };
    Ok(message)
}

// Refuse simultaneous sends across tabs instead of queuing a stale action.
async fn coordinated(a: &Rc<RefCell<App>>, command: Command) -> Result<String> {
    if !matches!(
        command,
        Command::Draft(_)
            | Command::Change(_)
            | Command::Commit
            | Command::Reveal
            | Command::Action(_)
            | Command::Stake(_)
            | Command::Receipt
    ) {
        return execute(a, command).await;
    }
    let epoch = a.borrow().wallet.epoch;
    let state = a.clone();
    crate::browser::coordination::run_if_available(
        "swarm-moderator-requests-v1",
        crate::browser::coordination::Errors {
            unavailable: "REQUEST_COORDINATION_UNAVAILABLE",
            busy: "REQUEST_BUSY_IN_ANOTHER_TAB",
            failed: "REQUEST_COORDINATION_FAILED",
        },
        move || {
            let state = state.clone();
            async move {
                if state.borrow().wallet.epoch != epoch {
                    Err("CONTEXT_CHANGED")
                } else {
                    execute(&state, command).await
                }
            }
        },
    )
    .await?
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
    flush_home(app);
    check_submission(app, false);
    let (revision, interaction, turn, home) = {
        let mut a = app.borrow_mut();
        if document().hidden()
            || a.busy
            || a.controls.polling
            || a.controls.pending.is_some()
            || a.controls.changing.is_some()
        {
            return;
        }
        let turn = a.controls.poll_turn;
        a.controls.poll_turn = turn.wrapping_add(1);
        (
            a.controls.journey.revision,
            a.controls.journey.interaction.get(),
            turn,
            a.controls.journey.view == journey::View::Home,
        )
    };
    if home {
        start_home(app);
        let refresh_empty = {
            let a = app.borrow();
            turn % 4 == 0
                && !a.controls.home_paused
                && !a.controls.discovery_error
                && !a.controls.discovery_loading
                && a.controls.discovery_checked
                && a.controls.browse.is_empty()
        };
        if refresh_empty && poll_owns_ui(app, revision, interaction) {
            discover(app, true);
        }
        if turn % 4 == 0
            && !app.borrow().controls.home_paused
            && !app.borrow().controls.work_loading
            && poll_owns_ui(app, revision, interaction)
        {
            refresh_work(app, true);
        }
    }
    let Ok(session) = session(app) else {
        return;
    };
    let (receipt, previous, stake) = {
        let a = app.borrow();
        let receipt = a
            .controls
            .last_transaction
            .as_ref()
            .filter(|tx| {
                tx.voter.eq_ignore_ascii_case(&session.voter)
                    && tx.profile.deployment.moderation.address
                        == session.profile.deployment.moderation.address
            })
            .filter(|tx| {
                crate::moderator::requests::load(&tx.profile, &tx.voter).is_ok_and(|rows| {
                    rows.iter().any(|r| {
                        !matches!(r.action.as_str(), "commit" | "claim(uint256,address)")
                            && !r.settled
                            && r.hash.as_deref() == Some(tx.hash.as_str())
                    })
                })
            })
            .map(|tx| (tx.profile.clone(), tx.hash.clone()));
        let previous =
            if a.controls.journey.view == journey::View::Case && !a.controls.case_needs_review {
                a.controls.selected.clone()
            } else {
                None
            };
        let stake = a.controls.journey.support == Some(journey::Support::Stake)
            && (receipt.is_some() || turn % 4 == 0);
        (receipt, previous, stake)
    };
    if receipt.is_none() && previous.is_none() && !stake {
        return;
    }
    app.borrow_mut().controls.polling = true;
    let app = app.clone();
    spawn_local(async move {
        if let Some((profile, hash)) = receipt {
            let current = session.active.clone();
            let _ = crate::browser::coordination::run_if_available(
                "swarm-moderator-requests-v1",
                crate::browser::coordination::Errors {
                    unavailable: "REQUEST_COORDINATION_UNAVAILABLE",
                    busy: "REQUEST_BUSY_IN_ANOTHER_TAB",
                    failed: "REQUEST_COORDINATION_FAILED",
                },
                move || {
                    let p = profile.clone();
                    let h = hash.clone();
                    let live = current.clone();
                    async move {
                        if !live() {
                            return Err("CONTEXT_CHANGED");
                        }
                        workflow::receipt(&p, &h).await
                    }
                },
            )
            .await;
        }
        if stake && poll_owns_ui(&app, revision, interaction) && session.current().is_ok() {
            if let Ok(e) = evidence::read_moderator(&session.profile, &session.voter).await {
                if poll_owns_ui(&app, revision, interaction) && session.current().is_ok() {
                    app.borrow_mut().controls.moderator = Some(e);
                }
            }
        }
        if let Some(old) = previous {
            if poll_owns_ui(&app, revision, interaction) && session.current().is_ok() {
                let changed = evidence::case_changed(&session.profile, &session.voter, &old).await;
                if changed != Ok(false)
                    && poll_owns_ui(&app, revision, interaction)
                    && session.current().is_ok()
                {
                    let updated = removal_case(&session, old.snapshot.case_id).await;
                    if poll_owns_ui(&app, revision, interaction) && session.current().is_ok() {
                        let mut a = app.borrow_mut();
                        match updated {
                            Ok(e)
                                if e.snapshot.case_id == old.snapshot.case_id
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
                                a.controls.selected = Some(e);
                                a.controls.case_current = true;
                                a.controls.case_needs_review = false;
                                a.controls.journey.observed_at = journey::now();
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
        let due = app
            .borrow()
            .controls
            .selected
            .as_ref()
            .filter(|e| view::can_return_to_reveal(&e.snapshot) && e.snapshot.case.phase == 3)
            .cloned();
        if let Some(due) = due {
            if poll_owns_ui(&app, revision, interaction) && session.current().is_ok() {
                let checked = session.reveal_status(due.snapshot.case_id).await;
                if poll_owns_ui(&app, revision, interaction) && session.current().is_ok() {
                    let mut a = app.borrow_mut();
                    match checked {
                        Ok((latest, reason))
                            if latest.snapshot.case_id == due.snapshot.case_id
                                && latest.snapshot.case.content_hash
                                    == due.snapshot.case.content_hash
                                && latest.snapshot.case.meta_hash
                                    == due.snapshot.case.meta_hash
                                && latest.snapshot.vote.commitment
                                    == due.snapshot.vote.commitment =>
                        {
                            a.controls.reveal_hold = reason.map(|reason| RevealHold {
                                case_id: latest.snapshot.case_id,
                                round: latest.snapshot.case.challenges,
                                commitment: latest.snapshot.vote.commitment.clone(),
                                deadline: latest.snapshot.case.phase_deadline,
                                reason,
                            });
                            a.controls.selected = Some(latest);
                            a.controls.case_current = true;
                            a.controls.journey.observed_at = journey::now();
                        }
                        result => {
                            a.controls.reveal_hold = Some(RevealHold {
                                case_id: due.snapshot.case_id,
                                round: due.snapshot.case.challenges,
                                commitment: due.snapshot.vote.commitment.clone(),
                                deadline: due.snapshot.case.phase_deadline,
                                reason: result.err().unwrap_or("CONTEXT_CHANGED"),
                            });
                        }
                    }
                }
            }
        }
        app.borrow_mut().controls.polling = false;
        if session.current().is_ok() && poll_owns_ui(&app, revision, interaction) {
            render(&app.borrow());
        }
    });
}
