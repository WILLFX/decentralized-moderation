//! Advisory task state. Every send still performs the original fresh checks.
use super::*;
use crate::browser::token_amounts;

#[derive(Clone)]
pub(super) struct FundingRead {
    pub minimum: Uint256,
    pub balance: Uint256,
    pub allowance: Uint256,
    pub source: Value,
    pub active_version: Option<String>,
}
#[derive(Default)]
struct Ready {
    profile: bool,
    version_closed: bool,
    existing_work: bool,
    content: bool,
    connected: bool,
    draft: bool,
    guidelines: bool,
    ack: bool,
    upload_config: bool,
    funds: bool,
    fee: bool,
    balance: bool,
    allowance: bool,
    journal: bool,
    approval_open: bool,
    submission_open: bool,
    submitted: bool,
    resubmit: bool,
}
struct Plan {
    next: &'static str,
    approve: bool,
    submit: bool,
}
fn plan(r: &Ready) -> Plan {
    let next = if !r.profile {
        "The official configuration is unavailable. Reload the application; keep your draft file."
    } else if !r.connected {
        "Connect on Chiado to check the fee. Connecting does not authorize spending."
    } else if r.approval_open {
        "Waiting for fee approval confirmation. Known transactions are checked automatically; use Check payment for a missing or replacement hash."
    } else if r.submission_open {
        "Waiting for submission confirmation. Known transactions are checked automatically. Do not submit again while the result is uncertain."
    } else if r.existing_work {
        "Use My submissions or Saved requests to continue existing work. New publication payments are disabled in this profile."
    } else if r.submitted && !r.resubmit {
        "The matching submission is confirmed. Open it in My submissions to check moderation and current listing status. To submit the same publication again, explicitly choose deliberate resubmission below; this pays another fee."
    } else if r.version_closed {
        "This version is closed to new publications. Choose the active version in Account; existing publications and refunds remain available."
    } else if !r.content {
        "Inspect the content in Review, then confirm that the description matches."
    } else if !r.draft {
        "Complete the publication fields, then preview the exact metadata."
    } else if !r.guidelines {
        "Load the pinned guidelines, read them and compare them with the exact metadata."
    } else if !r.ack {
        "Review the exact metadata and verified guidelines, then tick the review acknowledgement."
    } else if !r.upload_config {
        "This source has no upload connection. Check publishing storage in Account or apply your own Bee settings before uploading."
    } else if !r.funds {
        "Refresh the fee, token balance and allowance before choosing the payment step."
    } else if !r.fee {
        "Choose the current minimum fee or enter a valid fee at least as large as that minimum."
    } else if !r.balance {
        "The token balance is below the selected fee. Fund this account with the selected token, then refresh balances."
    } else if !r.journal {
        "Resolve the saved-history or capacity problem before another wallet request. Open transaction recovery to see capacity, export records or archive verified resolved records. Keep uncertain requests."
    } else if !r.allowance {
        "Approve the exact selected fee. Approval grants spending permission; it does not pay the fee or submit your publication."
    } else {
        "Allowance covers the selected fee. Submit explicitly to pay that fee and enter moderation. The wallet estimates network gas separately."
    };
    let common = !r.existing_work
        && !r.version_closed
        && r.profile
        && r.connected
        && r.content
        && r.draft
        && r.guidelines
        && r.ack
        && r.upload_config
        && r.funds
        && r.fee
        && r.balance
        && r.journal
        && !r.approval_open
        && !r.submission_open
        && (!r.submitted || r.resubmit);
    Plan {
        next,
        approve: common && !r.allowance,
        submit: common && r.allowance,
    }
}
pub(super) fn amount(a: &Rc<RefCell<App>>, id: &str) -> Result<Uint256> {
    let s = a.borrow();
    let p = s.profile.as_ref().ok_or("PROFILE_REQUIRED")?;
    token_amounts::parse(&value(id), p.display.as_ref())
}
pub(super) fn enabled(id: &str, yes: bool) {
    if yes {
        el(id).remove_attribute("disabled").unwrap();
    } else {
        el(id).set_attribute("disabled", "").unwrap();
    }
}
pub(super) fn matches(r: &Value, d: &Draft) -> bool {
    r["action"] == "submit"
        && r["intent"]["contentHash"] == d.content_hash
        && r["intent"]["metaHash"] == d.meta_hash
        && r["intent"]["topics"] == json!(d.topic_keys)
}
pub(super) enum PaymentCheck<'a> {
    None,
    Choose,
    Request(&'a Value),
}
impl PaymentCheck<'_> {
    pub(super) fn available(&self) -> bool {
        !matches!(self, Self::None)
    }
    pub(super) fn manual(&self) -> bool {
        match self {
            Self::None => false,
            Self::Choose => true,
            Self::Request(r) => history::recovery_hash(r).is_none(),
        }
    }
}
// One selection rule drives visibility, enabled state and the click handler.
fn payment_check<'a>(records: &'a [Value], action: &str, s: &App) -> PaymentCheck<'a> {
    // A pasted reference can identify saved work even if the removal is now open.
    // Only a separate, authenticated review can authorize a new payment.
    let target = s
        .profile
        .as_ref()
        .filter(|_| action == "remove")
        .and_then(|p| removal::reference(p).ok())
        .map(|(address, id, _)| json!({"targetModeration":address,"targetCaseId":id.to_decimal()}));
    let mut pending = records.iter().rev().filter(|r| {
        history::blocks_payment(r)
            && match action {
                "remove" => history::removal_payment(r, target.as_ref()),
                "submit" => r["action"] == action && s.draft.as_ref().is_none_or(|d| matches(r, d)),
                _ => r["action"] == action,
            }
    });
    let Some(row) = pending.next() else {
        return PaymentCheck::None;
    };
    if (action == "remove" && (target.is_none() || pending.next().is_some()))
        || (action == "submit" && s.draft.is_none())
    {
        PaymentCheck::Choose
    } else {
        PaymentCheck::Request(row)
    }
}
pub(super) fn opening_request(a: &Rc<RefCell<App>>) -> Option<(u64, receipt::Request)> {
    let (p, who, epoch) = context(a).ok()?;
    let key = a.borrow().publication_target.as_ref()?.key.clone();
    let records = journal(a).load_current(&p, &who).ok()?;
    let record = records.iter().find(|r| recovery::identity(r) == key)?;
    Some((epoch, receipt::Request::pending(record)?))
}
pub(super) fn review_request(a: &Rc<RefCell<App>>) -> Result<Option<receipt::Request>> {
    let (p, who, _) = context(a)?;
    let records = journal(a).load_current(&p, &who)?;
    let state = a.borrow();
    Ok(match payment_check(&records, "submit", &state) {
        PaymentCheck::Request(row) => receipt::Request::pending(row),
        _ => None,
    })
}
pub(super) fn pending_receipt(a: &Rc<RefCell<App>>) -> Option<(String, String)> {
    let (p, who, _) = context(a).ok()?;
    let records = journal(a).load_current(&p, &who).ok()?;
    let s = a.borrow();
    let kind = if s.journey.view == journey::View::Removal {
        "remove"
    } else {
        "approve"
    };
    if let PaymentCheck::Request(r) = payment_check(&records, kind, &s) {
        return Some((history::recovery_hash(r)?.to_owned(), recovery::identity(r)));
    }
    None
}
pub(super) async fn refresh_funds(a: &Rc<RefCell<App>>) -> Result<()> {
    refresh_funds_for(a, true).await
}
pub(super) async fn refresh_funds_for(a: &Rc<RefCell<App>>, display: bool) -> Result<()> {
    refresh_funds_at(a, display, None).await
}
// Only the same review action can reuse its just-verified deployment pin.
// Payment preparation always takes a fresh pin and rechecks the wallet.
pub(super) async fn refresh_funds_at(
    a: &Rc<RefCell<App>>,
    display: bool,
    verified: Option<io::Context>,
) -> Result<()> {
    if display {
        a.borrow_mut().funding = None;
        text(
            "funds-feedback",
            "Checking fee, balance and allowance… No payment is being made.",
        );
    }
    let (p, who, epoch) = context(a)?;
    wallet::check(p.deployment.chain_id, &who).await?;
    let c = match verified {
        Some(c) => c,
        None => io::begin(&p).await?,
    };
    let active_version = crate::browser::versioning::active_address(&p, &c.pin).await?;
    let (minimum, balance, allowance) = io::funds(&p, &c, &who).await?;
    io::finish(&p, &c).await?;
    wallet::check(p.deployment.chain_id, &who).await?;
    active(a, epoch)?;
    if let Some(address) = &active_version {
        crate::browser::versions::active(address);
    }
    a.borrow_mut().funding = Some(FundingRead {
        active_version,
        minimum,
        balance,
        allowance,
        source: c.source,
    });
    if value("fee").trim().is_empty() && doc().active_element().is_none_or(|e| e.id() != "fee") {
        self::minimum(a, "fee")?;
    }
    if display {
        text("funds-feedback", Action::ReadFunds.success_message());
    }
    Ok(())
}
pub(super) async fn check_payment(a: &Rc<RefCell<App>>, kind: &str) -> Result<String> {
    let (p, who, _) = context(a)?;
    let records = journal(a).load_current(&p, &who)?;
    let selection = payment_check(&records, kind, &a.borrow());
    let record = match selection {
        PaymentCheck::None => return Err("SAVED_REQUEST_NOT_FOUND"),
        PaymentCheck::Choose => None,
        PaymentCheck::Request(r) => Some(r),
    };
    a.borrow_mut().recovery_target = record.map(recovery::identity);
    let hash = record.and_then(history::recovery_hash);
    input("txhash").set_value(hash.unwrap_or(""));
    if hash.is_none() {
        if record.is_none() {
            a.borrow_mut().history_page = 0;
            text("selected-request", "No saved request selected.");
            text("selected-request-short", "Choose a pending request below.");
        }
        journey::open_records(a);
        journey::open_receipts();
        let message = if record.is_some() {
            "Selected the exact saved request. No transaction hash is available; inspect wallet activity and the recovery options below. Nothing was resent."
        } else {
            "Choose the exact pending request in Saved requests. Nothing was resent."
        };
        text("recovery-feedback", message);
        return Ok(message.into());
    }
    let outcome = recovery::check(a).await?;
    after_receipt(a).await;
    Ok(outcome.message)
}
pub(super) async fn after_receipt(a: &Rc<RefCell<App>>) {
    let Ok((p, who, _)) = context(a) else { return };
    let Ok(records) = journal(a).load_current(&p, &who) else {
        return;
    };
    if records.iter().any(|r| {
        r["action"] == "approve"
            && r["state"] == "confirmed"
            && history::recovery_hash(r) == Some(value("txhash").as_str())
    }) {
        if let Err(code) = refresh_funds(a).await {
            text("funds-feedback",&format!("The approval receipt was checked, but the current allowance could not be refreshed. Refresh fee and balances before submitting. Details: {code}"));
        }
    }
}
pub(super) fn minimum(a: &Rc<RefCell<App>>, id: &str) -> Result<()> {
    let s = a.borrow();
    let p = s.profile.as_ref().ok_or("PROFILE_REQUIRED")?;
    let f = s.funding.as_ref().ok_or("FUNDING_READ_REQUIRED")?;
    input(id).set_value(&token_amounts::decimal(
        f.minimum,
        p.display.as_ref().map(|d| d.decimals).unwrap_or(0),
    ));
    Ok(())
}
pub(super) fn network(chain: u64) -> String {
    match chain {
        10200 => format!("Chiado (chain {chain})"),
        1 => format!("Ethereum (chain {chain})"),
        100 => format!("Gnosis (chain {chain})"),
        11155111 => format!("Sepolia (chain {chain})"),
        _ => format!("Chain {chain}"),
    }
}
pub(super) fn explain(a: &Rc<RefCell<App>>, code: &str, fallback: &str) -> String {
    if code == "ISOLATED_READ_ONLY" {
        return "Publisher uses the viewer’s direct Swarm connection. Custom Bee configuration is unavailable here.".into();
    }
    if code == "WALLET_SELECTION_REQUIRED" {
        return "Choose the wallet you want to connect.".into();
    }
    let help=match code {
        "REMOVAL_CASE_REQUIRED"=>"Paste the Search approval reference or enter chain:contract:case ID. Check the network, original contract and supporting topic.",
        "REMOVAL_SCOPE_CHANGED"=>"The affected topics changed. Review the updated list and fee and acknowledge them again before paying.",
        "REMOVAL_FAMILY_REQUIRED"=>"Choose a persistent deployment profile that includes the approval's source contract.",
        "REMOVAL_APPROVED_LIST_REQUIRED"=>"The target must be a finalized, approved listing case.",
        "REMOVAL_ALREADY_OPEN"=>"A removal review is already open. Follow that case. For an older payment, select the contract used to send it in Account, then open Saved requests.",
        "REMOVAL_ALREADY_COMPLETED"=>"This approval has already been removed. A newer listing has its own approval. To check a past payment, select its sending contract in Account and open Saved requests.",
        "REMOVAL_REVIEW_REQUIRED"|"REMOVAL_TARGET_CHANGED"=>"Read the target approval again and acknowledge the exact removal request before payment.",
        "OTHER_VERSION_REQUEST_UNRESOLVED"=>"An earlier request in another case contract is unresolved. Select its original contract in Account and check the saved receipt before trying again.",
        "EXISTING_WORK_ONLY"=>"This profile is for existing work. Use My submissions or Saved requests; new publication payments are disabled.",
        "VERSION_CLOSED_TO_SUBMISSIONS"=>"This contract is closed to new publications. Choose the active case contract in Account, or reload the application. Existing receipts and refunds are still available.",
        "UNKNOWN_CASE_VERSION"|"DEPLOYMENT_VERSION_MISMATCH"|"SELECTED_VERSION_MISMATCH"|"CASE_VERSION_MISMATCH"=>"The profile and verified case version do not match. Refresh the intended deployment profile; keep existing recovery files and saved requests.",
        "INVALID_FEE_AMOUNT"=>"Enter the publication fee as a plain nonnegative decimal within the profile's precision. Do not use commas or exponents. The exact base-unit amount appears below the field.",
        "FEE_OVERFLOW"=>"The selected fee exceeds the contract's amount limit. Choose a smaller fee; the application never rounds or truncates it.",
        "FEE_TOO_LOW"=>"The chosen fee is below the current minimum. Refresh fee and balances, then choose the minimum or enter a higher fee.",
        "INSUFFICIENT_BALANCE"=>"This account does not have enough of the selected token for the fee. Fund it and refresh balances. Native gas is separate.",
        "INSUFFICIENT_ALLOWANCE"=>"Current permission is below the selected fee. Refresh balances, then approve the exact selected fee and check its receipt before submitting.",
        "APPROVAL_NOT_NEEDED"=>"Allowance already covers this fee. No new approval was requested. Submit explicitly after checking the other prerequisites.",
        "METADATA_UPLOAD_REQUIRED"=>"Publish or check this description before authorizing a payment.",
        "GUIDELINES_ACK_REQUIRED"=>"Load and review the verified guidelines with the exact metadata, then tick the review acknowledgement.",
        "DRAFT_REQUIRED"=>"Complete the publication fields and choose Review publication first.",
        "PROFILE_REQUIRED"=>"The official configuration is unavailable. Reload the application; your authoring text has been kept.",
        "CONNECT_WALLET"|"WALLET_ACCOUNT_CHANGED"=>"Connect or refresh the intended account. Previous review and funding evidence must be checked again after a wallet change.",
        "WALLET_EVENT_CLEANUP_FAILED"=>"The previous wallet connection could not be cleaned up. Reload before connecting again; keep your saved requests and recovery files.",
        "WALLET_EVENTS_UNAVAILABLE"|"WALLET_EVENT_REGISTRATION_FAILED"=>"The wallet connection could not be monitored safely. Reconnect or use another compatible browser wallet.",
        "WALLET_UNAVAILABLE"|"WALLET_PROVIDER_UNSUPPORTED"=>"Open this page in a browser with a compatible Ethereum wallet enabled, then connect your intended account.",
        "WALLET_CHAIN_CHANGED"=>return format!("The selected wallet last reported {}. Payment requires {}. Changing the network triggers a fresh account check; no transaction is sent.",a.borrow().wallet_chain.map(network).unwrap_or_else(||"a different chain".into()),a.borrow().profile.as_ref().map(|p|network(p.deployment.chain_id)).unwrap_or_else(||"the profile's chain".into())),
        "WALLET_DISCONNECTED"|"NO_WALLET_ACCOUNT"=>"The selected wallet has no connected account for this page. Connect your payment wallet to authorize account access; no payment will be sent.",
        "WALLET_CONTEXT_UNSTABLE"=>"The wallet kept changing during verification. Once its account and network are settled, connect again. Your photo and draft are kept.",
        "WALLET_REQUEST_FAILED"=>"Could not verify your wallet. Check MetaMask, then reconnect on Chiado. Check any pending payment before retrying.",
        "AUTHOR_FIELDS_INVALID"=>"Correct the highlighted fields, then preview again. Your entered values have been kept.",
        "CONTENT_INSPECTION_REQUIRED"=>"Inspect the current content and acknowledge it before metadata upload or payment. The content section provides checked downloads and a separate viewer.",
        "PUBLIC_PROFILE_URL_REQUIRED"=>"Use a public HTTPS profile URL, or loopback HTTP for your local service. Do not put private credentials or query access tokens in a shared setup link.",
        "PUBLIC_PROFILE_CONTAINS_ACCESS_SETTINGS"=>"The fetched profile contains private access settings. Obtain a public setup profile; local authorization and private RPC query settings must be loaded from your own file.",
        "REQUEST_HASH_REQUIRED"=>"The saved request has no returned hash. Use transaction recovery and wallet activity to find its original, replacement or cancellation hash. Do not resend it.",
        "FUNDING_READ_REQUIRED"=>"Refresh the current fee, balance and allowance before choosing the minimum.",
        "INVALID_REFERENCE"=>"Enter the content's nonzero 64-digit hexadecimal Swarm reference, with an optional 0x prefix. A filename or gateway URL is not a reference.",
        "UPLOAD_CONFIG_REQUIRED"=>"This source has no upload connection. Check publishing storage in Account or apply your own Bee settings before continuing.",
        "CHECK_PREVIOUS_UPLOAD"=>"An earlier upload is recorded. Check it before another send.",
        "STORAGE_LOCKED"=>"Unlock storage here. No new upload started.",
        "STORAGE_PAYMENT_REQUIRED"=>"Check the pending storage payment. No new upload started.",
        "STORAGE_BATCH_REQUIRED"=>"Review your prepaid storage. No new upload started.",
        "BROWSER_UPLOAD_NOT_SENT"=>"No new upload started. Recheck storage access before retrying.",
        "BROWSER_UPLOAD_UNCERTAIN"=>"The send was interrupted. The description may be public. Check it before retrying.",
        "READBACK_UNAVAILABLE"=>"Cannot retrieve the description right now. It may already be public. Retry the check.",
        "UPLOAD_CONTENT_MISMATCH"=>"The retrieved bytes differ from this draft. Payment is blocked. Recheck the source.",
        "CONTEXT_CHANGED"=>"The account, network or draft changed. Recheck before continuing.",
        "CHAIN_EVIDENCE_CHANGED"=>"The chain snapshot changed during the read. Refresh evidence before continuing.",
        "BROWSER_STORAGE_ACTION_REQUIRED"=>"Open Storage for publishing in Account for the exact funding, unlock or recovery action. Your draft is kept. No automatic payment or retry was made.",
        "RPC_ERROR"|"RPC_READ_FAILED"|"INVALID_RPC_RESPONSE"|"RESOURCE_READ_FAILED"|"RESOURCE_UNAVAILABLE"|"HTTP_ERROR"|"RPC_HTTP_ERROR"|"TIMEOUT"=>"The selected service did not return usable evidence. No payment was prepared by this check. Refresh the relevant task when the service is available; keep any earlier uncertain wallet request.",
        _=>return fallback.into(),
    };
    help.to_owned()
}
pub(super) fn completed(a: &Rc<RefCell<App>>) -> bool {
    let state = a.borrow().journey.readiness;
    (state.complete || state.recorded) && !input("resubmit").checked()
}

fn description_controls(
    a: &Rc<RefCell<App>>,
    draft: Option<&Draft>,
    ready: &Ready,
    confirmed: bool,
    busy: bool,
) -> bool {
    let s = a.borrow();
    let verified = s.description == Description::Verified;
    let retry = s.description == Description::Retry;
    let resumed = draft.is_some_and(authoring::previous_upload);
    let available = ready.draft
        && !ready.existing_work
        && !ready.version_closed
        && !ready.submission_open
        && !ready.approval_open
        && (!ready.submitted || ready.resubmit)
        && (!confirmed || ready.resubmit);
    let browser = s
        .upload
        .as_ref()
        .is_some_and(|config| config["browser"] == true);
    let inspect = browser
        && available
        && !verified
        && s.journey.view == journey::View::Review
        && (!resumed || retry);
    let (action, reason, target) =
        storage::description_state(if inspect { draft } else { None }, retry);
    let prior = resumed
        || matches!(action.as_str(), "verify" | "previous")
        || matches!(s.description, Description::Check | Description::Mismatch);
    let read_only = prior && !retry;
    let storage_ready =
        ready.upload_config && (!browser || matches!(action.as_str(), "upload" | "verify"));
    let publish = available && !verified && !read_only;
    let can_prepare = plan(ready);
    let permitted = !busy && !storage::working() && (can_prepare.approve || can_prepare.submit);
    let _ = el("description-setup")
        .set_attribute("data-primary", if permitted { "true" } else { "false" });
    let _ = el("check-description")
        .set_attribute("data-primary", if read_only { "true" } else { "false" });
    journey::hidden("description-step", !available);
    journey::hidden("review-storage", !browser || !publish);
    journey::hidden(
        "description-setup",
        !publish || storage_ready || !browser || action == "wait",
    );
    text(
        "description-setup",
        match action.as_str() {
            "setup" => storage::setup_label(&target),
            "unlock" => "Unlock storage",
            "payment" => "Check storage payment",
            "retry-check" => "Retry storage check",
            _ => "Set up storage",
        },
    );
    enabled("description-setup", !busy && action != "wait");
    journey::hidden(
        "check-description",
        !available || verified || !prior && !retry,
    );
    enabled("check-description", !busy && ready.upload_config);
    for (id, show) in [
        ("publish-description", publish && !retry),
        ("republish-description", publish && retry),
    ] {
        journey::hidden(id, !show || !storage_ready);
        enabled(id, show && permitted && storage_ready);
    }
    text(
        "description-status",
        if verified {
            "Description verified · payment checks the bytes again."
        } else if s.description == Description::Mismatch {
            "Description mismatch · payment blocked."
        } else if read_only {
            "Check the saved description before payment. This does not upload anything."
        } else if !storage_ready && browser {
            &reason
        } else if retry {
            "Readback was unavailable. Check again or explicitly resend these exact public bytes."
        } else {
            "Publish the reviewed metadata before paying the moderation fee."
        },
    );
    journey::hidden("metadata-upload-effect", !publish);
    if let Some(d) = draft {
        text("description-json", &String::from_utf8_lossy(&d.bytes));
        text(
            "description-reference",
            &format!("{} bytes · {}", d.bytes.len(), d.meta_hash),
        );
    }
    verified
}
pub(super) fn render(a: &Rc<RefCell<App>>) {
    a.borrow_mut().journey.pending_render = false;
    let purpose = {
        let s = a.borrow();
        s.profile.as_ref().map(|p| p.purpose)
    };
    crate::browser::versions::purpose(purpose);
    crate::browser::versions::locked(a.borrow().busy);
    if doc()
        .active_element()
        .is_none_or(|e| e.id() != "wallet-picker")
    {
        wallet::render_picker("wallet-picker", a.borrow().busy);
    }
    let (p, connected, draft, guidelines, funding, busy) = {
        let s = a.borrow();
        (
            s.profile.clone(),
            s.account.is_some(),
            s.draft.clone(),
            s.guidelines,
            s.funding.clone(),
            s.busy,
        )
    };
    let result = context(a).and_then(|(p, who, _)| journal(a).load_current(&p, &who));
    let records = result.as_deref().unwrap_or(&[]);
    if records
        .iter()
        .any(|r| !history::resolved(r) && history::recovery_hash(r).is_none())
        || journal(a).has_faults()
    {
        journey::open_receipts();
    }
    let approval = payment_check(records, "approve", &a.borrow());
    let submission = payment_check(records, "submit", &a.borrow());
    if result.is_ok() && !journal(a).has_faults() {
        a.borrow_mut().receipt_checks.reconcile(records);
    }
    let receipt_status = match &submission {
        PaymentCheck::Request(row) => a.borrow().receipt_checks.status(row),
        _ => None,
    };
    let checking = receipt_status == Some(receipt::Status::Checking);
    let selected = amount(a, "fee").ok();
    journey::hidden("useminimum", funding.is_none());
    let ready = Ready {
        profile: p.is_some(),
        existing_work: p.as_ref().is_some_and(|p| !p.purpose.is_standard()),
        version_closed: funding
            .as_ref()
            .and_then(|f| f.active_version.as_ref())
            .zip(p.as_ref())
            .is_some_and(|(active, p)| {
                !active.eq_ignore_ascii_case(&p.deployment.moderation.address)
            }),
        content: content::ready(a),
        connected,
        draft: draft.is_some(),
        guidelines,
        ack: input("ack").checked(),
        upload_config: a.borrow().upload.is_some(),
        funds: funding.is_some(),
        fee: funding
            .as_ref()
            .zip(selected)
            .is_some_and(|(f, n)| n >= f.minimum),
        balance: funding
            .as_ref()
            .zip(selected)
            .is_some_and(|(f, n)| f.balance >= n),
        allowance: funding
            .as_ref()
            .zip(selected)
            .is_some_and(|(f, n)| f.allowance >= n),
        journal: result.is_ok()
            && context(a).is_ok_and(|(p, who, _)| !journal(a).has_fault(&p, &who))
            && archive::room(a),
        approval_open: approval.available(),
        submission_open: submission.available(),
        submitted: records
            .iter()
            .any(|r| r["state"] == "confirmed" && draft.as_ref().is_some_and(|d| matches(r, d))),
        resubmit: input("resubmit").checked(),
    };
    let latest = draft
        .as_ref()
        .and_then(|d| records.iter().rev().find(|r| matches(r, d)));
    let result_state = latest.map(receipt::Submission::from_record);
    let last_attempt = result_state.and_then(receipt::Submission::explanation);
    let confirmed = draft
        .as_ref()
        .and_then(|d| receipt::confirmation(records.iter().filter(|r| matches(r, d))));
    let historical = confirmed.and_then(|row| a.borrow().receipt_checks.historical(row));
    let complete = confirmed.and_then(receipt::case_id).is_some() && historical.is_none();
    let recorded = confirmed.is_some() && !complete;
    let button = el("view-submitted-publication");
    if let Some(row) = confirmed {
        let state = receipt::Submission::from_record(row);
        publications::bind_target(&button, row);
        let title = publications::title(draft.as_ref(), row);
        text(
            "confirmed-publication",
            &state.heading(false, title.as_deref()),
        );
        text(
            "confirmation-label",
            if historical.is_some() {
                "Previously verified"
            } else if complete {
                "Submission verified"
            } else {
                "Verification required"
            },
        );
        text(
            "confirmation-detail",
            if let Some(problem) = historical {
                problem.message()
            } else if complete {
                "The receipt identifies this case. Open it to check moderation and current listings."
            } else {
                "Check the receipt before relying on a case number. No new payment is needed."
            },
        );
        text(
            "view-submitted-publication",
            &if historical.is_some() {
                "Recheck receipt and view case".to_owned()
            } else {
                state.action().unwrap_or_default()
            },
        );
        text(
            "confirmation-hash",
            &format!(
                "{}: {}",
                if historical.is_some() {
                    "Saved case transaction"
                } else if complete {
                    "Verified case transaction"
                } else {
                    "Transaction to check"
                },
                receipt::submission_hash(row).unwrap_or("No saved transaction hash")
            ),
        );
        let _ = el("completion")
            .set_attribute("data-verified", if complete { "true" } else { "false" });
    } else {
        let _ = button.remove_attribute("data-publication");
        let _ = button.remove_attribute("data-verified-case");
    }
    let verified = description_controls(a, draft.as_ref(), &ready, complete || recorded, busy);
    let connect_next = ready.draft
        && ready.profile
        && !connected
        && ready.guidelines
        && ready.ack
        && ready.content
        && !ready.approval_open
        && !ready.submission_open
        && !complete
        && !recorded
        && !ready.existing_work
        && !ready.version_closed;
    let _ =
        el("connect").set_attribute("data-primary", if connect_next { "true" } else { "false" });
    let mut plan = plan(&ready);
    if !verified {
        if plan.approve || plan.submit {
            plan.next = "Verify the public description before payment.";
        }
        plan.approve = false;
        plan.submit = false;
    }
    let amount_label =
        selected.map(|n| token_amounts::describe(n, p.as_ref().and_then(|p| p.display.as_ref())));
    text(
        "approve",
        &amount_label
            .as_ref()
            .map(|n| format!("Approve {n}"))
            .unwrap_or_else(|| "Approve fee".into()),
    );
    text(
        "submit",
        &amount_label
            .map(|n| format!("Pay {n} & submit"))
            .unwrap_or_else(|| "Submit for moderation".into()),
    );
    let next = if a.borrow().assets.replacing() && !ready.approval_open && !ready.submission_open {
        "Choose the intended asset in Editor before continuing."
    } else if ready.approval_open || ready.submission_open {
        plan.next
    } else if ready.submitted && !ready.resubmit && confirmed.is_none() {
        "An earlier submission exists. Check its case in My submissions before considering another payment."
    } else if recorded && !ready.resubmit {
        "Check the saved submission before relying on the case. Do not pay again."
    } else if complete && !ready.resubmit {
        "Submitted for moderation. View the case for its current decision and listing status."
    } else if busy {
        "Waiting for the current request…"
    } else {
        plan.next
    };
    text(
        "payment-next",
        if !busy
            && ready.draft
            && confirmed.is_none()
            && ready.profile
            && !ready.connected
            && !ready.approval_open
            && !ready.submission_open
            && (!ready.guidelines || !ready.ack)
        {
            "Review the guidelines and publication first. Connecting your wallet does not authorize spending."
        } else {
            next
        },
    );
    validation::topics();
    if let Some(p) = &p {
        text(
            "fee-label",
            &p.display
                .as_ref()
                .map(|d| format!("Publication fee ({})", d.symbol))
                .unwrap_or_else(|| "Publication fee (integer base units)".into()),
        );
        text("token-context",&p.display.as_ref().map(|d|format!("Readable amounts use this profile's {} label and {} decimal places. The pinned token address above identifies the token; labels are not token identity. Exact base units are shown with each amount.",d.symbol,d.decimals)).unwrap_or_else(||"This profile has no token display settings. Amounts stay in exact integer base units; no decimal places or symbol are assumed.".into()));
        text("fee-exact",&match selected {Some(n)=>format!("Selected fee: {}. Ordinary refreshes keep your chosen fee.",token_amounts::describe(n,p.display.as_ref())),None=>"Enter a plain nonnegative decimal amount within this token's precision, or choose the current minimum. Exponents and commas are not accepted.".into()});
        if let Some(f) = &funding {
            let height =
                crate::browser::transport::quantity(f.source["number"].as_str().unwrap_or(""))
                    .unwrap_or(0);
            text("funds",&format!("Minimum publication fee: {}\nYour token balance: {}\nCurrent allowance to moderation: {}\nRead at block {height}. These values are a snapshot; every wallet request checks them again.",token_amounts::describe(f.minimum,p.display.as_ref()),token_amounts::describe(f.balance,p.display.as_ref()),token_amounts::describe(f.allowance,p.display.as_ref())));
        } else {
            text("funds","No current fee, balance or allowance read for this context. Refresh before preparing a payment.");
        }
    } else {
        text("fee-label", "Publication fee");
        text("fee-exact", "");
        text("token-context","No publisher profile is active. Load the intended profile before choosing a token fee.");
        text(
            "funds",
            "No current fee, balance or allowance read for this context.",
        );
    }
    for (id, yes) in [
        ("connect", ready.profile && !storage::working()),
        ("readfunds", ready.profile && connected),
        ("paymentfunds", ready.profile && connected),
        ("useminimum", funding.is_some()),
        ("fee", ready.profile),
        ("loadguidelines", ready.profile && ready.draft),
        ("ack", ready.draft && guidelines),
        ("approve", plan.approve && !storage::working()),
        ("submit", plan.submit && !storage::working()),
        (
            "resubmit",
            ready.submitted && !ready.approval_open && !ready.submission_open,
        ),
        (
            "approvalreceipt",
            connected && approval.available() && !a.borrow().receipt_checks.checking(),
        ),
        (
            "submissionreceipt",
            connected && submission.available() && !checking,
        ),
        ("receipt", connected),
        ("history", connected),
        ("exporthistory", connected),
        ("savehistory", connected),
        ("importhistory", connected),
        ("readcase", connected),
        ("loadowned", connected),
        (
            "refund",
            connected && a.borrow().refund_ready && archive::room(a),
        ),
    ] {
        enabled(id, !busy && yes);
    }
    text(
        "approval-note",
        if ready.approval_open {
            "An approval request is unresolved. Check its receipt here, or use recovery for a missing, speed-up or cancellation hash. No automatic resend."
        } else if recorded && !ready.resubmit {
            "A submission is recorded. Verify its receipt before relying on the case."
        } else if complete && !ready.resubmit {
            "This submission is confirmed. It needs no further fee approval."
        } else if ready.allowance {
            "Allowance covers the selected fee at the last read. No new approval is needed. Submitting still requires your explicit action and a fresh check."
        } else {
            "Approval grants permission to the moderation contract for exactly the selected fee. It does not transfer the fee or submit a publication."
        },
    );
    text(
        "submission-note",
        if ready.submission_open {
            "A submission is unresolved. Check its receipt before sending again."
        } else if recorded && !ready.resubmit {
            "A submission is recorded. Recheck its receipt without paying again."
        } else if complete && !ready.resubmit {
            "Matching submission confirmed. Continue in My submissions; approval alone never creates a case."
        } else {
            "Submit pays the selected token fee and requests moderation. After broadcast, check the submission receipt here to obtain the verified case ID."
        },
    );
    content::render(a);
    validation::fee(a);
    archive::render(a);
    a.borrow_mut().journey.readiness = journey::ReviewState {
        complete,
        recorded,
        last_attempt,
        verified,
        approve: plan.approve,
        has_allowance: ready.allowance,
        submit: plan.submit,
        approval_open: ready.approval_open,
        submission_open: ready.submission_open,
        approval_manual: approval.manual(),
        submission_manual: submission.manual()
            || receipt_status.is_some_and(|s| s != receipt::Status::Checking),
        receipt_status,
        submitted: ready.submitted,
        journal: ready.journal,
    };
    if ready.profile && ready.connected && !ready.journal {
        let _ = el("history-maintenance").set_attribute("open", "");
    }
    if a.borrow().journey.view == journey::View::Removal {
        let check = payment_check(records, "remove", &a.borrow());
        removal::render(a, check, result.as_deref().ok());
    }
    journey::render(a);
    validation::refresh(a);
}
