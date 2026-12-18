//! Focused workspaces. This state controls presentation, never send authorization.
use super::*;
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(super) enum View {
    #[default]
    Editor,
    Review,
    Removal,
    Publications,
    Source,
    Records,
}
impl View {
    fn name(self) -> &'static str {
        match self {
            Self::Editor => "editor",
            Self::Review => "review",
            Self::Removal => "removal",
            Self::Publications => "publications",
            Self::Source => "source",
            Self::Records => "records",
        }
    }
    fn heading(self) -> &'static str {
        match self {
            Self::Editor => "editor-heading",
            Self::Review => "review-heading",
            Self::Removal => "removal-heading",
            Self::Publications => "publications-heading",
            Self::Source => "source-heading",
            Self::Records => "records-heading",
        }
    }
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "editor" => Self::Editor,
            "review" => Self::Review,
            "removal" => Self::Removal,
            "publications" => Self::Publications,
            "source" => Self::Source,
            "records" => Self::Records,
            _ => return None,
        })
    }
}
#[derive(Default, Clone, Copy)]
pub(super) struct ReviewState {
    pub approve: bool,
    pub has_allowance: bool,
    pub submit: bool,
    pub approval_open: bool,
    pub submission_open: bool,
    pub approval_manual: bool,
    pub submission_manual: bool,
    pub submitted: bool,
    pub journal: bool,
}
#[derive(Default)]
pub(super) struct State {
    pub view: View,
    pub notice_view: View,
    pub revision: u64,
    pub interaction: Rc<std::cell::Cell<u64>>,
    pub pointer_down: Rc<std::cell::Cell<bool>>,
    pub key_down: Rc<std::cell::Cell<bool>>,
    pub pending_render: bool,
    pub reference_route: bool,
    pub readiness: ReviewState,
    pub publication: Option<Publication>,
    pub polling: bool,
}
pub(super) struct Publication {
    pub key: Option<String>,
    pub id: String,
    pub title: Option<String>,
    pub phase: String,
    pub membership: String,
    pub next: String,
    pub source: String,
    pub refund: bool,
    pub verified: bool,
}
#[derive(Clone, Copy)]
pub(super) struct ReadOwner {
    epoch: u64,
    revision: u64,
    interaction: u64,
    view: View,
}
impl ReadOwner {
    fn capture(a: &Rc<RefCell<App>>) -> Self {
        let s = a.borrow();
        Self {
            epoch: s.epoch,
            revision: s.journey.revision,
            interaction: s.journey.interaction.get(),
            view: s.journey.view,
        }
    }
    fn can_present(self, a: &Rc<RefCell<App>>) -> bool {
        self.current(a)
            && self.interaction == a.borrow().journey.interaction.get()
            && !a.borrow().journey.pointer_down.get()
            && !a.borrow().journey.key_down.get()
            && !interactive_focus()
    }
    pub(super) fn current(self, a: &Rc<RefCell<App>>) -> bool {
        let s = a.borrow();
        self.epoch == s.epoch
            && self.revision == s.journey.revision
            && self.view == s.journey.view
            && !s.busy
    }
}
pub(super) fn hidden(id: &str, yes: bool) {
    if yes {
        let _ = el(id).set_attribute("hidden", "");
    } else {
        let _ = el(id).remove_attribute("hidden");
    }
}
pub(super) fn open_ancestors(node: &Element) {
    let mut parent = node.parent_element();
    while let Some(e) = parent {
        if e.tag_name() == "DETAILS" {
            let _ = e.set_attribute("open", "");
        }
        parent = e.parent_element();
    }
}
fn focus(id: &str) {
    open_ancestors(&el(id));
    let _ = el(id).dyn_into::<web_sys::HtmlElement>().unwrap().focus();
}
fn show(a: &Rc<RefCell<App>>, view: View, user: bool) {
    let mut s = a.borrow_mut();
    s.journey.view = view;
    if user {
        s.journey.revision = s.journey.revision.wrapping_add(1);
    }
    drop(s);
    if user {
        let _ = el("publisher-menu").remove_attribute("open");
    }
    if matches!(view, View::Records | View::Publications) && context(a).is_ok() {
        if let Err(e) = presentation::render_history(a) {
            text("request-list-note", &presentation::error(e));
        }
        if let Err(e) = publications::render(a) {
            text("publication-list-note", &presentation::error(e));
        }
        archive::render(a);
    }
    render(a);
    focus(view.heading());
}
pub(super) fn open_receipts() {
    for id in ["payment-followup", "removal-followup", "manual-followup"] {
        let _ = el(id).set_attribute("open", "");
        let _ = el(id).set_attribute("data-auto-open", "true");
    }
}
pub(super) fn open_records(a: &Rc<RefCell<App>>) {
    show(a, View::Records, true);
}
pub(super) fn clear_publication(a: &Rc<RefCell<App>>) {
    text("case-feedback", "");
    a.borrow_mut().journey.publication = None;
    hidden("publication-current", true);
}
fn short_amount(n: Uint256, p: Option<&swarm_core::Display>) -> String {
    match p {
        Some(d) => format!(
            "{} {}",
            crate::browser::token_amounts::decimal(n, d.decimals),
            d.symbol
        ),
        None => format!("{n} token base units"),
    }
}
// Match the next rendered workspace, even before its hidden attribute is updated.
fn feedback_visible(id: &str, view: View) -> bool {
    let mut node = Some(el(id));
    while let Some(e) = node {
        if let Some(owner) = e.get_attribute("data-view") {
            return owner == view.name();
        }
        if e.has_attribute("hidden") || (e.tag_name() == "DETAILS" && !e.has_attribute("open")) {
            return false;
        }
        node = e.parent_element();
    }
    true
}
pub(super) fn render(a: &Rc<RefCell<App>>) {
    let s = a.borrow();
    let view = s.journey.view;
    hidden(
        "draft-tools",
        !matches!(
            view,
            View::Editor | View::Review | View::Source | View::Records
        ) && s.draft.is_none(),
    );
    let notice = el("notice").text_content().unwrap_or_default();
    let duplicates = [
        "setup-feedback",
        "bee-feedback",
        "history-feedback",
        "content-feedback",
        "draft-feedback",
        "funds-feedback",
        "transaction-feedback",
        "publication-feedback",
        "recovery-feedback",
        "archive-feedback",
        "case-feedback",
        "removal-feedback",
        "authoring-note",
        "prepare-feedback",
    ]
    .iter()
    .any(|id| {
        feedback_visible(id, view) && el(id).text_content().as_deref() == Some(notice.as_str())
    });
    hidden(
        "notice",
        s.journey.notice_view != view
            || duplicates
            || notice.starts_with("Working…")
            || notice == "Action finished. Read its result below."
            || (notice.contains("AUTHOR_FIELDS_INVALID")
                && el("field-summary")
                    .text_content()
                    .unwrap_or_default()
                    .is_empty()),
    );
    let waiting_wallet = s
        .journal
        .pending()
        .as_ref()
        .is_some_and(|p| p.record["state"] == "requesting");
    text(
        "publisher-activity",
        if s.busy && s.journey.notice_view != view && !waiting_wallet {
            match s.journey.notice_view {
                View::Editor => "Working in the editor…",
                View::Review => "Working in Review & submit…",
                View::Removal => "Working on the removal request…",
                View::Source => "Working in Account…",
                View::Publications => "Refreshing publication status…",
                View::Records => "Checking saved request history…",
            }
        } else {
            ""
        },
    );
    hidden("history-attention", !s.journal.has_faults());
    hidden("source-funding-details", s.funding.is_none());
    hidden("publication-connect", s.account.is_some());

    let _ = el("publisher-skip").set_attribute("href", &format!("#{}", view.heading()));
    let panels = doc().query_selector_all("[data-view]").unwrap();
    for i in 0..panels.length() {
        let panel = panels.item(i).unwrap().unchecked_into::<Element>();
        let is_visible = panel.get_attribute("data-view").as_deref() == Some(view.name());
        if is_visible {
            let _ = panel.remove_attribute("hidden");
        } else {
            let _ = panel.set_attribute("hidden", "");
        }
    }
    let links = doc().query_selector_all("[data-view-link]").unwrap();
    for i in 0..links.length() {
        let e = links.item(i).unwrap().unchecked_into::<Element>();
        if e.get_attribute("data-view-link").as_deref() == Some(view.name()) {
            let _ = e.set_attribute("aria-current", "page");
        } else {
            let _ = e.remove_attribute("aria-current");
        }
    }
    hidden(
        "content-upload-actions",
        input("contentfile")
            .files()
            .is_none_or(|files| files.length() == 0),
    );
    hidden("content-inspection", value("reference").trim().is_empty());
    hidden("file-route", s.journey.reference_route);
    hidden("reference-route", !s.journey.reference_route);
    for (id, on) in [
        ("choose-file", !s.journey.reference_route),
        ("choose-reference", s.journey.reference_route),
    ] {
        let _ = el(id).set_attribute("aria-pressed", if on { "true" } else { "false" });
    }
    let p = s.profile.as_ref();
    text(
        "publisher-context",
        &p.map(|p| {
            if s.account.is_none() {
                return if p.purpose.is_standard() {
                    "Chiado testnet · Wallet not connected"
                } else {
                    "Earlier official work · Wallet not connected"
                }
                .into();
            }
            format!(
                "{} · Deployment {}…{} · Account {}",
                progress::network(p.deployment.chain_id),
                &p.deployment.moderation.address[..8],
                &p.deployment.moderation.address[38..],
                s.account
                    .as_ref()
                    .map(|v| format!("{}…{}", &v[..8], &v[v.len() - 4..]))
                    .unwrap_or_else(|| "not connected".into())
            )
        })
        .unwrap_or_else(|| "Official configuration unavailable · draft kept".into()),
    );
    if view == View::Editor {
        text(
            "publisher-context",
            if s.upload
                .as_ref()
                .is_some_and(|config| config["browser"] == true)
            {
                "Content preparation · storage uses Sepolia · moderation payment comes later on Chiado"
            } else {
                "Content preparation · using your upload connection"
            },
        );
    }
    text("wallet-capability","Use a compatible Ethereum browser wallet for signing. If it is unavailable here, save your draft file before continuing in another browser.");
    hidden("publication-review", s.draft.is_none());
    hidden("review-empty", s.draft.is_some());
    hidden("review-preparation", s.draft.is_none());
    hidden(
        "payment-task",
        s.draft.is_none()
            && !s.journey.readiness.approval_open
            && !s.journey.readiness.submission_open
            && el("transaction-feedback")
                .text_content()
                .unwrap_or_default()
                .is_empty(),
    );
    if let Some(d) = &s.draft {
        text("review-changes", &d.changes.join("; "));
        if let Ok(m) = serde_json::from_slice::<Value>(&d.bytes) {
            text("review-title", m["title"].as_str().unwrap_or("Publication"));
            text(
                "review-description",
                m["description"]
                    .as_str()
                    .unwrap_or("No description supplied."),
            );
            text(
                "review-attributes",
                &format!(
                    "{} · {} · {} · {}",
                    m["type"].as_str().unwrap_or(""),
                    m["language"].as_str().unwrap_or("Language not supplied"),
                    m["contentType"].as_str().unwrap_or(""),
                    m["topics"]
                        .as_array()
                        .map(|t| t
                            .iter()
                            .filter_map(|v| v.as_str())
                            .collect::<Vec<_>>()
                            .join(", "))
                        .unwrap_or_default()
                ),
            );
            text(
                "review-source",
                &m["source"]
                    .as_str()
                    .map(|v| format!("Declared source: {v}"))
                    .unwrap_or_default(),
            );
        }
        text(
            "review-content-state",
            if content::ready(a) {
                "Exact content inspection acknowledged."
            } else {
                "Content inspection is required. Return to the editor before uploading metadata or paying."
            },
        );
    }
    text(
        "review-account",
        &p.map(|p| {
            format!(
                "{}\nAccount {}\nToken {}\nSpender {}",
                progress::network(p.deployment.chain_id),
                s.account.as_deref().unwrap_or("Not connected"),
                p.deployment.token.address,
                p.deployment.moderation.address
            )
        })
        .unwrap_or_else(|| "Connect the account that will pay.".into()),
    );
    text(
        "review-account-summary",
        &p.map(|p| {
            format!(
                "{} · {}",
                progress::network(p.deployment.chain_id),
                s.account
                    .as_ref()
                    .map(|v| format!("Account {}…{}", &v[..8], &v[v.len() - 4..]))
                    .unwrap_or_else(|| {
                        if s.wallet_refresh_running || s.wallet_refresh_pending {
                            "Checking the selected wallet's current account and network…".into()
                        } else if let Some(code) = s.wallet_error {
                            progress::explain(a, code, &presentation::error(code))
                        } else {
                            "Connect your payment account".into()
                        }
                    })
            )
        })
        .unwrap_or_else(|| "Choose your publishing source before paying.".into()),
    );
    text("review-cost", &review_cost(&s));
    let resumed_upload = s.draft.as_ref().is_some_and(authoring::previous_upload);
    text(
        "upload-progress",
        if s.uploaded {
            "Upload complete"
        } else if resumed_upload {
            "Upload completed before interruption. The payment action will verify it again without uploading another copy."
        } else {
            ""
        },
    );
    hidden("upload-progress", !s.uploaded && !resumed_upload);
    let closed = s
        .funding
        .as_ref()
        .and_then(|f| f.active_version.as_ref())
        .zip(p)
        .is_some_and(|(active, p)| !active.eq_ignore_ascii_case(&p.deployment.moderation.address));
    hidden(
        "review-setup",
        p.is_some() && s.account.is_some() && !closed,
    );
    text(
        "review-setup",
        if closed {
            "Choose active version"
        } else {
            "Connect payment wallet"
        },
    );
    hidden("review-inspect", true);
    hidden("loadguidelines", s.draft.is_none() || s.guidelines);
    hidden("metadata-ack", s.draft.is_none() || !s.guidelines);
    hidden("metadata-upload-effect", s.uploaded || s.draft.is_none());
    let format = value("mimechoice");
    let exact = value("contenttype");
    if format != "custom" && format != exact {
        let selector = el("mimechoice")
            .dyn_into::<web_sys::HtmlSelectElement>()
            .unwrap();
        selector.set_value(&exact);
        if selector.value().is_empty() {
            selector.set_value("custom");
        }
    }
    hidden("custom-format-field", value("mimechoice") != "custom");
    hidden("loadguidelines", s.guidelines);
    text("loadguidelines", "Retry guidelines");
    let r = s.journey.readiness;
    let capacity_blocked = s.profile.is_some() && s.account.is_some() && !r.journal;
    hidden("records-limit-note", !capacity_blocked);

    hidden(
        "approve",
        r.has_allowance || (r.submitted && !input("resubmit").checked()),
    );
    hidden(
        "submit",
        !r.has_allowance || (r.submitted && !input("resubmit").checked()),
    );
    let _ = el("approve").set_attribute("data-primary", "true");
    let _ = el("submit").set_attribute("data-primary", "true");
    for (id, pending) in [
        ("approvalreceipt", r.approval_manual),
        ("submissionreceipt", r.submission_manual),
    ] {
        let destination = el(if pending {
            "payment-recovery-action"
        } else {
            "payment-receipt-controls"
        });
        let button = el(id);
        if button
            .parent_element()
            .is_none_or(|p| p.id() != destination.id())
        {
            let _ = destination.append_child(&button);
        }
    }
    hidden("approvalreceipt", !r.approval_open);
    text("approvalreceipt", "Check payment");
    text("submissionreceipt", "Check payment");
    let _ = el("approvalreceipt").set_attribute(
        "data-primary",
        if r.approval_manual { "true" } else { "false" },
    );
    let _ = el("submissionreceipt").set_attribute(
        "data-primary",
        if !r.approval_open && r.submission_manual {
            "true"
        } else {
            "false"
        },
    );
    if r.approval_open || r.submission_open {
        hidden("approve", true);
        hidden("submit", true);
    }
    hidden("submissionreceipt", !r.submission_open);
    hidden(
        "resubmit-label",
        !r.submitted || s.profile.as_ref().is_some_and(|p| !p.purpose.is_standard()),
    );
    hidden(
        "resubmit-options",
        !r.submitted || r.approval_open || r.submission_open,
    );
    if !r.approval_open
        && !r.submission_open
        && el("payment-followup").has_attribute("data-auto-open")
    {
        let _ = el("payment-followup").remove_attribute("open");
        let _ = el("payment-followup").remove_attribute("data-auto-open");
    }
    hidden("approval-note", !(r.approve || r.approval_open || r.submit));
    hidden(
        "submission-note",
        !(r.submit || r.submission_open || r.submitted),
    );
    let payment_state = s.journal.pending().filter(|p| {
        s.account.as_ref().is_some_and(|account| {
            p.record["publisher"]
                .as_str()
                .is_some_and(|v| v.eq_ignore_ascii_case(account))
        }) && s.profile.as_ref().is_some_and(|profile| {
            p.record["chainId"] == profile.deployment.chain_id
                && p.record["contract"]
                    .as_str()
                    .is_some_and(|v| v.eq_ignore_ascii_case(&profile.deployment.moderation.address))
        })
    });
    let durable_payment = payment_state.as_ref().and_then(|pending| {
        let p = s.profile.as_ref()?;
        let who = s.account.as_ref()?;
        s.journal
            .load_current(p, who)
            .ok()?
            .into_iter()
            .find(|r| recovery::identity(r) == recovery::identity(&pending.record))
    });
    let payment_message = durable_payment
        .as_ref()
        .or_else(|| payment_state.as_ref().map(|p| &p.record))
        .as_ref()
        .map(|record| match record["state"].as_str() {
            Some("requesting") if s.busy => "Waiting for your wallet confirmation.",
            Some("unchecked") => {
                "Transaction submitted. Confirmation is checked automatically in Review & submit."
            }
            Some("requesting" | "unknown") => {
                "Payment result uncertain. Check the saved request before sending again."
            }
            Some("confirmed") if record["action"] == "approve" => {
                "Spending approval confirmed. Submit explicitly to pay the fee and create a case."
            }
            Some("confirmed") => "Submission confirmed. Open its verified case below.",
            Some("rejected") => "Cancelled in the wallet. No transaction hash was returned.",
            Some("reverted") => {
                "Transaction failed on-chain. Check payment details before trying again."
            }
            _ => "Check the saved payment request for its result.",
        })
        .unwrap_or("");
    text("payment-state", payment_message);
    hidden("payment-state", payment_message.is_empty());
    hidden("publisher-next", true);
    hidden("payment-next", false);
    hidden("publication-current", s.journey.publication.is_none());
    render_publication(&s, true);
    if let Some(pending) = &s.journal.pending() {
        text(
            "recover-pending",
            if s.busy {
                "View saved requests"
            } else {
                "Check this saved request"
            },
        );
        let r = &pending.record;
        let _ = el("recover-pending").set_attribute("data-request", &recovery::identity(r));
        text(
            "wallet-short",
            &request_summary(r, pending.display.as_ref()),
        );
    }
}
fn render_publication(s: &App, controls: bool) {
    if let Some(v) = &s.journey.publication {
        text(
            "publication-current-heading",
            &v.title
                .as_ref()
                .map(|title| format!("Case {} · {title}", v.id))
                .unwrap_or_else(|| format!("Case {}", v.id)),
        );
        text(
            "publication-current-state",
            &if v.verified {
                v.phase.clone()
            } else {
                format!("Last verified result: {}", v.phase)
            },
        );
        text("publication-current-membership", &v.membership);
        text("publication-current-next", &v.next);
        text(
            "publication-current-source",
            &if v.verified {
                v.source.clone()
            } else {
                format!(
                    "Historical evidence only; current status is not verified. {}",
                    v.source
                )
            },
        );
        if controls {
            hidden("refund", !v.verified || !v.refund || !s.refund_ready);
        }
    }
}
fn text_selected() -> bool {
    doc()
        .get_selection()
        .map(|selection| selection.is_some_and(|s| !s.is_collapsed()))
        .unwrap_or(true)
}
fn interactive_focus() -> bool {
    text_selected() || doc().active_element().is_some_and(|e| e.matches("textarea,select,input:not([type=checkbox]):not([type=radio]):not([type=button]):not([type=submit]),[contenteditable=true]").unwrap_or(true))
}
fn flush_observation(a: &Rc<RefCell<App>>) {
    if !doc().hidden()
        && !a.borrow().busy
        && a.borrow().journey.pending_render
        && !a.borrow().journey.pointer_down.get()
        && !a.borrow().journey.key_down.get()
        && !interactive_focus()
    {
        a.borrow_mut().journey.pending_render = false;
        progress::render(a);
    }
}

pub(super) fn request_summary(r: &Value, display: Option<&swarm_core::Display>) -> String {
    let action = r["action"].as_str().unwrap_or("request");
    let amount = if action == "approve" {
        r["data"]
            .as_str()
            .and_then(|v| v.get(74..138))
            .and_then(|v| Uint256::hex(&format!("0x{v}")).ok())
    } else {
        r["intent"]["fee"]
            .as_str()
            .and_then(|v| Uint256::decimal(v).ok())
    };
    let effect = match action {
        "approve" => format!(
            "Approve exactly {} · permission only",
            amount
                .map(|v| short_amount(v, display))
                .unwrap_or_else(|| "unavailable amount".into())
        ),
        "submit" => format!(
            "Pay {} and submit for moderation",
            amount
                .map(|v| short_amount(v, display))
                .unwrap_or_else(|| "unavailable amount".into())
        ),
        "remove" => format!(
            "Pay {} to request removal of Case {} at {}",
            amount
                .map(|v| short_amount(v, display))
                .unwrap_or_else(|| "unavailable amount".into()),
            r["intent"]["targetCaseId"].as_str().unwrap_or(""),
            r["intent"]["targetModeration"].as_str().unwrap_or("")
        ),
        "refund" => format!(
            "Withdraw existing refund for Case {} to the original submitter",
            r["caseId"].as_str().unwrap_or("")
        ),
        _ => "Inspect the full saved request.".into(),
    };
    format!(
        "{effect}\nAccount {} · chain {}\nDestination {}\nState {} · native value 0, gas separate",
        r["publisher"].as_str().unwrap_or(""),
        r["chainId"],
        r["to"].as_str().unwrap_or(""),
        r["state"].as_str().unwrap_or("")
    )
}
pub(super) fn review_cost(s: &App) -> String {
    s.profile
        .as_ref()
        .zip(s.funding.as_ref())
        .map(|(p, f)| {
            format!(
                "Minimum {} · Balance {} · Allowance {}",
                short_amount(f.minimum, p.display.as_ref()),
                short_amount(f.balance, p.display.as_ref()),
                short_amount(f.allowance, p.display.as_ref())
            )
        })
        .unwrap_or_else(|| "Fee, balance and allowance have not been read for this context.".into())
}

pub(super) fn after_action(a: &Rc<RefCell<App>>, action: Action, ok: bool, revision: u64) {
    render(a);
    if a.borrow().journey.revision != revision {
        return;
    }
    if ok {
        match action {
            Action::Connect if a.borrow().journey.view == View::Source => {
                let resume = a.borrow().draft.is_some();
                if resume {
                    show(a, View::Review, false);
                } else {
                    focus("source-return");
                }
            }
            Action::PreviewDraft => show(a, View::Review, false),
            Action::LoadGuidelines => open_ancestors(&el("guidelines")),
            Action::ImportDraft => show(a, View::Editor, false),
            Action::UploadContent | Action::CheckContent => {
                focus(if area("description").value().trim().is_empty() {
                    "title"
                } else {
                    "contentack"
                });
            }
            Action::OpenPublication | Action::ReadCase => {
                show(a, View::Publications, false);
                if a.borrow().journey.publication.is_some() {
                    focus("publication-current-heading");
                }
            }
            _ => {}
        }
    } else if action == Action::PreviewDraft {
        show(a, View::Editor, false);
        validation::focus_first();
    }
    if matches!(
        action,
        Action::Approve
            | Action::Submit
            | Action::CheckApprovalReceipt
            | Action::CheckSubmissionReceipt
    ) && a.borrow().journey.view == View::Review
    {
        focus("transaction-feedback");
    }
    if ok
        && matches!(
            action,
            Action::Approve | Action::Submit | Action::ApproveRemoval | Action::SubmitRemoval
        )
    {
        poll(a);
    }
}
pub(super) fn bind(a: &Rc<RefCell<App>>) -> std::result::Result<(), JsValue> {
    let automatic = a.clone();
    let tick = Closure::<dyn FnMut()>::new(move || poll(&automatic));
    web_sys::window()
        .unwrap()
        .set_interval_with_callback_and_timeout_and_arguments_0(
            tick.as_ref().unchecked_ref(),
            30000,
        )?;
    tick.forget();
    for event in [
        "pointerdown",
        "pointermove",
        "pointerup",
        "pointercancel",
        "keyup",
        "visibilitychange",
        "wheel",
        "scroll",
        "keydown",
        "focusin",
        "input",
        "change",
        "selectionchange",
    ] {
        let (revision, pointer, key) = {
            let s = a.borrow();
            let j = &s.journey;
            (
                j.interaction.clone(),
                j.pointer_down.clone(),
                j.key_down.clone(),
            )
        };
        let changed = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
            revision.set(revision.get().wrapping_add(1));
            match event.type_().as_str() {
                "pointerdown" => pointer.set(true),
                "pointerup" | "pointercancel" => pointer.set(false),
                "keydown" => key.set(true),
                "keyup" => key.set(false),
                "visibilitychange" => {
                    pointer.set(false);
                    key.set(false);
                }
                _ => {}
            }
        });
        doc().add_event_listener_with_callback_and_bool(
            event,
            changed.as_ref().unchecked_ref(),
            true,
        )?;
        changed.forget();
    }

    let (revision, pointer, key) = {
        let s = a.borrow();
        let j = &s.journey;
        (
            j.interaction.clone(),
            j.pointer_down.clone(),
            j.key_down.clone(),
        )
    };
    let blur = Closure::<dyn FnMut()>::new(move || {
        pointer.set(false);
        key.set(false);
        revision.set(revision.get().wrapping_add(1));
    });
    web_sys::window()
        .unwrap()
        .add_event_listener_with_callback("blur", blur.as_ref().unchecked_ref())?;
    blur.forget();
    for event in ["focusout", "pointerup", "keyup", "selectionchange"] {
        let state = a.clone();
        let flush = Closure::<dyn FnMut()>::new(move || {
            let state = state.clone();
            let later = Closure::once_into_js(move || flush_observation(&state));
            let _ = web_sys::window()
                .unwrap()
                .set_timeout_with_callback_and_timeout_and_arguments_0(later.unchecked_ref(), 0);
        });
        doc().add_event_listener_with_callback_and_bool(
            event,
            flush.as_ref().unchecked_ref(),
            true,
        )?;
        flush.forget();
    }
    let state = a.clone();
    let refresh = Closure::<dyn FnMut()>::new(move || {
        let selected = state
            .borrow()
            .journey
            .publication
            .as_ref()
            .map(|v| (v.id.clone(), v.key.clone()));
        if let Some((id, key)) = selected {
            if let Some(key) = key {
                state.borrow_mut().publication_target = Some(key);
                dispatch(state.clone(), Action::OpenPublication);
            } else {
                input("caseid").set_value(&id);
                dispatch(state.clone(), Action::ReadCase);
            }
        }
    });
    el("refresh-publication")
        .add_event_listener_with_callback("click", refresh.as_ref().unchecked_ref())?;
    refresh.forget();
    let state = a.clone();
    let navigation = Closure::<dyn FnMut(web_sys::Event)>::new(move |e: web_sys::Event| {
        let target = e.target().and_then(|v| v.dyn_into::<Element>().ok());
        if target
            .as_ref()
            .is_some_and(|node| node.id() == "review-setup")
        {
            e.prevent_default();
            focus("connect");
            return;
        }
        let Some(link) = target.and_then(|v| v.closest("[data-view-link]").ok().flatten()) else {
            return;
        };
        let Some(view) = link
            .get_attribute("data-view-link")
            .and_then(|v| View::parse(&v))
        else {
            return;
        };
        e.prevent_default();
        show(&state, view, true);
    });
    el("app").add_event_listener_with_callback("click", navigation.as_ref().unchecked_ref())?;
    navigation.forget();
    for (id, reference) in [("choose-file", false), ("choose-reference", true)] {
        let state = a.clone();
        let change = Closure::<dyn FnMut()>::new(move || {
            if !state.borrow().busy {
                state.borrow_mut().journey.reference_route = reference;
                if reference {
                    let _ = el("content-reference").set_attribute("open", "");
                }
                render(&state);
                focus(if reference {
                    "reference"
                } else {
                    "contentfile"
                });
            }
        });
        el(id).add_event_listener_with_callback("click", change.as_ref().unchecked_ref())?;
        change.forget();
    }
    let hash = web_sys::window()
        .unwrap()
        .location()
        .hash()
        .unwrap_or_default();
    let initial_view = match hash.as_str() {
        "#my-publications" => View::Publications,
        "#transaction-recovery" => View::Records,
        "#setup-task" => View::Source,
        "#review" => View::Review,
        "#removal" => View::Removal,
        _ => a.borrow().journey.view,
    };
    a.borrow_mut().journey.view = initial_view;
    a.borrow_mut().journey.reference_route = !value("reference").is_empty();
    if a.borrow().journey.reference_route {
        let _ = el("content-reference").set_attribute("open", "");
    }
    render(a);
    Ok(())
}

fn poll(a: &Rc<RefCell<App>>) {
    flush_observation(a);
    if doc().hidden() || a.borrow().busy || a.borrow().journey.polling {
        return;
    }
    let owner = ReadOwner::capture(a);
    let view = a.borrow().journey.view;
    let publication = if view == View::Publications {
        a.borrow()
            .journey
            .publication
            .as_ref()
            .map(|p| (p.id.clone(), p.key.clone()))
    } else {
        None
    };
    let receipt = if matches!(view, View::Review | View::Removal) {
        progress::pending_receipt(a)
    } else {
        None
    };
    let refresh_funding = {
        let s = a.borrow();
        s.account.is_some()
            && ((view == View::Review && s.draft.is_some())
                || (view == View::Removal && s.removal.is_some()))
    };
    if publication.is_none() && receipt.is_none() && !refresh_funding {
        return;
    }
    a.borrow_mut().journey.polling = true;
    if publication.is_some() {
        publications::historical(a);
        if owner.can_present(a) {
            render(a);
        } else {
            if !text_selected() {
                render_publication(&a.borrow(), false);
            }
            a.borrow_mut().journey.pending_render = true;
        }
    }
    let a = a.clone();
    spawn_local(async move {
        let result = async {
            if let Some((id, key)) = publication {
                publications::refresh_background(&a, positive(&id)?, key, owner).await
            } else if let Some((hash, key)) = receipt {
                let key_copy = key.clone();
                let outcome = history::with_lock(&a, move |state| {
                    let hash = hash.clone();
                    let key = key.clone();
                    async move {
                        if !owner.current(&state) {
                            return Err("CONTEXT_CHANGED");
                        }
                        recovery::check_for(&state, hash, Some(key), false).await
                    }
                })
                .await?;
                if owner.current(&a) {
                    if !text_selected() {
                        text(
                            if view == View::Removal {
                                "removal-feedback"
                            } else {
                                "transaction-feedback"
                            },
                            &outcome.message,
                        );
                    }
                    let (p, who, _) = context(&a)?;
                    if journal(&a).load_current(&p, &who)?.iter().any(|r| {
                        recovery::identity(r) == key_copy
                            && r["action"] == "approve"
                            && r["state"] == "confirmed"
                    }) {
                        progress::refresh_funds_for(&a, false).await?;
                    }
                }
                Ok(())
            } else if refresh_funding && owner.current(&a) {
                progress::refresh_funds_for(&a, false).await
            } else {
                Ok(())
            }
        }
        .await;
        a.borrow_mut().journey.polling = false;
        if owner.current(&a) {
            if let Err(code) = result {
                if !text_selected() {
                    text(if view == View::Publications { "publication-feedback" } else if view == View::Removal { "removal-feedback" } else { "transaction-feedback" },
                    &format!("Automatic check could not finish. Previous evidence is historical; no transaction was sent. {}", presentation::error(code)));
                }
            }
            if owner.can_present(&a) {
                a.borrow_mut().journey.pending_render = false;
                progress::render(&a);
            } else {
                if !text_selected() {
                    render_publication(&a.borrow(), false);
                }
                a.borrow_mut().journey.pending_render = true;
            }
        }
    });
}
