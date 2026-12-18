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
        "Connect wallet on the selected chain. This asks for your account; it does not approve spending or submit a publication."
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
        "Upload or identify the intended content, inspect it through a checked copy or separate viewer, then acknowledge this exact reference before metadata upload or payment."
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
pub(super) fn amount(a: &Rc<RefCell<App>>) -> Result<Uint256> {
    let s = a.borrow();
    let p = s.profile.as_ref().ok_or("PROFILE_REQUIRED")?;
    token_amounts::parse(&value("fee"), p.display.as_ref())
}
fn enabled(id: &str, yes: bool) {
    if yes {
        el(id).remove_attribute("disabled").unwrap();
    } else {
        el(id).set_attribute("disabled", "").unwrap();
    }
}
fn matches(r: &Value, d: &Draft) -> bool {
    r["action"] == "submit"
        && r["intent"]["contentHash"] == d.content_hash
        && r["intent"]["metaHash"] == d.meta_hash
        && r["intent"]["topics"] == json!(d.topic_keys)
}
enum PaymentCheck<'a> {
    None,
    Choose,
    Request(&'a Value),
}
impl PaymentCheck<'_> {
    fn available(&self) -> bool {
        !matches!(self, Self::None)
    }
    fn manual(&self) -> bool {
        match self {
            Self::None => false,
            Self::Choose => true,
            Self::Request(r) => history::recovery_hash(r).is_none(),
        }
    }
}
// One selection rule drives visibility, enabled state and the click handler.
fn payment_check<'a>(
    records: &'a [Value],
    action: &str,
    draft: Option<&Draft>,
) -> PaymentCheck<'a> {
    if action == "submit" && draft.is_none() {
        return if records
            .iter()
            .any(|r| r["action"] == action && history::blocks_payment(r))
        {
            PaymentCheck::Choose
        } else {
            PaymentCheck::None
        };
    }
    records
        .iter()
        .rev()
        .find(|r| {
            r["action"] == action
                && history::blocks_payment(r)
                && (action != "submit" || draft.is_some_and(|d| matches(r, d)))
        })
        .map(PaymentCheck::Request)
        .unwrap_or(PaymentCheck::None)
}
pub(super) fn pending_receipt(a: &Rc<RefCell<App>>) -> Option<(String, String)> {
    let (p, who, _) = context(a).ok()?;
    let records = journal(a).load_current(&p, &who).ok()?;
    let draft = a.borrow().draft.clone();
    if a.borrow().journey.view == journey::View::Removal {
        let target = a.borrow().removal.clone()?;
        let record = records.iter().rev().find(|r| {
            history::blocks_payment(r)
                && history::recovery_hash(r).is_some()
                && (r["action"] == "approve"
                    || (r["action"] == "remove"
                        && r["intent"]["targetModeration"]
                            .as_str()
                            .is_some_and(|v| v.eq_ignore_ascii_case(&target.contract))
                        && r["intent"]["targetCaseId"] == target.id.to_decimal()))
        })?;
        return Some((
            history::recovery_hash(record)?.to_owned(),
            recovery::identity(record),
        ));
    }
    for (kind, _action) in [
        ("approve", Action::CheckApprovalReceipt),
        ("submit", Action::CheckSubmissionReceipt),
    ] {
        if let PaymentCheck::Request(r) = payment_check(&records, kind, draft.as_ref()) {
            if history::recovery_hash(r).is_some() {
                return Some((history::recovery_hash(r)?.to_owned(), recovery::identity(r)));
            }
        }
    }
    None
}
pub(super) async fn refresh_funds(a: &Rc<RefCell<App>>) -> Result<()> {
    refresh_funds_for(a, true).await
}
pub(super) async fn refresh_funds_for(a: &Rc<RefCell<App>>, display: bool) -> Result<()> {
    if display {
        a.borrow_mut().funding = None;
        text(
            "funds-feedback",
            "Checking fee, balance and allowance… No payment is being made.",
        );
    }
    let (p, who, epoch) = context(a)?;
    wallet::check(p.deployment.chain_id, &who).await?;
    let c = io::begin(&p).await?;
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
        self::minimum(a)?;
    }
    if display {
        text("funds-feedback", Action::ReadFunds.success_message());
    }
    Ok(())
}
pub(super) async fn check_latest(a: &Rc<RefCell<App>>, kind: &str) -> Result<String> {
    let (p, who, _) = context(a)?;
    let records = journal(a).load_current(&p, &who)?;
    let draft = a.borrow().draft.clone();
    let selection = payment_check(&records, kind, draft.as_ref());
    let record = match selection {
        PaymentCheck::None => return Err("SAVED_REQUEST_NOT_FOUND"),
        PaymentCheck::Choose => None,
        PaymentCheck::Request(r) => Some(r),
    };
    a.borrow_mut().recovery_target = record.map(recovery::identity);
    let hash = record.and_then(history::recovery_hash);
    input("txhash").set_value(hash.unwrap_or(""));
    let Some(h) = hash else {
        if record.is_none() {
            a.borrow_mut().history_page = 0;
            text("selected-request", "No saved request selected.");
            text(
                "selected-request-short",
                "Choose a pending submission below.",
            );
        }
        journey::open_records(a);
        journey::open_receipts();
        let message = if record.is_some() {
            "Selected the exact saved request. No transaction hash is available; inspect wallet activity and the recovery options below. Nothing was resent."
        } else {
            "Choose the pending submission you want to check. No reviewed draft is loaded, so no receipt was selected automatically. Nothing was resent."
        };
        text("recovery-feedback", message);
        return Ok(message.into());
    };
    input("txhash").set_value(h);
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
pub(super) fn minimum(a: &Rc<RefCell<App>>) -> Result<()> {
    let s = a.borrow();
    let p = s.profile.as_ref().ok_or("PROFILE_REQUIRED")?;
    let f = s.funding.as_ref().ok_or("FUNDING_READ_REQUIRED")?;
    input("fee").set_value(&token_amounts::decimal(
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
    if code == "WALLET_SELECTION_REQUIRED" {
        return "Choose the wallet you want to connect.".into();
    }
    let help=match code {
        "REMOVAL_CASE_REQUIRED"=>"Enter the positive case ID of the approved listing, then read its target approval.",
        "REMOVAL_FAMILY_REQUIRED"=>"Choose a persistent deployment profile that includes the approval's source contract.",
        "REMOVAL_APPROVED_LIST_REQUIRED"=>"The target must be a finalized, approved listing case.",
        "REMOVAL_ALREADY_OPEN"=>"A removal review is already open for this approval. Follow that case instead of paying for another request.",
        "REMOVAL_ALREADY_COMPLETED"=>"An approved removal already completed for this approval. A newer listing has its own source case.",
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
        "METADATA_UPLOAD_REQUIRED"=>"The publication details have not been verified. Review the publication and retry the payment action; it verifies those details before opening the wallet.",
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
        "AUTHOR_FIELDS_INVALID"=>"Correct the highlighted fields, then preview again. Your entered values have been kept.",
        "CONTENT_INSPECTION_REQUIRED"=>"Inspect the current content and acknowledge it before metadata upload or payment. The content section provides checked downloads and a separate viewer.",
        "PUBLIC_PROFILE_URL_REQUIRED"=>"Use a public HTTPS profile URL, or loopback HTTP for your local service. Do not put private credentials or query access tokens in a shared setup link.",
        "PUBLIC_PROFILE_CONTAINS_ACCESS_SETTINGS"=>"The fetched profile contains private access settings. Obtain a public setup profile; local authorization and private RPC query settings must be loaded from your own file.",
        "REQUEST_HASH_REQUIRED"=>"The saved request has no returned hash. Use transaction recovery and wallet activity to find its original, replacement or cancellation hash. Do not resend it.",
        "FUNDING_READ_REQUIRED"=>"Refresh the current fee, balance and allowance before choosing the minimum.",
        "INVALID_REFERENCE"=>"Enter the content's nonzero 64-digit hexadecimal Swarm reference, with an optional 0x prefix. A filename or gateway URL is not a reference.",
        "UPLOAD_CONFIG_REQUIRED"=>"This source has no upload connection. Check publishing storage in Account or apply your own Bee settings before continuing.",
        "BROWSER_STORAGE_ACTION_REQUIRED"=>"Open Storage for publishing in Account for the exact funding, unlock or recovery action. Your draft is kept. No automatic payment or retry was made.",
        "RPC_ERROR"|"RPC_READ_FAILED"|"INVALID_RPC_RESPONSE"|"RESOURCE_READ_FAILED"|"RESOURCE_UNAVAILABLE"|"HTTP_ERROR"|"RPC_HTTP_ERROR"|"TIMEOUT"=>"The selected service did not return usable evidence. No payment was prepared by this check. Refresh the relevant task when the service is available; keep any earlier uncertain wallet request.",
        _=>return fallback.into(),
    };
    format!("{help}\nDetails: {code}")
}
pub(super) fn render(a: &Rc<RefCell<App>>) {
    a.borrow_mut().journey.pending_render = false;
    let purpose = {
        let s = a.borrow();
        s.profile.as_ref().map(|p| p.purpose)
    };
    crate::browser::versions::purpose(purpose);
    crate::browser::versions::locked(a.borrow().busy);
    wallet::render_picker("wallet-picker", a.borrow().busy);
    let (p, connected, draft, guidelines, uploaded, funding, busy) = {
        let s = a.borrow();
        (
            s.profile.clone(),
            s.account.is_some(),
            s.draft.clone(),
            s.guidelines,
            s.uploaded,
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
    let approval = payment_check(records, "approve", None);
    let submission = payment_check(records, "submit", draft.as_ref());
    let selected = amount(a).ok();
    let refresh_host = el(if funding.is_some() {
        "fee-evidence"
    } else {
        "fee-tools"
    });
    let refresh_button = el("paymentfunds");
    if refresh_button
        .parent_element()
        .is_none_or(|p| p != refresh_host)
        && doc()
            .active_element()
            .is_none_or(|e| e.id() != "paymentfunds")
    {
        let _ = refresh_host.append_child(&refresh_button);
    }
    journey::hidden(
        "useminimum",
        funding.as_ref().is_none_or(|f| selected == Some(f.minimum))
            && doc()
                .active_element()
                .is_none_or(|e| e.id() != "useminimum"),
    );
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
    let confirmed = latest.filter(|r| r["state"] == "confirmed");
    journey::hidden("view-submitted-publication", confirmed.is_none());
    journey::hidden("confirmed-publication", confirmed.is_none());
    if let Some(r) = confirmed {
        let _ = el("view-submitted-publication")
            .set_attribute("data-publication", &recovery::identity(r));
        let title = draft
            .as_ref()
            .and_then(|d| serde_json::from_slice::<Value>(&d.bytes).ok())
            .and_then(|m| m["title"].as_str().map(str::to_owned))
            .unwrap_or_default();
        let id = r["caseEvidence"]["caseId"].as_str();
        text(
            "confirmed-publication",
            &id.map(|id| format!("Submitted for moderation · Case {id} · {title}"))
                .unwrap_or_else(|| {
                    "Submission recorded; its case identity still needs verification.".into()
                }),
        );
        text(
            "view-submitted-publication",
            &id.map(|id| format!("View case {id}"))
                .unwrap_or_else(|| "Verify submitted case".into()),
        );
    } else {
        let _ = el("view-submitted-publication").remove_attribute("data-publication");
    }
    let plan = plan(&ready);
    text(
        "approve",
        &selected
            .map(|n| {
                format!(
                    "{} {}",
                    if uploaded {
                        "Approve"
                    } else {
                        "Publish details & approve"
                    },
                    token_amounts::describe(n, p.as_ref().and_then(|p| p.display.as_ref()))
                )
            })
            .unwrap_or_else(|| "Approve fee".into()),
    );
    text("submit", "Submit for moderation");
    let next = if ready.approval_open || ready.submission_open {
        plan.next
    } else if ready.submitted && !ready.resubmit && confirmed.is_none() {
        "An earlier matching submission exists. The latest attempt has no confirmed case yet; inspect saved submission history before any paid repeat."
    } else if ready.submitted && !ready.resubmit {
        "Submitted for moderation. View the case for its current decision and listing status."
    } else if busy {
        "An action is running. Its controls are locked. Read its status beside the active task; review any open request in wallet."
    } else {
        plan.next
    };
    text("publisher-next", next);
    text("payment-next", next);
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
        ("connect", ready.profile),
        ("readfunds", ready.profile && connected),
        ("paymentfunds", ready.profile && connected),
        ("useminimum", funding.is_some()),
        ("fee", ready.profile),
        ("loadguidelines", ready.profile && ready.draft),
        ("ack", ready.draft && guidelines),
        ("approve", plan.approve),
        ("submit", plan.submit),
        (
            "resubmit",
            ready.submitted && !ready.approval_open && !ready.submission_open,
        ),
        ("approvalreceipt", connected && approval.available()),
        ("submissionreceipt", connected && submission.available()),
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
        if ready.submitted && !ready.resubmit {
            "This submission is confirmed. It needs no further fee approval."
        } else if ready.approval_open {
            "An approval request is unresolved. Check its receipt here, or use recovery for a missing, speed-up or cancellation hash. No automatic resend."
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
        } else if ready.submitted && !ready.resubmit {
            "Matching submission confirmed. Continue in My submissions; approval alone never creates a case."
        } else {
            "Submit pays the selected token fee and requests moderation. After broadcast, check the submission receipt here to obtain the verified case ID."
        },
    );
    content::render(a);
    validation::fee(a);
    archive::render(a);
    a.borrow_mut().journey.readiness = journey::ReviewState {
        approve: plan.approve,
        has_allowance: ready.allowance,
        submit: plan.submit,
        approval_open: ready.approval_open,
        submission_open: ready.submission_open,
        approval_manual: approval.manual(),
        submission_manual: submission.manual(),
        submitted: ready.submitted,
        journal: ready.journal,
    };
    if ready.profile && ready.connected && !ready.journal {
        let _ = el("history-maintenance").set_attribute("open", "");
    }
    removal::render(a);
    journey::render(a);
}
