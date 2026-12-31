//! Publisher UI: exact metadata bytes, pinned reads and explicit wallet actions.
mod archive;
mod assets;
mod authoring;
mod content;
mod history;
mod io;
#[cfg(feature = "isolated-publisher")]
mod isolated;
mod journey;
mod ledger;
mod presentation;
mod progress;
mod publications;
mod receipt;
mod recovery;
mod removal;
mod setup;
mod storage;
mod transfers;
mod validation;
use crate::browser::{
    transport::{as_str, rpc},
    wallet, BrowserResult as Result,
};
use serde_json::{json, Value};
use std::{cell::RefCell, rc::Rc};
use swarm_core::{
    moderator::Uint256,
    publisher::{create_draft, encode_approve, encode_submit, fee, AuthorFields, Draft},
    ModeratorProfile,
};
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_futures::{spawn_local, JsFuture};
use web_sys::{Element, HtmlInputElement};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    ReadRemoval,
    RemovalMinimum,
    ApproveRemoval,
    SubmitRemoval,
    CheckRemovalReceipt,
    PrepareArchive,
    VerifyArchive,
    CommitArchive,
    HistoryPrevious,
    HistoryNext,
    PublicationPrevious,
    PublicationNext,
    SelectVersion,
    SelectContent,
    UseReference,
    UseSavedFile,
    ApplyBee,
    UploadContent,
    CheckContent,
    DownloadContent,
    Connect,
    ReadFunds,
    UseMinimum,
    UseMimeType,
    CheckApprovalReceipt,
    CheckSubmissionReceipt,
    PreviewDraft,
    LoadGuidelines,
    PublishDescription,
    RepublishDescription,
    CheckDescription,
    Approve,
    Submit,
    ReadCase,
    ReadOwned,
    Refund,
    CheckReceipt,
    AcknowledgeImportedDecline,
    ReadHistory,
    ExportDraft,
    ImportDraft,
    ExportHistory,
    SaveHistory,
    ImportHistory,
    OpenPublication,
}

impl Action {
    fn is_archive(self) -> bool {
        matches!(
            self,
            Self::PrepareArchive | Self::VerifyArchive | Self::CommitArchive
        )
    }
    fn is_content(self) -> bool {
        matches!(
            self,
            Self::SelectContent
                | Self::UseReference
                | Self::UseSavedFile
                | Self::ApplyBee
                | Self::UploadContent
                | Self::CheckContent
                | Self::DownloadContent
        )
    }
    fn is_authoring_file(self) -> bool {
        matches!(self, Self::ExportDraft | Self::ImportDraft)
    }
    fn writes_history(self) -> bool {
        matches!(
            self,
            Self::ApproveRemoval
                | Self::SubmitRemoval
                | Self::CheckRemovalReceipt
                | Self::PublishDescription
                | Self::RepublishDescription
                | Self::Approve
                | Self::Submit
                | Self::Refund
                | Self::CheckReceipt
                | Self::AcknowledgeImportedDecline
                | Self::CheckApprovalReceipt
                | Self::CheckSubmissionReceipt
                | Self::OpenPublication
                | Self::ImportHistory
                | Self::SaveHistory
                | Self::CommitArchive
        )
    }
    fn working_message(self) -> &'static str {
        match self {
            Self::PublishDescription | Self::RepublishDescription=>"Checking the fee and storage before publishing the reviewed description…",
            Self::CheckDescription=>"Looking for this exact description on Swarm…",
            Self::PreviewDraft => "Preparing your review… Your content reference is kept.",
            Self::ReadFunds => "Checking fee, balance and allowance… No payment is being made.",
            Self::Approve => "Checking reviewed publication details and the exact spending permission before opening your wallet…",
            Self::Submit => "Checking the publication and fee before asking your wallet to submit…",
            Self::OpenPublication=>"Verifying the receipt, then checking the case and its listings…",
            Self::Refund | Self::CheckReceipt | Self::ReadHistory => "Checking the saved request and wallet status…",
            Self::Connect=>"Confirm the account and Chiado network in your wallet. No payment requested.",
            _ => "Working… Wait for this check to finish.",
        }
    }
    fn success_message(self) -> &'static str {
        match self {
            Self::ReadFunds => "Current minimum fee, token balance and allowance refreshed below. Your chosen fee was kept.",
            Self::UseMinimum => "The chosen fee now equals the current minimum. Review its readable amount and exact base units below.",
            Self::Connect=>"Payment account verified on Chiado.",
            _ => "",
        }
    }
}

struct Outcome {
    message: String,
    notice: Option<String>,
}

struct ActionFailure {
    code: &'static str,
    message: Option<String>,
}

impl From<&'static str> for ActionFailure {
    fn from(code: &'static str) -> Self {
        Self {
            code,
            message: None,
        }
    }
}

type ActionResult<T = Outcome> = std::result::Result<T, ActionFailure>;

#[derive(Default, Clone, Copy, PartialEq)]
enum Description {
    #[default]
    New,
    Check,
    Retry,
    Mismatch,
    Verified,
}

#[derive(Default)]
struct App {
    journey: journey::State,
    wallet_subscriptions: wallet::Subscriptions,

    receipt_checks: receipt::Checks,
    journal: Rc<history::Journal>,
    profile: Option<ModeratorProfile>,
    upload: Option<Value>,
    account: Option<String>,
    draft: Option<Draft>,
    description: Description,
    guidelines: bool,
    epoch: u64,
    busy: bool,
    read_sequence: u64,
    checking: Option<(u64, Action, &'static str)>,
    recovery_target: Option<String>,
    authoring_storage_blocked: bool,
    authoring_saved: Option<String>,
    format_chosen: bool,
    publication_target: Option<publications::Target>,
    refund_ready: bool,
    removal: Option<removal::Target>,
    funding: Option<progress::FundingRead>,
    content: content::ContentState,
    assets: assets::Assets,
    validation_shown: bool,
    wallet_chain: Option<u64>,
    wallet_refresh_pending: bool,
    wallet_refresh_running: bool,
    wallet_events_ready: bool,
    wallet_error: Option<&'static str>,
    archive_candidate: Option<archive::Prepared>,
    history_page: usize,
    publication_page: usize,
}
fn doc() -> web_sys::Document {
    web_sys::window().unwrap().document().unwrap()
}
fn journal(a: &Rc<RefCell<App>>) -> Rc<history::Journal> {
    a.borrow().journal.clone()
}
fn el(id: &str) -> Element {
    doc().get_element_by_id(id).unwrap()
}
fn text(id: &str, v: &str) {
    let node = el(id);
    if v.is_empty() {
        let _ = node.remove_attribute("data-tone");
    }
    if node.text_content().as_deref() != Some(v) {
        node.set_text_content(Some(v));
    }
}
fn input(id: &str) -> HtmlInputElement {
    el(id).dyn_into().unwrap()
}
fn area(id: &str) -> web_sys::HtmlTextAreaElement {
    el(id).dyn_into().unwrap()
}
fn authoring_fields() -> AuthorFields {
    let topics = area("topics")
        .value()
        .split([',', '\n'])
        .filter(|line| {
            !js_sys::JsString::from(*line)
                .trim()
                .as_string()
                .unwrap_or_default()
                .is_empty()
        })
        .map(str::to_owned)
        .collect();
    AuthorFields {
        entry_type: value("entrytype"),
        title: value("title"),
        description: area("description").value(),
        topics,
        language: value("language"),
        content_type: value("contenttype"),
        source: value("source"),
    }
}
fn authoring_metadata() -> Result<Value> {
    if area("description").value().trim().is_empty() {
        return Err("DESCRIPTION_REQUIRED");
    }
    authoring_fields().metadata().map_err(|e| e.0)
}
fn value(id: &str) -> String {
    if ["entrytype", "mimechoice", "removal-contract"].contains(&id) {
        el(id)
            .dyn_into::<web_sys::HtmlSelectElement>()
            .unwrap()
            .value()
    } else {
        input(id).value()
    }
}
fn invalidate(a: &Rc<RefCell<App>>) {
    for id in ["setup-feedback", "bee-feedback", "history-feedback"] {
        text(id, "");
    }
    content::clear(a);
    a.borrow_mut().funding = None;
    text("funds-feedback","Funding evidence cleared after the deployment or wallet context changed. Refresh before preparing a payment.");
    invalidate_authorization(a);
    if a.borrow().draft.is_none() {
        authoring::restore_upload(a, false);
    }
}
// Editing the publication invalidates its approval, not the wallet, fee
// snapshot, saved requests, removal work or deployment-bound guidelines.
fn invalidate_review(a: &Rc<RefCell<App>>) {
    let mut s = a.borrow_mut();
    s.draft = None;
    s.description = Description::New;
    s.epoch = s.epoch.wrapping_add(1);
    s.journey.readiness = journey::ReviewState::default();
    drop(s);
    input("ack").set_checked(false);
    input("resubmit").set_checked(false);
    for id in [
        "prepare-feedback",
        "description-feedback",
        "completion-feedback",
        "draft-feedback",
        "transaction-feedback",
        "notice",
    ] {
        text(id, "");
    }
}
fn invalidate_payment_wallet(a: &Rc<RefCell<App>>) {
    {
        let mut s = a.borrow_mut();
        s.account = None;
        s.wallet_chain = None;
        s.wallet_error = None;
        s.funding = None;
    }
    text("setup-feedback", "");
    text(
        "funds-feedback",
        "Payment-account evidence needs a fresh check. Your content and draft are kept.",
    );
    // File verification belongs to its bytes/reference/access context, not a wallet.
    // Keep it and the prepared draft; invalidate all wallet-bound authorizations.
    invalidate_authorization(a);
}
fn invalidate_authorization(a: &Rc<RefCell<App>>) {
    let mut s = a.borrow_mut();
    s.receipt_checks = receipt::Checks::default();
    text("history-sync", "");
    let _ = el("submissionreceipt").remove_attribute("aria-busy");
    s.journal.context_changed();
    s.archive_candidate = None;
    s.history_page = 0;
    s.publication_page = 0;
    s.recovery_target = None;
    journey::hidden("imported-decline-recovery", true);
    s.publication_target = None;
    s.refund_ready = false;
    s.removal = None;
    input("removal-ack").set_checked(false);
    s.epoch = s.epoch.wrapping_add(1);
    if s.description == Description::Verified {
        s.description = Description::Check;
    }
    text("notice", "");
    text("description-feedback", "");
    s.guidelines = false;
    text("guideline-sections", "");
    text("completion-feedback", "");
    input("ack").set_checked(false);
    input("resubmit").set_checked(false);
    text("archive-feedback","Archive context cleared. Existing transaction records are retained; prepare a new backup in the intended context.");
    for id in ["funds", "case", "owned", "guidelines"] {
        text(id, "Evidence cleared after context changed.");
    }
    el("request-list").set_text_content(None);
    text("selected-request", "No saved request selected.");
    text("selected-request-short", "Select a saved request to check.");
    el("publication-list").set_text_content(None);
    text(
        "publication-list-note",
        "Reconnect the intended account to read its saved submissions.",
    );

    text(
        "request-list-note",
        "Reconnect the intended account to read its saved requests.",
    );
    drop(s);
    journey::clear_publication(a);
    text("draft-feedback", "");
    text("transaction-feedback", "");
    presentation::pending(a);
    progress::render(a);
}
fn active(a: &Rc<RefCell<App>>, epoch: u64) -> Result<()> {
    if a.borrow().epoch != epoch {
        Err("CONTEXT_CHANGED")
    } else {
        Ok(())
    }
}
fn context(a: &Rc<RefCell<App>>) -> Result<(ModeratorProfile, String, u64)> {
    let s = a.borrow();
    Ok((
        s.profile.clone().ok_or("PROFILE_REQUIRED")?,
        s.account.clone().ok_or("CONNECT_WALLET")?,
        s.epoch,
    ))
}
fn bind(a: &Rc<RefCell<App>>, id: &str, action: Action, event: &str) {
    let state = a.clone();
    let cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| dispatch(state.clone(), action));
    el(id)
        .add_event_listener_with_callback(event, cb.as_ref().unchecked_ref())
        .unwrap();
    cb.forget();
}
// Invalidate evidence before releasing the UI. A receipt reconciliation owns
// the journal lock until it finishes, including any save already in progress.
fn cancel_read(a: &Rc<RefCell<App>>, timeout: bool) {
    let Some((_, action, feedback)) = a.borrow_mut().checking.take() else {
        return;
    };
    let epoch = a.borrow().epoch;
    a.borrow_mut().epoch = epoch.wrapping_add(1);
    let review = matches!(action, Action::PreviewDraft | Action::LoadGuidelines);
    if action == Action::PreviewDraft {
        text("draft", "Review publication");
    }
    if action == Action::ReadFunds || (review && a.borrow().guidelines) {
        text(
            "funds-feedback",
            "Fee check stopped. Refresh before payment.",
        );
    }
    let message = if timeout {
        "Check timed out. Retry when the connection is ready."
    } else {
        "Check stopped. Retry when ready."
    };
    if review {
        let status = if a.borrow().guidelines {
            "Guidelines verified. Refresh fees before payment."
        } else if timeout {
            "Guideline check timed out. Your draft is kept. Retry guidelines."
        } else {
            "Guideline check stopped. Your draft is kept. Retry when ready."
        };
        text("draft-feedback", status);
    } else {
        text(feedback, message);
        text("notice", message);
    }
    if action == Action::OpenPublication {
        text(
            "read-label",
            "Stopping after the current receipt operation…",
        );
        journey::hidden("stop-read", true);
    } else {
        journey::hidden("read-status", true);
        presentation::busy(a, None);
        progress::render(a);
        refresh_wallet_after_event(a);
    }
}

fn dispatch(a: Rc<RefCell<App>>, action: Action) {
    if a.borrow().busy {
        if action == Action::DownloadContent {
            if let Err(code) = content::download(&a) {
                text("inspection-feedback", &content::help(code));
            }
        }
        if action == Action::ExportDraft {
            if authoring::export(&a).is_err() {
                text(
                    "authoring-note",
                    "Could not export the draft. Keep this tab open.",
                );
            }
        }
        return;
    }
    if action == Action::CheckSubmissionReceipt && journey::check_submission(&a) {
        journey::focus("payment-state");
        return;
    }
    if matches!(
        action,
        Action::Connect
            | Action::Approve
            | Action::Submit
            | Action::PublishDescription
            | Action::RepublishDescription
    ) && doc()
        .get_element_by_id("browser-storage")
        .is_some_and(|p| p.has_attribute("aria-busy"))
    {
        text(
            "transaction-feedback",
            "Finish the storage request before changing networks or paying.",
        );
        return;
    }
    if action == Action::PreviewDraft && !validation::check(&a, true) {
        return;
    }
    if action == Action::PreviewDraft && a.borrow().journey.view == journey::View::Editor {
        // Busy controls lose focus before the async transition opens Review.
        a.borrow_mut().journey.editor_focus =
            doc()
                .active_element()
                .and_then(|node| match node.id().as_str() {
                    "draft" => Some("draft"),
                    "editor-next" => Some("editor-next"),
                    _ => None,
                });
    }
    if matches!(
        action,
        Action::CheckDescription | Action::PublishDescription | Action::RepublishDescription
    ) {
        text("transaction-feedback", "");
    }

    if action == Action::CheckDescription && a.borrow().draft.is_none() {
        return;
    }
    if action == Action::SelectContent && a.borrow().journey.reference_route {
        return;
    }
    // Rendering syncs the preset from the exact type. Preserve this user's
    // selection first; apply_format still validates, invalidates review and saves.
    if action == Action::UseMimeType {
        a.borrow_mut().format_chosen = true;
        let selected = value("mimechoice");
        if !selected.is_empty() && selected != "custom" {
            input("contenttype").set_value(&selected);
        }
    }
    {
        let mut s = a.borrow_mut();
        s.journey.revision = s.journey.revision.wrapping_add(1);
    }
    let navigation_revision = a.borrow().journey.revision;
    // History can start the same verification as Review. Keep a receipt
    // failure with its card, separate from a later case-detail read failure.
    let opening = if action == Action::OpenPublication {
        publications::begin_open(&a);
        let checking = a
            .borrow()
            .publication_target
            .as_ref()
            .is_some_and(|t| a.borrow().receipt_checks.checking_id(&t.key));
        if checking {
            let feedback = presentation::task_feedback(action, a.borrow().journey.view);
            text(feedback,"This payment is still being checked. The previous case is closed. Retry when verification finishes.");
            progress::render(&a);
            return;
        }
        progress::opening_request(&a)
    } else {
        None
    };
    let feedback = presentation::task_feedback(action, a.borrow().journey.view);
    {
        let mut state = a.borrow_mut();
        state.journey.notice_view = state.journey.view;
    }
    presentation::busy(&a, Some(action));
    progress::render(&a);
    text("notice", "");
    let check = match action {
        Action::PreviewDraft => Some("Preparing your publication for review…"),
        Action::CheckDescription => {
            Some("Checking the exact description on Swarm. No upload or payment…")
        }
        Action::CheckContent | Action::UseReference | Action::UseSavedFile => {
            Some("Reading Swarm and checking the exact content reference…")
        }
        Action::OpenPublication => Some("Checking the saved receipt and case number…"),
        Action::ReadCase => Some("Checking case status and current listings…"),
        Action::LoadGuidelines => Some("Verifying the guidelines against this deployment…"),
        Action::ReadFunds => Some("Checking the Chiado fee, balance and allowance…"),
        _ => None,
    };
    let sequence = {
        let mut state = a.borrow_mut();
        state.read_sequence = state.read_sequence.wrapping_add(1);
        let id = state.read_sequence;
        state.checking = check.map(|_| (id, action, feedback));
        id
    };
    let _ = el(feedback).remove_attribute("data-tone");
    if check.is_some() {
        let position = if matches!(action, Action::PreviewDraft | Action::LoadGuidelines) {
            text("draft-feedback", "");
            let _ = el("draft-feedback").remove_attribute("data-tone");
            journey::hidden("loadguidelines", true);
            "draft-feedback"
        } else {
            feedback
        };
        let target = el(position);
        if let Some(parent) = target.parent_element() {
            let _ = parent.insert_before(&el("read-status"), Some(&target));
        }
        text(feedback, "");
    } else {
        text(feedback, action.working_message());
    }
    if action == Action::PreviewDraft {
        text("draft", "Preparing review…");
    }
    spawn_local(async move {
        let window = web_sys::window().unwrap();
        let weak = Rc::downgrade(&a);
        let timeout = Closure::<dyn FnMut()>::new(move || {
            if let Some(state) = weak.upgrade() {
                if state.borrow().checking.is_some_and(|c| c.0 == sequence) {
                    cancel_read(&state, true);
                }
            }
        });
        let timer = check.and_then(|message| {
            let selected = if action == Action::OpenPublication {
                a.borrow()
                    .publication_target
                    .as_ref()
                    .and_then(|t| t.case_id.clone())
            } else {
                None
            };
            text(
                "read-label",
                &selected
                    .map(|id| format!("Case {id} · Checking the saved receipt…"))
                    .unwrap_or_else(|| message.into()),
            );
            journey::hidden("read-status", false);
            journey::hidden("stop-read", false);
            window
                .set_timeout_with_callback_and_timeout_and_arguments_0(
                    timeout.as_ref().unchecked_ref(),
                    60000,
                )
                .ok()
        });
        let result = history::coordinated(&a, action).await;
        if let Some(timer) = timer {
            window.clear_timeout_with_handle(timer);
        }
        if check.is_some() {
            if a.borrow().read_sequence != sequence {
                return;
            }
            journey::hidden("read-status", true);
            if a.borrow_mut().checking.take().is_none() {
                if action == Action::OpenPublication {
                    presentation::busy(&a, None);
                    progress::render(&a);
                    refresh_wallet_after_event(&a);
                }
                return;
            }
        }
        let mut receipt_problem = false;
        if let Some((epoch, request)) = opening {
            if active(&a, epoch).is_ok() {
                let status = result.as_ref().err().and_then(|err| {
                    progress::opening_request(&a)
                        .filter(|(_, current)| current == &request)
                        .map(|_| receipt::Status::from_error(err.code))
                });
                if let Some(status) = status {
                    a.borrow_mut().receipt_checks.note(&request, status);
                    receipt_problem = true;
                }
            }
        }
        let succeeded = result.is_ok();
        // Once prepared, Review owns the result even if the editor initiated it.
        let feedback = if action == Action::PreviewDraft && a.borrow().draft.is_some() {
            "draft-feedback"
        } else {
            feedback
        };
        let wallet_selection_required =
            matches!(&result, Err(error) if error.code == "WALLET_SELECTION_REQUIRED");
        presentation::busy(&a, None);
        if action == Action::PreviewDraft {
            text("draft", "Review publication");
        }
        match result {
            Err(error) => {
                let code = error.code;
                if action == Action::Connect && a.borrow().account.is_none() {
                    a.borrow_mut().wallet_error = Some(code);
                }
                let specific = error.message.is_some();
                let message = if let Some(message) = error.message {
                    message
                } else if action == Action::ImportHistory && code == "FILE_REQUIRED" {
                    "Choose a saved public history JSON file before merging. Existing requests have been kept.\nDetails: FILE_REQUIRED".into()
                } else if action.is_content() {
                    content::help(code)
                } else if action.is_authoring_file() {
                    format!("The authoring file could not be saved or loaded. Your current text has been kept. Check the selected file and try saving a draft file again.\nDetails: {code}")
                } else if action.is_archive()
                    || matches!(
                        action,
                        Action::ApproveRemoval
                            | Action::SubmitRemoval
                            | Action::CheckApprovalReceipt
                            | Action::CheckSubmissionReceipt
                            | Action::CheckRemovalReceipt
                            | Action::Approve
                            | Action::Submit
                            | Action::Refund
                            | Action::CheckReceipt
                            | Action::ReadHistory
                            | Action::SaveHistory
                            | Action::ImportHistory
                            | Action::ExportHistory
                            | Action::OpenPublication
                    )
                {
                    presentation::error(code)
                } else {
                    code.to_owned()
                };
                let message = if specific {
                    message
                } else {
                    progress::explain(&a, code, &message)
                };
                if action == Action::Connect && a.borrow().account.is_none() {
                    text("wallet", "Chiado connection not verified.");
                }
                let _ = el(feedback).set_attribute("data-tone", "error");
                let message=match (action,code) {
                    (Action::OpenPublication,"HISTORY_BUSY_IN_ANOTHER_TAB")=>receipt::switch_message(a.borrow().publication_target.as_ref().and_then(|target|target.case_id.as_deref())),
                    (Action::OpenPublication,"TIMEOUT"|"RPC_ERROR"|"RPC_READ_FAILED"|"RPC_HTTP_ERROR"|"RESOURCE_READ_FAILED"|"RESOURCE_UNAVAILABLE"|"HTTP_ERROR")=>
                        "Current case status unavailable. Retry the case check. No new payment is needed.".into(),
                    _=>message,
                };
                if !matches!(
                    action,
                    Action::CheckSubmissionReceipt
                        | Action::CheckApprovalReceipt
                        | Action::OpenPublication
                ) {
                    text("notice", &message);
                }
                if receipt_problem && code != "HISTORY_BUSY_IN_ANOTHER_TAB" {
                    text(feedback, "");
                } else {
                    text(feedback, &message);
                }
                if a.borrow().journey.revision == navigation_revision {
                    validation::action_error(action, code);
                }
                if action.is_authoring_file() {
                    text("authoring-note", &message);
                    if action == Action::ImportDraft {
                        text("draftfile-error", "Choose a saved Publisher draft JSON file here. Choose your photo in Content; your current draft has been kept.");
                    }
                }
            }
            Ok(outcome) => {
                if matches!(
                    action,
                    Action::PublishDescription
                        | Action::CheckDescription
                        | Action::RepublishDescription
                        | Action::CheckContent
                        | Action::UploadContent
                ) {
                    let _ = el(feedback).set_attribute("data-tone", "success");
                }
                if action == Action::Connect && a.borrow().account.is_some() {
                    a.borrow_mut().wallet_error = None;
                }
                progress::render(&a);
                let message = if action == Action::ReadFunds && feedback == "setup-feedback" {
                    let s = a.borrow();
                    let height = s
                        .funding
                        .as_ref()
                        .and_then(|f| {
                            f.source["number"]
                                .as_str()
                                .and_then(|n| crate::browser::transport::quantity(n).ok())
                        })
                        .unwrap_or(0);
                    format!(
                        "{}\nBlock {height} snapshot. Rechecked before payment.",
                        journey::review_cost(&s)
                    )
                } else {
                    outcome.message
                };
                if action == Action::Submit {
                    // The journal owns broadcast, pending and confirmed messaging.
                    text(feedback, "");
                    text("notice", outcome.notice.as_deref().unwrap_or(""));
                } else {
                    text(feedback, &message);
                    text("notice", outcome.notice.as_deref().unwrap_or(&message));
                }
            }
        }
        presentation::pending(&a);
        if context(&a).is_ok() {
            if let Err(code) = presentation::render_history(&a) {
                text("request-list-note", &presentation::error(code));
            }
            if let Err(code) = publications::render(&a) {
                text("publication-list-note", &presentation::error(code));
            }
        }
        progress::render(&a);
        let same_workspace = a.borrow().journey.revision == navigation_revision;

        if same_workspace && action.is_archive() {
            let _ = el("archive-feedback")
                .dyn_into::<web_sys::HtmlElement>()
                .unwrap()
                .focus();
        }
        if action == Action::UseMimeType && same_workspace {
            let _ = el(if value("mimechoice") == "custom" {
                "contenttype"
            } else {
                "mimechoice"
            })
            .dyn_into::<web_sys::HtmlElement>()
            .unwrap()
            .focus();
        }
        journey::after_action(&a, action, succeeded, navigation_revision);
        refresh_wallet_after_event(&a);
        if same_workspace && action == Action::Connect && wallet_selection_required {
            let _ = el("wallet-picker")
                .dyn_into::<web_sys::HtmlElement>()
                .unwrap()
                .focus();
        }
        if same_workspace
            && (action != Action::ApplyBee
                || (succeeded && a.borrow().journey.view == journey::View::Source))
            && matches!(
                action,
                Action::ApplyBee
                    | Action::ReadHistory
                    | Action::SaveHistory
                    | Action::ImportHistory
                    | Action::ExportHistory
            )
        {
            journey::open_ancestors(&el(feedback));
            let _ = el(feedback)
                .dyn_into::<web_sys::HtmlElement>()
                .unwrap()
                .focus();
        }
    });
}
async fn run(a: &Rc<RefCell<App>>, action: Action) -> ActionResult {
    #[cfg(feature = "isolated-publisher")]
    if matches!(action, Action::ApplyBee) {
        return Err("ISOLATED_READ_ONLY".into());
    }
    let mut outcome = Outcome {
        message: action.success_message().into(),
        notice: None,
    };
    match action {
        Action::ExportDraft | Action::ImportDraft => authoring::transfer(a, action).await?,
        Action::UseMinimum => progress::minimum(a)?,
        Action::ReadRemoval => outcome.message = removal::review(a).await?,
        Action::RemovalMinimum => removal::minimum(a)?,
        Action::CheckRemovalReceipt => {
            outcome.message = progress::check_latest(a, "remove").await?
        }
        Action::PrepareArchive => outcome.message = archive::prepare(a)?,
        Action::VerifyArchive => outcome.message = archive::verify(a).await?,
        Action::CommitArchive => outcome.message = archive::commit(a).await?,
        Action::HistoryPrevious | Action::HistoryNext => {
            let page = a.borrow().history_page;
            a.borrow_mut().history_page = if action == Action::HistoryPrevious {
                page.saturating_sub(1)
            } else {
                page.saturating_add(1)
            };
        }
        Action::PublicationPrevious | Action::PublicationNext => {
            let page = a.borrow().publication_page;
            a.borrow_mut().publication_page = if action == Action::PublicationPrevious {
                page.saturating_sub(1)
            } else {
                page.saturating_add(1)
            };
        }
        Action::UseMimeType => outcome.message = validation::apply_format(a)?,
        Action::SelectVersion => outcome.message = setup::choose_version(a)?,
        Action::CheckApprovalReceipt => {
            outcome.message = progress::check_latest(a, "approve").await?
        }
        Action::CheckSubmissionReceipt => {
            outcome.message = progress::check_latest(a, "submit").await?
        }
        Action::ExportHistory | Action::ImportHistory | Action::SaveHistory => {
            outcome.message = transfers::transfer(a, action).await?
        }
        Action::SelectContent => outcome.message = content::selected(a).await?,
        Action::UseReference | Action::UseSavedFile => {
            outcome.message = content::use_reference(a, action == Action::UseSavedFile).await?
        }
        Action::ApplyBee => outcome.message = content::apply_bee(a)?,
        Action::UploadContent => outcome.message = content::upload(a).await?,
        Action::CheckContent => outcome.message = content::check(a).await?,
        Action::DownloadContent => outcome.message = content::download(a)?,
        Action::Connect => {
            if a.borrow().profile.is_none() {
                return Err("PROFILE_REQUIRED".into());
            }
            choose_wallet(a)?;
            invalidate_payment_wallet(a);
            install_events(a)?;
            let requested = wallet::account(&wallet::read("eth_requestAccounts").await?)?;
            let account = read_payment_wallet(a, Some(&requested)).await?;
            let epoch = a.borrow().epoch;
            text("wallet", &format!("Chiado · {account}"));
            a.borrow_mut().account = Some(account);
            clear_old_wallet_notice();
            text(
                "setup-feedback",
                "Chiado connected. Checking publication requirements…",
            );
            progress::render(a);
            if progress::completed(a) {
                return Ok(outcome);
            }
            let verified = if a.borrow().draft.is_some() {
                match load_guidelines(a).await {
                    Ok(pin) => Some(pin),
                    Err(code) => {
                        active(a, epoch)?;
                        text(
                            "draft-feedback",
                            &format!(
                                "Guidelines unavailable. Retry before payment. Details: {code}"
                            ),
                        );
                        None
                    }
                }
            } else {
                None
            };
            active(a, epoch)?;
            match progress::refresh_funds_at(a, true, verified).await {
                Ok(()) => {
                    active(a, epoch)?;
                    if value("fee").trim().is_empty() {
                        progress::minimum(a)?;
                    }
                }
                Err(code) => {
                    active(a, epoch)?;
                    text("funds-feedback", &format!("Connected, but fee information could not be loaded. Retry fee refresh. Details: {code}"));
                }
            }
        }
        Action::ReadFunds => {
            progress::refresh_funds(a).await?;
        }
        Action::PreviewDraft | Action::LoadGuidelines => {
            if action == Action::PreviewDraft {
                let draft = authoring::current_draft()?;
                let unchanged = a.borrow().draft.as_ref().is_some_and(|old| {
                    old.meta_hash == draft.meta_hash
                        && old.content_hash == draft.content_hash
                        && old.topic_keys == draft.topic_keys
                });
                if !unchanged {
                    invalidate_review(a);
                }
                a.borrow_mut().draft = Some(draft);
                let origin = a.borrow().journey.view;
                if origin == journey::View::Editor {
                    a.borrow_mut().journey.notice_view = journey::View::Review;
                    journey::show(a, journey::View::Review, false);
                }
            } else if a.borrow().draft.is_none() {
                return Err("AUTHOR_FIELDS_INVALID".into());
            }
            progress::render(a);
            if progress::completed(a) {
                return Ok(outcome);
            }
            let epoch = a.borrow().epoch;
            let verified = if a.borrow().guidelines {
                None
            } else {
                text(
                    "read-label",
                    "Checking the deployment and its guidelines… No upload or payment.",
                );
                let result = load_guidelines(a).await;
                active(a, epoch)?;
                match result {
                    Ok(pin) => Some(pin),
                    Err(code) => {
                        let reason = match code {
                            "GUIDELINES_HASH_MISMATCH" => {
                                "The document does not match this deployment."
                            }
                            "RESOURCE_READ_FAILED" | "HTTP_ERROR" | "RPC_READ_FAILED" => {
                                "The read failed or timed out."
                            }
                            _ => "The deployment or document could not be authenticated.",
                        };
                        return Err(ActionFailure {
                            code,
                            message: Some(format!("Could not verify the guidelines. {reason} Your draft is kept. Retry before publishing.")),
                        });
                    }
                }
            };
            outcome.message = "Guidelines verified for this deployment.".into();
            text("draft-feedback", &outcome.message);
            progress::render(a);
            if context(a).is_ok() && a.borrow().funding.is_none() {
                text(
                    "read-label",
                    "Checking the fee, balance and allowance… No payment.",
                );
                let result = progress::refresh_funds_at(a, true, verified).await;
                active(a, epoch)?;
                match result {
                    Ok(()) => { if value("fee").trim().is_empty() { progress::minimum(a)?; } }
                    Err(code) => text("funds-feedback", &format!("Publication prepared, but fee information is unavailable. Retry the fee check before paying. Details: {code}")),
                }
            }
        }
        Action::CheckDescription => {
            verify_description(a).await?;
            outcome.message = "Description verified. No upload or payment was sent.".into();
        }
        Action::PublishDescription | Action::RepublishDescription => {
            publish_description(a, action == Action::RepublishDescription).await?;
            outcome.message = "Description published and verified. No wallet payment sent.".into();
        }
        Action::Approve
        | Action::Submit
        | Action::ApproveRemoval
        | Action::SubmitRemoval
        | Action::Refund => {
            let refund_case = if action == Action::Refund {
                Some(
                    a.borrow()
                        .journey
                        .publication
                        .as_ref()
                        .filter(|p| p.verified && p.refund)
                        .ok_or("NO_VERIFIED_REFUND")?
                        .id
                        .clone(),
                )
            } else {
                None
            };
            let removing = matches!(action, Action::ApproveRemoval | Action::SubmitRemoval);
            let approving = matches!(action, Action::Approve | Action::ApproveRemoval);
            let request = match action {
                Action::Approve | Action::ApproveRemoval => "approve",
                Action::Submit => "submit",
                Action::SubmitRemoval => "remove",
                Action::Refund => "refund",
                _ => unreachable!(),
            };
            a.borrow()
                .profile
                .as_ref()
                .ok_or("PROFILE_REQUIRED")?
                .purpose
                .check_publication(request)
                .map_err(|e| e.0)?;
            if action != Action::Refund && !removing {
                content::require(a)?;
                if let Err(code) = verify_description(a).await {
                    return Err(ActionFailure {
                        code,
                        message: Some(format!(
                            "No new wallet request opened. {}",
                            progress::explain(a, code, &presentation::error(code))
                        )),
                    });
                }
            }
            a.borrow_mut().funding = None;
            text("funds-feedback","The earlier balance snapshot was cleared for this wallet request. Refresh balances before preparing another payment.");
            if action == Action::Refund {
                a.borrow_mut().refund_ready = false;
            }
            let (p, who, epoch) = context(a)?;
            wallet::check(p.deployment.chain_id, &who).await?;
            let c = io::begin(&p).await?;
            if action != Action::Refund {
                crate::browser::versioning::require_active(&p, &c.pin).await?;
            }
            let mut removal_intent = None;
            let (to, data) = if action == Action::Refund {
                let id = positive(refund_case.as_deref().ok_or("NO_VERIFIED_REFUND")?)?;
                let io::CaseRead { case, owed, .. } = io::case(&p, &c, id).await?;
                if owed == Uint256::ZERO {
                    return Err("NO_REFUND".into());
                }
                text(
                    "case",
                    &format!(
                        "Refund {} goes to the account that opened this case, {}.",
                        crate::browser::token_amounts::describe(owed, p.display.as_ref()),
                        case.submitter
                    ),
                );
                (
                    p.deployment.moderation.address.clone(),
                    format!(
                        "{}{}",
                        swarm_core::selector("withdrawRefund(uint256)"),
                        id.abi()
                    ),
                )
            } else if removing {
                let intent = removal::fresh(a, &p, &c).await?;
                let amount = fee(as_str(&intent["fee"])?).map_err(|e| e.0)?;
                let (min, balance, allowance) = io::funds(&p, &c, &who).await?;
                if amount < min {
                    return Err("FEE_TOO_LOW".into());
                }
                if balance < amount {
                    return Err("INSUFFICIENT_BALANCE".into());
                }
                let call = if approving {
                    if allowance >= amount {
                        return Err("APPROVAL_NOT_NEEDED".into());
                    }
                    (
                        p.deployment.token.address.clone(),
                        encode_approve(&p.deployment.moderation.address, amount)
                            .map_err(|e| e.0)?,
                    )
                } else {
                    if allowance < amount {
                        return Err("INSUFFICIENT_ALLOWANCE".into());
                    }
                    (
                        p.deployment.moderation.address.clone(),
                        swarm_core::publisher::encode_removal(
                            as_str(&intent["targetModeration"])?,
                            positive(as_str(&intent["targetCaseId"])?)?,
                            amount,
                        )
                        .map_err(|e| e.0)?,
                    )
                };
                removal_intent = Some(intent);
                call
            } else {
                let d = {
                    let s = a.borrow();
                    if s.description != Description::Verified {
                        return Err("METADATA_UPLOAD_REQUIRED".into());
                    }
                    if !s.guidelines || !input("ack").checked() {
                        return Err("GUIDELINES_ACK_REQUIRED".into());
                    }
                    s.draft.clone().ok_or("DRAFT_REQUIRED")?
                };
                let amount = progress::amount(a)?;
                let metadata: Value =
                    serde_json::from_slice(&d.bytes).map_err(|_| "INVALID_METADATA")?;
                if metadata["description"]
                    .as_str()
                    .is_none_or(|text| text.trim().is_empty())
                {
                    return Err("DESCRIPTION_REQUIRED".into());
                }
                let (min, balance, allowance) = io::funds(&p, &c, &who).await?;
                if amount < min {
                    return Err("FEE_TOO_LOW".into());
                }
                if balance < amount {
                    return Err("INSUFFICIENT_BALANCE".into());
                }
                if action == Action::Approve {
                    if allowance >= amount {
                        return Err("APPROVAL_NOT_NEEDED".into());
                    }
                    (
                        p.deployment.token.address.clone(),
                        encode_approve(&p.deployment.moderation.address, amount)
                            .map_err(|e| e.0)?,
                    )
                } else {
                    if allowance < amount {
                        return Err("INSUFFICIENT_ALLOWANCE".into());
                    }
                    (
                        p.deployment.moderation.address.clone(),
                        encode_submit(&d, amount).map_err(|e| e.0)?,
                    )
                }
            };
            io::finish(&p, &c).await?;
            wallet::check(p.deployment.chain_id, &who).await?;
            active(a, epoch)?;
            let intended = if action == Action::SubmitRemoval {
                removal_intent
            } else if action == Action::Submit {
                let s = a.borrow();
                let d = s.draft.as_ref().ok_or("DRAFT_REQUIRED")?;
                Some(
                    json!({"contentHash":d.content_hash,"metaHash":d.meta_hash,"topics":d.topic_keys,"fee":progress::amount(a)?.to_decimal()}),
                )
            } else {
                None
            };
            if journal(a).has_fault(&p, &who) {
                return Err("HISTORY_SAVE_REQUIRED".into());
            }
            let records = journal(a).load_current(&p, &who)?;
            let intent = intended.clone().unwrap_or(Value::Null);
            let caseid = if action == Action::Refund {
                refund_case.ok_or("NO_VERIFIED_REFUND")?
            } else {
                String::new()
            };
            history::guard_family(a, &p, &who, &records, request, &intent, &caseid).await?;
            active(a, epoch)?;
            wallet::check(p.deployment.chain_id, &who).await?;
            active(a, epoch)?;
            let mut reservation = history::record(&p, &who, request, &to, &data, intent, caseid);
            reservation["anchor"] = json!({"number":c.source["number"],"hash":c.source["hash"]});
            let mut pending = journal(a).reserve(&p, &who, records, reservation).await?;
            a.borrow_mut().recovery_target = Some(recovery::identity(pending.record()));
            journal(a).begin_wallet(pending.record(), p.display.clone());
            input("resubmit").set_checked(false);
            presentation::pending(a);
            text(
                "transaction-feedback",
                if action == Action::Approve {
                    "Waiting for spending approval in your wallet. This does not pay the moderation fee or create a case."
                } else if action == Action::Submit {
                    "Waiting for your wallet to authorize submission. No second submission will be sent."
                } else {
                    "Waiting for your wallet to authorize the reviewed request."
                },
            );
            let result = wallet::send_prepared(p.deployment.chain_id, &who, &to, &data).await;
            a.borrow_mut().funding = None;
            let hash = match result {
                Ok(hash) => hash,
                Err(e) => {
                    pending.failed(e).await;
                    return Err(e.into());
                }
            };
            let mut journal_saved = pending.broadcast(&hash).await;
            presentation::pending(a);
            // Preserve public hash even when wallet context changed while the prompt was open.
            input("txhash").set_value(&hash);
            outcome.message = if action == Action::Approve {
                "Spending approval sent. Checking confirmation automatically; the publication fee is not paid yet.".into()
            } else if action == Action::Submit {
                "Submission sent. Checking confirmation and the exact case identity automatically. Do not submit again while it is pending.".into()
            } else {
                format!("{request} broadcast: {hash}. Check its receipt before another send.")
            };
            text("transaction", &outcome.message);
            // The hash is already retained. A single optional read captures the actual nonce;
            // never predict or force a nonce before opening the wallet.
            if let Ok(nonce) = recovery::observe(&p, pending.record()).await {
                journal_saved &= pending.observed_nonce(nonce).await;
            }
            if !journal_saved {
                outcome.notice = Some(
                    "Broadcast hash retained in memory; save public history before another send."
                        .into(),
                );
            }
            if a.borrow().epoch != epoch {
                outcome.notice =
                    Some("Context changed after broadcast. Transaction hash retained.".into());
            }
        }
        Action::ReadHistory => {
            let (p, who, epoch) = context(a)?;
            wallet::check(p.deployment.chain_id, &who).await?;
            active(a, epoch)?;
            let refreshed = history::refresh_current(a).await;
            active(a, epoch)?;
            if let Err(code) = refreshed {
                text("history-sync", "Saved requests could not be refreshed. The displayed history may be out of date.");
                return Err(code.into());
            }
            text("history-sync", "");
            let records = journal(a).load_current(&p, &who)?;
            outcome.message = format!("{} retained records for this context. Read the paged recovery cards below; export saves the displayed page.",records.len());
            text("transaction", &outcome.message);
            presentation::render_history(a)?;
        }
        Action::ReadOwned => {
            let (p, who, epoch) = context(a)?;
            let cursor = value("cursor")
                .parse::<u64>()
                .map_err(|_| "INVALID_CURSOR")?;
            if cursor == 0 {
                return Err("INVALID_CURSOR".into());
            }
            let c = io::begin(&p).await?;
            let next = Uint256::hex(
                &io::view(&p, &c, &p.deployment.moderation.address, "nextCaseId()", "").await?,
            )
            .map_err(|e| e.0)?
            .as_u64()
            .map_err(|_| "SCAN_RANGE_UNSUPPORTED")?;
            let end = cursor.saturating_add(20).min(next);
            let mut lines = vec![];
            for id in cursor..end {
                let io::CaseRead {
                    case, owed: refund, ..
                } = io::case(&p, &c, Uint256::from_u64(id)).await?;
                active(a, epoch)?;
                if case.submitter.eq_ignore_ascii_case(&who) {
                    lines.push(format!(
                        "Case {id}: phase {}, refund {}, metadata {}",
                        case.phase,
                        crate::browser::token_amounts::describe(refund, p.display.as_ref()),
                        case.meta_hash
                    ));
                }
            }
            io::finish(&p, &c).await?;
            wallet::check(p.deployment.chain_id, &who).await?;
            active(a, epoch)?;
            input("cursor").set_value(&end.max(1).to_string());
            text(
                "owned",
                &format!(
                    "Source block {}. Scanned IDs {cursor} through {}. Next cursor {}.\n{}",
                    c.source["number"],
                    end.saturating_sub(1),
                    end,
                    lines.join("\n")
                ),
            );
        }
        Action::ReadCase => publications::read_case(a, positive(&value("caseid"))?, None).await?,
        Action::OpenPublication => publications::open(a).await?,
        Action::AcknowledgeImportedDecline => {
            outcome.message = recovery::acknowledge_imported_decline(a).await?;
        }
        Action::CheckReceipt => {
            outcome.message = recovery::check(a).await?.message;
            progress::after_receipt(a).await;
        }
    };
    Ok(outcome)
}
fn positive(s: &str) -> Result<Uint256> {
    let n = Uint256::decimal(s).map_err(|e| e.0)?;
    if n == Uint256::ZERO {
        return Err("INVALID_CASE_ID");
    }
    Ok(n)
}
// This operation has upload consent only. It cannot request a wallet send.
async fn publish_description(a: &Rc<RefCell<App>>, retry: bool) -> Result<()> {
    content::require(a)?;
    let expected = if retry {
        Description::Retry
    } else {
        Description::New
    };
    if a.borrow().description != expected {
        return Err("CHECK_PREVIOUS_UPLOAD");
    }
    let (p, who, epoch) = context(a)?;
    wallet::check(p.deployment.chain_id, &who).await?;
    let (draft, upload) = {
        let s = a.borrow();
        if !s.guidelines || !input("ack").checked() {
            return Err("GUIDELINES_ACK_REQUIRED");
        }
        (
            s.draft.clone().ok_or("DRAFT_REQUIRED")?,
            s.upload.clone().ok_or("UPLOAD_CONFIG_REQUIRED")?,
        )
    };
    let amount = progress::amount(a)?;
    if !retry && authoring::previous_upload(&draft) {
        return Err("CHECK_PREVIOUS_UPLOAD");
    }
    let action = if a.borrow().journey.readiness.has_allowance {
        Action::Submit
    } else {
        Action::Approve
    };

    let intent = json!({"contentHash":draft.content_hash,"metaHash":draft.meta_hash,"topics":draft.topic_keys,"fee":amount.to_decimal()});
    if journal(a).has_fault(&p, &who) {
        return Err("HISTORY_SAVE_REQUIRED");
    }
    let records = journal(a).load_current(&p, &who)?;
    // Publishing spends postage only. Repeat payment confirmation belongs to submission.
    if history::guard_family_state(a, &p, &who, &records, "submit", &intent, "")?
        && !input("resubmit").checked()
    {
        return Err("CHECK_PRIOR_TRANSACTION_BEFORE_RESENDING");
    }
    let c = io::begin(&p).await?;
    crate::browser::versioning::require_active(&p, &c.pin).await?;
    let (minimum, balance, allowance) = io::funds(&p, &c, &who).await?;
    if amount < minimum {
        return Err("FEE_TOO_LOW");
    }
    if balance < amount {
        return Err("INSUFFICIENT_BALANCE");
    }
    if action == Action::Approve && allowance >= amount {
        return Err("APPROVAL_NOT_NEEDED");
    }
    if action == Action::Submit && allowance < amount {
        return Err("INSUFFICIENT_ALLOWANCE");
    }
    io::finish(&p, &c).await?;
    active(a, epoch)?;
    wallet::check(p.deployment.chain_id, &who).await?;
    active(a, epoch)?;
    content::require(a)?;
    if authoring::current_draft()?.bytes != draft.bytes || !input("ack").checked() {
        return Err("CONTEXT_CHANGED");
    }
    text(
        "description-feedback",
        "Publishing the reviewed description to Swarm…",
    );
    let result = io::upload(&upload, &draft, retry).await;
    active(a, epoch)?;
    if let Err(code) = result {
        match code {
            "UPLOAD_CONTENT_MISMATCH" => a.borrow_mut().description = Description::Mismatch,
            "BROWSER_UPLOAD_NOT_SENT"
            | "STORAGE_LOCKED"
            | "STORAGE_PAYMENT_REQUIRED"
            | "STORAGE_BATCH_REQUIRED" => {}
            _ => a.borrow_mut().description = Description::Check,
        }
        return Err(code);
    }
    a.borrow_mut().description = Description::Verified;
    authoring::remember_upload(&draft).await;
    active(a, epoch)?;
    wallet::check(p.deployment.chain_id, &who).await?;
    active(a, epoch)
}

// Read-only even on a wallet action. An unavailable read never grants upload consent.
async fn verify_description(a: &Rc<RefCell<App>>) -> Result<()> {
    let (draft, upload, epoch) = {
        let s = a.borrow();
        (
            s.draft.clone().ok_or("DRAFT_REQUIRED")?,
            s.upload.clone().ok_or("UPLOAD_CONFIG_REQUIRED")?,
            s.epoch,
        )
    };
    if authoring::current_draft()?.bytes != draft.bytes {
        return Err("CONTEXT_CHANGED");
    }
    let result = io::verify_upload(&upload, &draft.bytes, &draft.meta_hash).await;
    active(a, epoch)?;
    match result {
        Ok(()) => {
            a.borrow_mut().description = Description::Verified;
            if !authoring::previous_upload(&draft) {
                authoring::remember_upload(&draft).await;
            }
            active(a, epoch)
        }
        Err(code) => {
            let mismatch = code == "UPLOAD_CONTENT_MISMATCH";
            a.borrow_mut().description = if mismatch {
                Description::Mismatch
            } else {
                Description::Retry
            };
            text("description-feedback", "");
            Err(if mismatch {
                code
            } else {
                "READBACK_UNAVAILABLE"
            })
        }
    }
}

async fn load_guidelines(a: &Rc<RefCell<App>>) -> Result<io::Context> {
    let p = a.borrow().profile.clone().ok_or("PROFILE_REQUIRED")?;
    let epoch = a.borrow().epoch;
    let c = io::begin(&p).await?;
    active(a, epoch)?;
    #[cfg(feature = "isolated-publisher")]
    let bytes = isolated::guidelines()?;
    #[cfg(not(feature = "isolated-publisher"))]
    let bytes = {
        let url = if p.guidelines_url == "./MODERATION_GUIDELINES.md" {
            let loc = web_sys::window()
                .unwrap()
                .location()
                .href()
                .map_err(|_| "INVALID_LOCATION")?;
            web_sys::Url::new_with_base(&p.guidelines_url, &loc)
                .map_err(|_| "INVALID_LOCATION")?
                .href()
        } else {
            p.guidelines_url.clone()
        };
        crate::browser::transport::fetch(
            &url,
            &web_sys::RequestInit::new(),
            swarm_core::review::MAX_REVIEW_BYTES,
        )
        .await?
    };
    active(a, epoch)?;
    let body = swarm_core::review::verify_guideline_bytes(&bytes, &p.deployment.guidelines.hash)
        .map_err(|e| e.0)?;
    io::finish(&p, &c).await?;
    active(a, epoch)?;
    presentation::guidelines(&body);
    a.borrow_mut().guidelines = true;
    Ok(c)
}

pub fn start_publisher() -> std::result::Result<(), JsValue> {
    crate::browser::application_origin().map_err(JsValue::from_str)?;
    mount()
}
fn mount() -> std::result::Result<(), JsValue> {
    el("app").set_inner_html(include_str!("view.html"));
    let a = Rc::new(RefCell::new(App::default()));
    #[cfg(not(feature = "isolated-publisher"))]
    let discovery_app = a.clone();
    #[cfg(not(feature = "isolated-publisher"))]
    let _ = wallet::discover(Rc::new(move || progress::render(&discovery_app)));
    bind_wallet_picker(&a)?;
    setup::official(&a).map_err(JsValue::from_str)?;
    authoring::restore_tab(&a);
    content::bind(&a)?;
    let state = a.clone();
    let stop = Closure::<dyn FnMut()>::new(move || cancel_read(&state, false));
    el("stop-read").add_event_listener_with_callback("click", stop.as_ref().unchecked_ref())?;
    stop.forget();
    let wrong_draft = Closure::<dyn FnMut()>::new(move || {
        let wrong = input("draftfile")
            .files()
            .and_then(|f| f.get(0))
            .is_some_and(|f| {
                !f.name().to_lowercase().ends_with(".json") || f.type_().starts_with("image/")
            });
        text(
            "draftfile-error",
            if wrong {
                "This is not a Publisher draft JSON file. Choose photos in Content; your current text has not changed."
            } else {
                ""
            },
        );
    });
    el("draftfile")
        .add_event_listener_with_callback("change", wrong_draft.as_ref().unchecked_ref())?;
    wrong_draft.forget();
    presentation::bind_requests(&a)?;
    publications::bind(&a)?;
    for (id, action, event) in [
        ("read-removal", Action::ReadRemoval, "click"),
        ("removal-minimum", Action::RemovalMinimum, "click"),
        ("removal-funds-refresh", Action::ReadFunds, "click"),
        ("approve-removal", Action::ApproveRemoval, "click"),
        ("submit-removal", Action::SubmitRemoval, "click"),
        (
            "removal-approval-receipt",
            Action::CheckApprovalReceipt,
            "click",
        ),
        ("removal-receipt", Action::CheckRemovalReceipt, "click"),
        ("preparearchive", Action::PrepareArchive, "click"),
        ("verifyarchive", Action::VerifyArchive, "click"),
        ("commitarchive", Action::CommitArchive, "click"),
        ("historyprev", Action::HistoryPrevious, "click"),
        ("historynext", Action::HistoryNext, "click"),
        ("publicationprev", Action::PublicationPrevious, "click"),
        ("publicationnext", Action::PublicationNext, "click"),
        ("profile-version", Action::SelectVersion, "change"),
        ("contentfile", Action::SelectContent, "change"),
        ("use-reference", Action::UseReference, "click"),
        ("use-saved-file", Action::UseSavedFile, "click"),
        ("applybee", Action::ApplyBee, "click"),
        ("checkcontent", Action::CheckContent, "click"),
        ("downloadcontent", Action::DownloadContent, "click"),
        ("connect", Action::Connect, "click"),
        ("readfunds", Action::ReadFunds, "click"),
        ("paymentfunds", Action::ReadFunds, "click"),
        ("useminimum", Action::UseMinimum, "click"),
        ("usemimetype", Action::UseMimeType, "click"),
        ("mimechoice", Action::UseMimeType, "change"),
        ("approvalreceipt", Action::CheckApprovalReceipt, "click"),
        ("submissionreceipt", Action::CheckSubmissionReceipt, "click"),
        ("publish-description", Action::PublishDescription, "click"),
        (
            "republish-description",
            Action::RepublishDescription,
            "click",
        ),
        ("check-description", Action::CheckDescription, "click"),
        ("draft", Action::PreviewDraft, "click"),
        ("loadguidelines", Action::LoadGuidelines, "click"),
        ("approve", Action::Approve, "click"),
        ("submit", Action::Submit, "click"),
        ("readcase", Action::ReadCase, "click"),
        ("loadowned", Action::ReadOwned, "click"),
        ("refund", Action::Refund, "click"),
        ("receipt", Action::CheckReceipt, "click"),
        (
            "acknowledge-imported-decline",
            Action::AcknowledgeImportedDecline,
            "click",
        ),
        ("history", Action::ReadHistory, "click"),
        ("exportdraft", Action::ExportDraft, "click"),
        ("importdraft", Action::ImportDraft, "click"),
        ("exporthistory", Action::ExportHistory, "click"),
        ("savehistory", Action::SaveHistory, "click"),
        ("importhistory", Action::ImportHistory, "click"),
    ] {
        bind(&a, id, action, event);
    }
    removal::bind(&a)?;
    for id in [
        "entrytype",
        "title",
        "description",
        "topics",
        "language",
        "contenttype",
        "source",
    ] {
        let state = a.clone();
        let cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            if state
                .borrow()
                .checking
                .is_some_and(|(_, op, _)| op != Action::OpenPublication)
            {
                cancel_read(&state, false);
            }
            if !state.borrow().busy {
                content::description_changed(&state);
                if id == "contenttype" {
                    state.borrow_mut().format_chosen = true;
                }
                invalidate_review(&state);
                authoring::save_tab(&state);
                if context(&state).is_ok() {
                    let _ = presentation::render_history(&state);
                }
                if context(&state).is_ok() {
                    let _ = publications::render(&state);
                }
                progress::render(&state);
            }
        });
        el(id).add_event_listener_with_callback("input", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }
    for id in [
        "fee",
        "caseid",
        "cursor",
        "txhash",
        "draftfile",
        "historyfile",
        "archivefile",
    ] {
        let state = a.clone();
        let cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            if state.borrow().busy {
                return;
            }
            let mut s = state.borrow_mut();
            s.epoch = s.epoch.wrapping_add(1);
            if id == "archivefile" {
                if let Some(c) = s.archive_candidate.as_mut() {
                    c.verified = false;
                }
            }
            if id == "caseid" {
                s.refund_ready = false;
                el("refund").set_attribute("disabled", "").unwrap();
            }
            text("case", "Evidence cleared after input changed.");
            drop(s);
            progress::render(&state);
        });
        el(id).add_event_listener_with_callback("input", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }
    for id in ["beeendpoint", "beebatch", "beeauth", "contentgateway"] {
        let state = a.clone();
        let cb = Closure::<dyn FnMut()>::new(move || {
            if state.borrow().busy {
                return;
            }
            validation::field(id, None);
            if id == "contentgateway" {
                content::gateway_changed(&state);
            } else {
                // Never use the old credentials with an edited endpoint.
                state.borrow_mut().upload = None;
                text(
                    "bee-feedback",
                    "Apply the changed Bee settings before uploading.",
                );
            }
            progress::render(&state);
        });
        el(id).add_event_listener_with_callback("input", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }
    for id in ["contentack", "resubmit"] {
        let state = a.clone();
        let cb = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            progress::render(&state);
        });
        el(id).add_event_listener_with_callback("change", cb.as_ref().unchecked_ref())?;
        cb.forget();
    }
    let state = a.clone();
    let ack = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        progress::render(&state);
    });
    el("ack").add_event_listener_with_callback("change", ack.as_ref().unchecked_ref())?;
    ack.forget();
    journey::bind(&a)?;
    progress::render(&a);
    Ok(())
}
fn choose_wallet(a: &Rc<RefCell<App>>) -> Result<bool> {
    let id = wallet::picker_choice("wallet-picker")?;
    if wallet::selected_id() == Some(id) {
        return Ok(false);
    }
    invalidate_payment_wallet(a);
    {
        let mut s = a.borrow_mut();
        s.account = None;
        s.wallet_chain = None;
    }
    text("wallet", "Not connected.");
    cleanup_events(a)?;
    wallet::select(id)?;
    text("wallet", "Wallet selected. Connect your intended account.");
    Ok(true)
}
fn bind_wallet_picker(a: &Rc<RefCell<App>>) -> Result<()> {
    let state = a.clone();
    let handler = Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
        if state.borrow().busy {
            progress::render(&state);
            return;
        }
        if let Err(code) = choose_wallet(&state) {
            text("setup-feedback", &progress::explain(&state, code, code));
        }
        progress::render(&state);
    });
    el("wallet-picker")
        .add_event_listener_with_callback("change", handler.as_ref().unchecked_ref())
        .map_err(|_| "WALLET_EVENTS_UNAVAILABLE")?;
    handler.forget();
    Ok(())
}
fn cleanup_events(a: &Rc<RefCell<App>>) -> Result<()> {
    a.borrow_mut().wallet_events_ready = false;
    let mut subscriptions = std::mem::take(&mut a.borrow_mut().wallet_subscriptions);
    let result = subscriptions.clear();
    a.borrow_mut().wallet_subscriptions = subscriptions;
    result
}
fn install_events(a: &Rc<RefCell<App>>) -> Result<()> {
    let watched = wallet::provider()?;
    let mut subscriptions = std::mem::take(&mut a.borrow_mut().wallet_subscriptions);
    let weak = Rc::downgrade(a);
    let result = subscriptions.install(move |event, _| {
        let Some(state) = weak.upgrade() else {
            return;
        };
        if !wallet::provider().is_ok_and(|p| js_sys::Object::is(&p, &watched)) {
            return;
        }
        invalidate_payment_wallet(&state);
        #[cfg(not(feature = "isolated-publisher"))]
        if let Ok(change) = web_sys::Event::new("publisher-wallet-changed") {
            let _ = doc().dispatch_event(&change);
        }
        {
            let mut s = state.borrow_mut();
            s.wallet_refresh_pending = event != "disconnect" && s.wallet_events_ready;
            if event == "disconnect" {
                s.wallet_error = Some("WALLET_DISCONNECTED");
            }
        }
        text(
            "wallet",
            if event == "disconnect" {
                "Wallet disconnected. Connect when ready."
            } else {
                "Checking the selected wallet's current account and network…"
            },
        );
        progress::render(&state);
        refresh_wallet_after_event(&state);
    });
    a.borrow_mut().wallet_events_ready = result.is_ok();
    a.borrow_mut().wallet_subscriptions = subscriptions;
    result
}

// Events invalidate signing immediately. Only read existing permission here:
// never request accounts, switch networks, sign or resend a transaction.
fn refresh_wallet_after_event(a: &Rc<RefCell<App>>) {
    {
        let mut s = a.borrow_mut();
        if !s.wallet_events_ready {
            s.wallet_refresh_pending = false;
            return;
        }
        if s.busy || s.wallet_refresh_running || !s.wallet_refresh_pending {
            return;
        }
        s.wallet_refresh_running = true;
    }
    let a = a.clone();
    spawn_local(async move {
        // Coalesce events during a read and allow one fresh attempt, not an
        // unbounded loop if a provider keeps emitting changes while queried.
        for _ in 0..2 {
            if a.borrow().busy {
                break;
            }
            a.borrow_mut().wallet_refresh_pending = false;
            let epoch = a.borrow().epoch;
            let provider = wallet::provider();
            let result = read_payment_wallet(&a, None).await;
            let same_provider = provider
                .as_ref()
                .is_ok_and(|old| wallet::provider().is_ok_and(|now| js_sys::Object::is(old, &now)));
            if active(&a, epoch).is_ok() && same_provider {
                match result {
                    Ok(account) => {
                        a.borrow_mut().account = Some(account.clone());
                        a.borrow_mut().wallet_error = None;
                        clear_old_wallet_notice();
                        text("wallet", &format!("Connected: {account}"));
                        text("setup-feedback", "Payment account verified on the required network. No transaction was sent.");
                        progress::render(&a);
                        let verified = if a.borrow().draft.is_some() && !progress::completed(&a) {
                            load_guidelines(&a).await.ok()
                        } else {
                            None
                        };
                        if active(&a, epoch).is_ok() && !progress::completed(&a) {
                            if let Err(code) = progress::refresh_funds_at(&a, true, verified).await
                            {
                                if active(&a, epoch).is_ok() {
                                    text("funds-feedback", &progress::explain(&a, code, code));
                                }
                            }
                        }
                    }
                    Err(code) => {
                        a.borrow_mut().account = None;
                        a.borrow_mut().wallet_error = Some(code);
                        let message = progress::explain(&a, code, &presentation::error(code));
                        text("wallet", &message);
                        text("setup-feedback", &message);
                    }
                }
            }
            if !a.borrow().wallet_refresh_pending {
                break;
            }
        }
        {
            let mut s = a.borrow_mut();
            s.wallet_refresh_running = false;
            if s.wallet_refresh_pending && !s.busy {
                s.wallet_refresh_pending = false;
                s.wallet_error = Some("WALLET_CONTEXT_UNSTABLE");
            }
        }
        progress::render(&a);
    });
}

fn clear_old_wallet_notice() {
    let notice = el("notice").text_content().unwrap_or_default();
    if notice.starts_with("Your wallet reports")
        || notice.starts_with("The selected wallet last reported")
        || notice.starts_with("Wallet context changed")
    {
        text("notice", "");
    }
}
async fn read_payment_wallet(a: &Rc<RefCell<App>>, expected: Option<&str>) -> Result<String> {
    if !a.borrow().wallet_events_ready {
        return Err("WALLET_EVENTS_UNAVAILABLE");
    }
    let p = a.borrow().profile.clone().ok_or("PROFILE_REQUIRED")?;
    let epoch = a.borrow().epoch;
    let provider = wallet::provider()?;
    let mut account = expected.map(str::to_owned);
    for _ in 0..2 {
        let raw_chain = wallet::read("eth_chainId")
            .await?
            .as_string()
            .ok_or("INVALID_WALLET_CHAIN")?;
        active(a, epoch)?;
        if !js_sys::Object::is(&wallet::provider()?, &provider) {
            return Err("CONTEXT_CHANGED");
        }
        let chain = crate::browser::transport::quantity(&raw_chain)?;
        a.borrow_mut().wallet_chain = Some(chain);
        if chain != p.deployment.chain_id {
            return Err("WALLET_CHAIN_CHANGED");
        }
        let current = wallet::account(&wallet::read("eth_accounts").await?)?;
        active(a, epoch)?;
        if !js_sys::Object::is(&wallet::provider()?, &provider) {
            return Err("CONTEXT_CHANGED");
        }
        if account.as_ref().is_some_and(|old| old != &current) {
            return Err("WALLET_ACCOUNT_CHANGED");
        }
        account = Some(current);
    }
    account.ok_or("NO_WALLET_ACCOUNT")
}
